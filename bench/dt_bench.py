"""P4-01 darktable-cli measurement driver.

Runs darktable 5.6.2 on copies of the corpus, 1 warmup + N timed runs per
configuration, and records wall time, the pipeline time darktable reports, and
per-module times parses from `-d perf`. `-d opencl` output is kept so the GPU
use can be confirmed per run.

No numpy: only stdout parsing and a small TIFF header reader.

  python bench/dt_bench.py whole      # table A: 4 raws x {full,1600} x opencl on/off
  python bench/dt_bench.py modules    # table B: default pipe + 3 XMP pipes, full res
  python bench/dt_bench.py probe      # dump one CPU-mode log to see its shape
"""
import json, pathlib, re, shutil, struct, subprocess, sys, time

HERE = pathlib.Path(__file__).resolve().parent
WORK = HERE / "work"
DT = pathlib.Path(r"C:\Users\tsmki\AppData\Local\Programs\darktable\bin\darktable-cli.exe")
LOGS = WORK / "logs"
TMP = WORK / "tmp"
OUT = WORK / "out"
CFG = WORK / "cfg"
CACHE = WORK / "cache"
XMP = WORK / "xmp"

CFG.mkdir(parents=True, exist_ok=True)
CACHE.mkdir(parents=True, exist_ok=True)
LOGS.mkdir(parents=True, exist_ok=True)
OUT.mkdir(parents=True, exist_ok=True)

RAWS = ["leica", "canon", "d750", "z62"]
EXT = {"leica": ".dng", "canon": ".cr3", "d750": ".nef", "z62": ".nef"}
# `--hq true` runs every module at full resolution and downsamples at
# `finalscale`; `--hq false` lets darktable downscale before the modules
# (`dt_dev_pixelpipe_process_no_gamma` scale path), which is what the bridge's
# `RenderSize::Fit` does. Both are measured for the 1600 px rows.
HQ = True

MOD_RE = re.compile(r"took ([0-9.]+) secs \(([0-9.]+) CPU\).*?processed `(\w+)' on (\w+)")
PIPE_RE = re.compile(r"^\s*([0-9.]+) \[dev_process_export\] pixel pipeline processing took ([0-9.]+) secs \(([0-9.]+) CPU\)", re.M)
LOAD_RE = re.compile(r"\[dt_dev_load_raw\] loading the image\. took ([0-9.]+) secs")
EXPORT_RE = re.compile(r"^\s*([0-9.]+) \[export_job\] exported to", re.M)
GPU_RE = re.compile(r"^\[opencl_init\] FINALLY: opencl PREFERENCE=(\w+) is (\w+) and (\w+)", re.M)
SUM_RE = re.compile(r"device '([^']+)' id=(\d+): (\d+) out of (\d+) events were successful")


def tiff_dims(path):
    """ImageWidth/ImageLength from an uncompressed 32-bit TIFF's first IFD."""
    with open(path, "rb") as fh:
        head = fh.read(8)
        if head[:2] not in (b"II", b"MM"):
            return None
        end = "<" if head[:2] == b"II" else ">"
        first = struct.unpack(end + "I", head[4:8])[0]
        fh.seek(first)
        n = struct.unpack(end + "H", fh.read(2))[0]
        tags = {}
        for _ in range(n):
            tag, typ, cnt = struct.unpack(end + "HHI", fh.read(8))
            val = fh.read(4)
            if typ == 3 and cnt == 1:  # SHORT
                tags[tag] = struct.unpack(end + "H", val[:2])[0]
            elif typ == 4 and cnt == 1:  # LONG
                tags[tag] = struct.unpack(end + "I", val)[0]
        return tags.get(256), tags.get(257)


def run_once(raw, tag, xmp, long_edge, opencl, rep, hq=True, env=None):
    """One darktable-cli invocation. Returns a dict of measurements."""
    src = TMP / f"{tag}_{rep}{EXT[raw]}"
    shutil.copyfile(WORK / "corpus" / (raw + EXT[raw]), src)
    xmp_dst = src.with_name(src.name + ".xmp")
    if xmp:
        shutil.copyfile(XMP / xmp, xmp_dst)
    elif xmp_dst.exists():
        xmp_dst.unlink()
    out = OUT / f"{tag}_{rep}.tif"
    # darktable-cli strips backslashes from its arguments: pass POSIX paths.
    cmd = [str(DT), src.as_posix(), out.as_posix(),
           "--icc-type", "LIN_REC2020", "--icc-intent", "RELATIVE_COLORIMETRIC",
           "--hq", "true" if hq else "false", "--apply-custom-presets", "false",
           "--core", "--configdir", CFG.as_posix(), "--cachedir", CACHE.as_posix(),
           "--library", ":memory:", "--conf", "write_sidecar_files=never",
           "--conf", "plugins/imageio/format/tiff/bpp=32",
           "--conf", "plugins/imageio/format/tiff/compress=0",
           "--conf", f"opencl={'TRUE' if opencl else 'FALSE'}",
           "-d", "perf", "-d", "opencl"]
    if long_edge:
        cmd[3:3] = ["--width", str(long_edge), "--height", str(long_edge)]
    if not opencl:
        cmd += ["--disable-opencl"]
    t0 = time.perf_counter()
    proc = subprocess.run(cmd, capture_output=True, text=True, errors="replace",
                          creationflags=0x08000000, env=env)
    wall = time.perf_counter() - t0
    text = proc.stdout + proc.stderr
    (LOGS / f"dt-{tag}-{rep}.log").write_text(text, encoding="utf-8")
    rec = {"tag": tag, "raw": raw, "xmp": xmp, "long_edge": long_edge,
           "opencl": opencl, "rep": rep, "rc": proc.returncode, "wall_s": wall, "hq": hq,
           "modules": {}, "mod_cpu": {}, "pipeline_s": None, "pipeline_cpu_s": None,
           "load_s": None, "dims": None, "gpu": None, "events": None}
    for m in MOD_RE.finditer(text):
        rec["modules"].setdefault(m.group(3), []).append(float(m.group(1)))
        rec["mod_cpu"].setdefault(m.group(3), []).append(float(m.group(2)))
    m = PIPE_RE.search(text)
    if m:
        rec["pipeline_s"], rec["pipeline_cpu_s"] = float(m.group(2)), float(m.group(3))
    m = LOAD_RE.search(text)
    if m:
        rec["load_s"] = float(m.group(1))
    # darktable's own clock at the "exported to" line: process start -> file written.
    m = EXPORT_RE.search(text)
    if m:
        rec["exported_at_s"] = float(m.group(1))
    m = GPU_RE.search(text)
    if m:
        rec["gpu"] = f"{m.group(1)} {m.group(2)} {m.group(3)}".upper()
    for m in SUM_RE.finditer(text):
        if "NVIDIA" in m.group(1) and int(m.group(4)) > 0:
            rec["events"] = f"{m.group(3)}/{m.group(4)}"
            rec["events_device"] = m.group(1)
    if out.exists():
        rec["dims"] = tiff_dims(out)
        rec["bytes"] = out.stat().st_size
        out.unlink()
    src.unlink()
    if xmp_dst.exists():
        xmp_dst.unlink()
    return rec


def sweep(tag_of, configs, reps=5, warmups=1, hq=True):
    """configs: list of (raw, xmp, long_edge, opencl). Warmup per config."""
    for i, (raw, xmp, edge, ocl) in enumerate(configs):
        tag = tag_of(raw, xmp, edge, ocl)
        print(f"[{i+1}/{len(configs)}] {tag}: warmup", flush=True)
        run_once(raw, tag, xmp, edge, ocl, "warm", hq)
        for rep in range(reps):
            rec = run_once(raw, tag, xmp, edge, ocl, rep, hq)
            print("   ", json.dumps({k: rec[k] for k in
                   ("wall_s", "pipeline_s", "dims", "gpu", "events", "rc")}), flush=True)
            with open(LOGS / "dt-samples.jsonl", "a", encoding="utf-8") as fh:
                fh.write(json.dumps(rec) + "\n")


def main():
    what = sys.argv[1] if len(sys.argv) > 1 else "probe"
    if what == "probe":
        rec = run_once("leica", "probe-cpu", None, None, False, "1")
        print(rec)
    elif what == "whole":
        cfgs = [(r, None, e, o) for r in RAWS for e in (None, 1600) for o in (True, False)]
        sweep(lambda r, x, e, o: f"whole-{'full' if e is None else e}-{'ocl' if o else 'cpu'}-{r}", cfgs)
    elif what == "whole1600early":
        cfgs = [(r, None, 1600, o) for r in RAWS for o in (True, False)]
        sweep(lambda r, x, e, o: f"whole-1600early-{'ocl' if o else 'cpu'}-{r}", cfgs, hq=False)
    elif what == "modules":
        cfgs = []
        for xmp in (None, "sharpen.xmp", "colorequal.xmp", "colorbalancergb.xmp"):
            for o in (True, False):
                cfgs.append(("leica", xmp, None, o))
        sweep(lambda r, x, e, o: f"mod-{x or 'default'}-{'ocl' if o else 'cpu'}".replace(".xmp", ""), cfgs)
    elif what == "modules1600":
        cfgs = []
        for xmp in (None, "sharpen.xmp", "colorequal.xmp", "colorbalancergb.xmp"):
            for o in (True, False):
                cfgs.append(("leica", xmp, 1600, o))
        sweep(lambda r, x, e, o: f"mod1600-{x or 'default'}-{'ocl' if o else 'cpu'}".replace(".xmp", ""), cfgs)
    elif what == "modules1600early":
        cfgs = []
        for xmp in (None, "sharpen.xmp", "colorequal.xmp", "colorbalancergb.xmp"):
            for o in (True, False):
                cfgs.append(("leica", xmp, 1600, o))
        sweep(lambda r, x, e, o: f"mod1600e-{x or 'default'}-{'ocl' if o else 'cpu'}".replace(".xmp", ""), cfgs, hq=False)
    else:
        raise SystemExit("unknown mode")


if __name__ == "__main__":
    main()


