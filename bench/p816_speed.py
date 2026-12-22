"""P8-16: timings, and the GPU-friendliness facts.

1. darktable's per-module cost, read from its own `-d pipe` trace, so the speed table is measured
   rather than guessed. Each `process CPU` line is stamped with the pipeline clock, so the gap
   between consecutive stamps is that module's cost at the pipeline's resolution (native, since
   an export runs every module at full size and resamples once at `finalscale`).
2. The design operator's CPU cost, as an upper bound: it is a pure per-pixel function with no
   neighbourhood and no reduction, so a GPU twin is a straight-line WGSL translation.
3. Thread invariance of the design operator: splitting the frame into bands must give
   bit-identical output.
"""
import json
import re
import subprocess
import sys
import time
from pathlib import Path

import numpy as np
import tifffile

from make_xmp import make_xmp
from p816_render import colorequal_sat, cbrgb
from p816_scenes import ROOT

REVIEW = ROOT / "review"
FRAMES = REVIEW / "frames"
TIMING = REVIEW / "timing"
DT = Path("C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/bin/darktable-cli.exe")

PROCESS = re.compile(r"^\s*([\d.]+) process\s+CPU\s+\[export\]\s+([a-z0-9_]+)\s")
PIPE_END = re.compile(r"^\s*([\d.]+) pipe finished")

HISTORIES = {
    "baseline": [],
    "cbrgb-vibrance": [("colorbalancergb", 5, cbrgb(vibrance=0.6).hex())],
    "cbrgb-saturation": [("colorbalancergb", 5, cbrgb(saturation=0.6).hex())],
    "dt-vibrance": [("vibrance", 2, __import__("struct").pack("<f", 60.0).hex())],
    "dt-velvia": [("velvia", 2, __import__("struct").pack("<2f", 60.0, 1.0).hex())],
    "dt-colorequal": [("colorequal", 4, colorequal_sat(1.3).hex())],
}


def module_costs(log):
    text = log.read_text(encoding="utf8", errors="ignore")
    stamps = []
    total = None
    for line in text.splitlines():
        m = PROCESS.match(line)
        if m:
            stamps.append((m.group(2), float(m.group(1))))
            continue
        m = PIPE_END.match(line)
        if m:
            total = float(m.group(1))
    rows = [(name, round(stamps[i + 1][1] - stamps[i][1], 4))
            for i, (name, _) in enumerate(stamps[:-1])]
    return rows, total


def run_trace(scene, history, tag):
    TIMING.mkdir(parents=True, exist_ok=True)
    out = TIMING / f"{scene}-{tag}.tif"
    log = TIMING / f"{scene}-{tag}.log"
    source = json.loads((REVIEW / "sources.json").read_text(encoding="utf8"))[scene]["path"]
    args = [str(DT).replace("\\", "/"), source]
    if history:
        sidecar = TIMING / f"{scene}-{tag}.xmp"
        make_xmp(sidecar, history)
        args.append(str(sidecar).replace("\\", "/"))
    args += [str(out).replace("\\", "/"), "--icc-type", "SRGB", "--hq", "true",
             "--apply-custom-presets", "false", "--core", "--disable-opencl",
             "--configdir", str(ROOT / "dtcfg").replace("\\", "/"),
             "--cachedir", str(ROOT / "dtcache").replace("\\", "/"),
             "--library", ":memory:", "--conf", "write_sidecar_files=never",
             "--conf", "plugins/imageio/format/tiff/bpp=16",
             "--conf", "plugins/imageio/format/tiff/compress=0", "-d", "pipe"]
    started = time.perf_counter()
    with log.open("wb") as stream:
        subprocess.run(args, stdout=stream, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
                       timeout=900, creationflags=0x08000000)
    wall = time.perf_counter() - started
    rows, total = module_costs(log)
    if out.exists():
        out.unlink()
    return dict(scene=scene, tag=tag, wall=round(wall, 3), pipe=total, modules=rows)


def trace():
    results = []
    for scene in ("saturated", "portrait"):
        for tag, history in HISTORIES.items():
            row = run_trace(scene, history, tag)
            results.append(row)
            module = {"cbrgb-vibrance": "colorbalancergb", "cbrgb-saturation": "colorbalancergb",
                      "dt-vibrance": "vibrance", "dt-velvia": "velvia",
                      "dt-colorequal": "colorequal"}.get(tag)
            cost = dict(row["modules"]).get(module) if module else None
            print(f"{scene:10} {tag:16} wall {row['wall']:6.2f}s pipe {row['pipe']} "
                  f"module {('%.4f s' % cost) if cost is not None else '-'}", flush=True)
    (TIMING / "modules.json").write_text(json.dumps(results, indent=1), encoding="utf8")
    return results


def design_cost():
    image = tifffile.imread(FRAMES / "portrait-baseline.tif").astype(np.float64) / 65535.0
    pixels = image.shape[0] * image.shape[1]
    import p816_design
    for name, fn in (("design A", p816_design.apply_a), ("design B", p816_design.apply_b)):
        fn(image, "vibrance", 0.6)                      # warm the gamut table
        started = time.perf_counter()
        for _ in range(3):
            fn(image, "vibrance", 0.6)
        seconds = (time.perf_counter() - started) / 3
        print(f"{name}: {seconds * 1000:.0f} ms for {pixels / 1e6:.2f} MP "
              f"({seconds / (pixels / 1e6) * 1000:.0f} ms/MP, numpy float64, single thread)")
    import p816_color
    p816_color.gamut_table._cache = None
    started = time.perf_counter()
    lo, _ = p816_color.gamut_table()
    print(f"gamut table {lo.shape} built in {(time.perf_counter() - started) * 1000:.0f} ms, "
          f"{lo.nbytes * 2 / 1024:.0f} KiB (built once per process, 28 bisection steps)")


def thread_invariance():
    image = tifffile.imread(FRAMES / "muted-baseline.tif").astype(np.float64) / 65535.0
    import p816_design
    for name, fn in (("design A", p816_design.apply_a), ("design B", p816_design.apply_b)):
        whole = fn(image, "vibrance", 0.6)
        for workers in (2, 8):
            bands = np.concatenate([fn(band, "vibrance", 0.6)
                                    for band in np.array_split(image, workers, axis=0)], axis=0)
            diff = float(np.abs(whole - bands).max())
            print(f"{name}: whole vs {workers} bands, max abs difference {diff:.3e} "
                  f"({'bit-identical' if diff == 0 else 'DIFFERS'})")


if __name__ == "__main__":
    what = sys.argv[1] if len(sys.argv) > 1 else "all"
    if what in ("all", "trace"):
        print("== darktable per-module cost, native frame, default pipeline")
        trace()
    if what in ("all", "design"):
        print("\n== design operator cost")
        design_cost()
    if what in ("all", "threads"):
        print("\n== thread invariance")
        thread_invariance()
