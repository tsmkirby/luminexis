"""P8-16 render driver: baseline plus every candidate, four scenes, both signs.

Everything is offscreen: darktable-cli and greycard's export CLI, no windows. Sources are hashed
before and after every run; nothing is written beside them.

    python bench/p816_render.py baseline     # the four baselines (default pipeline)
    python bench/p816_render.py dt           # the darktable module renders
    python bench/p816_render.py gc           # the GreyCard renders
    python bench/p816_render.py design       # the two OKLCh designs, applied to the baselines
"""
import hashlib
import json
import os
import struct
import subprocess
import sys
import time
from pathlib import Path

import numpy as np
import tifffile

from make_xmp import BLEND, make_xmp
from p816_scenes import CANDIDATES, DT, GC, LONG_EDGE, ROOT, SCENES

REVIEW = ROOT / "review"
FRAMES = REVIEW / "frames"
XMP = ROOT / "xmp"
LOGS = REVIEW / "logs"
ENV = dict(os.environ, PATH=f"{DT.parent};{os.environ['PATH']}", GTK_CSD="0", OMP_NUM_THREADS="8")


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def run(command, log, timeout=900):
    command = [str(a).replace("\\", "/") if isinstance(a, (Path, int)) else a for a in command]
    started = time.perf_counter()
    with log.open("wb") as stream:
        try:
            code = subprocess.run(command, stdout=stream, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
                                  env=ENV, timeout=timeout, creationflags=0x08000000).returncode
        except subprocess.TimeoutExpired:
            code = "timeout"
    return code, round(time.perf_counter() - started, 3)


def record(row):
    with (REVIEW / "renders.jsonl").open("a", encoding="utf8") as stream:
        stream.write(json.dumps(row) + "\n")


# ------------------------------------------------------------------------------------------ parameters
def cbrgb(vibrance=0.0, saturation=0.0):
    v = dict(shadows_Y=0, shadows_C=0, shadows_H=0, midtones_Y=0, midtones_C=0, midtones_H=0,
             highlights_Y=0, highlights_C=0, highlights_H=0, global_Y=0, global_C=0, global_H=0,
             shadows_weight=1, white_fulcrum=0, highlights_weight=1, chroma_shadows=0, chroma_highlights=0,
             chroma_global=0, chroma_midtones=0, saturation_global=saturation, saturation_highlights=0,
             saturation_midtones=0, saturation_shadows=0, hue_angle=0, brilliance_global=0,
             brilliance_highlights=0, brilliance_midtones=0, brilliance_shadows=0, mask_grey_fulcrum=0.1845,
             vibrance=vibrance, grey_fulcrum=0.1845, contrast=0)
    return struct.pack("<%df" % len(v), *v.values()) + struct.pack("<i", 1)  # + saturation_formula = dt-UCS


def colorequal_sat(gain):
    """All eight hue nodes at one saturation gain (1.0 neutral, 0..2 range)."""
    body = struct.pack("<6f", 0.1, 1.0, 0.0, 1.0, 1.5, 1.0)     # threshold, smoothing, contrast, white, chroma_size, param_size
    body += struct.pack("<i", 0)                                 # use_filter off: the plain per-pixel path
    body += struct.pack("<8f", *([gain] * 8))                    # sat_red..sat_magenta
    body += struct.pack("<8f", *([0.0] * 8))                     # hue_*
    body += struct.pack("<8f", *([1.0] * 8))                     # bright_*
    body += struct.pack("<f", 0.0)                               # hue_shift
    assert len(body) == 128, len(body)
    return body


def dt_history(candidate, sign):
    amount = candidate["plus"] if sign > 0 else candidate["minus"]
    module = candidate["module"]
    if module == "colorbalancergb":
        params = cbrgb(vibrance=amount) if "vibrance" in candidate["id"] else cbrgb(saturation=amount)
        return [("colorbalancergb", 5, params.hex())]
    if module == "vibrance":
        return [("vibrance", 2, struct.pack("<f", amount).hex())]
    if module == "velvia":
        return [("velvia", 2, struct.pack("<2f", amount, 1.0).hex())]
    if module == "colorequal":
        return [("colorequal", 4, colorequal_sat(amount).hex())]
    raise ValueError(module)


# -------------------------------------------------------------------------------------------- rendering
def render_dt(stem, source, history):
    output = FRAMES / f"{stem}.tif"
    if output.exists():
        return output
    sidecar = XMP / f"{stem}.xmp"
    make_xmp(sidecar, history)
    code, seconds = run(
        [DT, source, sidecar, output, "--icc-type", "SRGB", "--hq", "true",
         "--apply-custom-presets", "false", "--width", LONG_EDGE, "--height", LONG_EDGE,
         "--core", "--disable-opencl",
         "--configdir", ROOT / "dtcfg", "--cachedir", ROOT / "dtcache", "--library", ":memory:",
         "--conf", "write_sidecar_files=never", "--conf", "plugins/imageio/format/tiff/bpp=16",
         "--conf", "plugins/imageio/format/tiff/compress=0"],
        LOGS / f"{stem}.log")
    record(dict(stem=stem, engine="dt", code=code, seconds=seconds,
                exists=output.is_file(), history=history))
    if not output.is_file():
        raise RuntimeError(f"{stem}: darktable wrote nothing (rc={code})")
    return output


def render_gc(stem, source, edit, section):
    output = FRAMES / f"{stem}.tif"
    if output.exists():
        return output
    preset = XMP / f"{stem}.gcp"
    preset.write_text(json.dumps(dict(version=3, name=stem, sections=[section],
                                      edit=dict(version=3, **edit))), encoding="utf8")
    code, seconds = run(
        [GC, "export", source, output, "--cpu", "--no-sidecars", "--on-exists", "overwrite",
         "--preset", preset],
        LOGS / f"{stem}.log")
    record(dict(stem=stem, engine="gc", code=code, seconds=seconds,
                exists=output.is_file(), edit=edit))
    if not output.is_file():
        raise RuntimeError(f"{stem}: greycard wrote nothing (rc={code})")
    return output


def load(path):
    image = tifffile.imread(path)
    if image.dtype == np.uint16:
        image = image.astype(np.float32) / 65535.0
    elif image.dtype == np.uint8:
        image = image.astype(np.float32) / 255.0
    return np.ascontiguousarray(image[..., :3], np.float32)


def save(path, rgb):
    tifffile.imwrite(path, np.clip(rgb * 65535.0 + 0.5, 0, 65535).astype(np.uint16), photometric="rgb")


def do_design():
    """Apply each design to the darktable baseline, so all candidates share a starting point."""
    import p816_design
    designs = {"design-a": p816_design.apply_a, "design-b": p816_design.apply_b}
    for name in SCENES:
        base = load(FRAMES / f"{name}-baseline.tif").astype(np.float64)
        for candidate in CANDIDATES:
            if candidate["engine"] != "design":
                continue
            fn = designs[candidate["module"]]
            for sign, tag in ((1, "plus"), (-1, "minus")):
                if sign < 0 and not candidate["symmetric"]:
                    continue
                amount = candidate["plus"] if sign > 0 else candidate["minus"]
                stem = f"{name}-{candidate['id']}-{tag}"
                output = FRAMES / f"{stem}.tif"
                if output.exists():
                    continue
                started = time.perf_counter()
                save(output, fn(base, candidate["control"], amount).astype(np.float32))
                record(dict(stem=stem, engine="design", code=0,
                            seconds=round(time.perf_counter() - started, 3), exists=True,
                            design=candidate["module"], control=candidate["control"], amount=amount))
                print(stem, flush=True)


def do_baseline():
    """The darktable default pipeline, at the shared long edge.

    Every candidate is measured against these. GreyCard's colour maths and the two designs run
    on these same TIFFs, so all candidates start from one identical picture and only the
    vibrance/saturation operator differs.
    """
    for name, scene in SCENES.items():
        source = scene["path"]
        scene["sha256"] = digest(source)
        print(f"{name:10} {scene['sha256'][:16]} {source.name}", flush=True)
        render_dt(f"{name}-baseline", source, [])


def do_dt():
    for name, scene in SCENES.items():
        for candidate in CANDIDATES:
            if candidate["engine"] != "dt":
                continue
            for sign, tag in ((1, "plus"), (-1, "minus")):
                if sign < 0 and not candidate["symmetric"]:
                    continue
                stem = f"{name}-{candidate['id']}-{tag}"
                render_dt(stem, scene["path"], dt_history(candidate, sign))
                print(stem, flush=True)


def do_gc():
    """GreyCard's colour maths, applied to the same darktable baseline the designs start from.

    GreyCard's export passes a 16-bit TIFF through bit-nearly unchanged (max abs 2.4e-4 measured
    on the portrait baseline), so this isolates the vibrance/saturation operator from the rest of
    GreyCard's pipeline. The alternative - GreyCard's own develop - would differ for reasons that
    have nothing to do with vibrance.
    """
    for name in SCENES:
        base = FRAMES / f"{name}-baseline.tif"
        for candidate in CANDIDATES:
            if candidate["engine"] != "gc":
                continue
            key = "vibrance" if "vibrance" in candidate["id"] else "saturation"
            for sign, tag in ((1, "plus"), (-1, "minus")):
                if sign < 0 and not candidate["symmetric"]:
                    continue
                amount = candidate["plus"] if sign > 0 else candidate["minus"]
                stem = f"{name}-{candidate['id']}-{tag}"
                render_gc(stem, base, dict(color=dict(enabled=True, **{key: amount}, **{
                    k: 0.0 for k in ("vibrance", "saturation") if k != key})), "color")
                print(stem, flush=True)


def main():
    FRAMES.mkdir(parents=True, exist_ok=True)
    XMP.mkdir(parents=True, exist_ok=True)
    LOGS.mkdir(parents=True, exist_ok=True)
    mode = sys.argv[1] if len(sys.argv) > 1 else "baseline"
    {"baseline": do_baseline, "dt": do_dt, "gc": do_gc, "design": do_design}[mode]()
    if mode == "baseline":
        (REVIEW / "sources.json").write_text(json.dumps(
            {k: dict(path=v["path"].as_posix(), sha256=v["sha256"], note=v["note"]) for k, v in SCENES.items()},
            indent=2), encoding="utf8")


if __name__ == "__main__":
    main()
