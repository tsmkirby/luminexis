"""P4-69: darktable 5.6.2 colorin/colorout per-module timing on the lcms2 paths, full resolution, plus checks.

Configurations (each with OpenCL on and `--disable-opencl`; 1 warmup + 5 timed runs):
  base         colorout matrix output (--icc-type LIN_REC2020), colorin default (camera matrix)
  out-lut      colorout LUT output profile (--icc-type FILE, v4.icc: mAB/mBA)
  in-lut       colorin LUT input profile (XMP colorin, FILE v2.icc: mft2), colorout matrix
  in-out-lut   both of the above
  softproof    out-lut + ui_last/color/mode=1 (soft proof), proof profile v2.icc (LUT)
  gamutcheck   out-lut + ui_last/color/mode=2 (gamut check)
Soft proof and gamut check are read from darktable's display-side config; colorout only
honours them when `dt_pipe_is_full(pipe)` is true (spikes/s4_dt_build/src/src/iop/colorout.c
~line 500), and the export pipe is DT_DEV_PIXELPIPE_EXPORT only. The pixel checks decide whether
those two configurations reach the lcms2 proofing path or silently fall back to NORMAL.

Raws: `leica` (corpus copy bench/work/corpus/leica.dng, M10 DNG) and `sony` (61 MP ARW, read-only
original staged into bench/work/tmp/ and deleted at the end). Originals are hashed before and after.

Timing: the `took X secs ... processed 'colorin'|'colorout' on <dev>` lines of `-d perf`.

Checks (run with the Chromascope venv, which has numpy and tifffile):
  - rep 0 TIFF of each configuration vs base (same device), and softproof/gamutcheck vs out-lut
  - the decoded pixel comparison is same-device only, as in P4-67.

  C:/msys64/ucrt64/bin/python.exe -B bench/p469_dt_icc.py                 # timing + checks
  C:/msys64/ucrt64/bin/python.exe -B bench/p469_dt_icc.py --raw sony      # one raw
  C:/dev/Chromascope/.venv/Scripts/python.exe -B bench/p469_dt_icc.py --compare A.tif B.tif
"""
import argparse, hashlib, json, os, pathlib, shutil, statistics, struct, subprocess, sys, time

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import dt_bench  # noqa: E402  (DT binary, MOD_RE, OUT/LOGS dirs; no run logic reused)
from make_xmp import make_xmp  # noqa: E402

WORK = HERE / "work"
TMP = WORK / "tmp"
OUT = WORK / "out"
LOGS = WORK / "logs"
CACHE = WORK / "cache-p469"
CFG = WORK / "cfg" / "p469"
XMP = WORK / "xmp"
DT = dt_bench.DT
VENV_PY = "C:/dev/Chromascope/.venv/Scripts/python.exe"

FIX = pathlib.Path("C:/Dev/LUMINEXIS-color/bench/p469_icc/lcms2-fixtures")
IN_PROFILE = "v2.icc"    # mft2 (LUT16) A2B0 / B2A0, class prtr, RGB
OUT_PROFILE = "v4.icc"   # mAB / mBA, class prtr, RGB
PROOF_PROFILE = "v2.icc"

RAWS = {
    "leica": dict(
        orig=pathlib.Path("C:/Dev/LUMINEXIS/spikes/s3_oracle/fixtures/leica_m10.dng"),
        src=WORK / "corpus" / "leica.dng",
        ext=".dng",
        sha="26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e"),
    "sony": dict(
        orig=pathlib.Path("C:/Dev/LUMINEXIS_data/corpus/sony/Sony_-_ILCE-7RM5_-_14bit_14bit_compressed_(3_2).ARW"),
        src=TMP / "p469-sony-stage.ARW",
        ext=".ARW",
        sha="92d962578abe59f686ae57016e87d5f81e03f17404bd1959aa9628bd5a52ca91"),
}

CONFIGS = [
    dict(name="base", icc="matrix", xmp=None, mode=0),
    dict(name="out-lut", icc="lut", xmp=None, mode=0),
    dict(name="in-lut", icc="matrix", xmp="in", mode=0),
    dict(name="in-out-lut", icc="lut", xmp="in", mode=0),
    dict(name="softproof", icc="lut", xmp=None, mode=1),
    dict(name="gamutcheck", icc="lut", xmp=None, mode=2),
]
DEVS = [("ocl", True), ("cpu", False)]
MOD_NAMES = ("colorin", "colorout")
# Both profile lists are scanned from cfg/color/in and cfg/color/out by darktable (colorspaces.c
# load_profile_from_dir); softproof_filename is a regular file path.
PROOF_CONF = f"ui_last/color/softproof_filename={(CFG / 'color' / 'out' / PROOF_PROFILE).as_posix()}"


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def colorin_blob(filename=IN_PROFILE):
    """dt_iop_colorin_params_t, DT_MODULE_INTROSPECTION(7): 1044 bytes."""
    out = struct.pack("<i", 0)                                 # type = DT_COLORSPACE_FILE
    out += filename.encode("ascii").ljust(512, b"\0")          # filename[512]
    out += struct.pack("<iii", 0, 0, 0)                        # intent PERCEPTUAL, normalize OFF, blue_mapping FALSE
    out += struct.pack("<i", 4)                                # type_work = DT_COLORSPACE_LIN_REC2020
    out += b"\0" * 512                                         # filename_work (unused for built-in work profile)
    assert len(out) == 1044, len(out)
    return out.hex()


def setup_profiles():
    for sub, names in (("in", [IN_PROFILE]), ("out", [OUT_PROFILE, PROOF_PROFILE])):
        d = CFG / "color" / sub
        d.mkdir(parents=True, exist_ok=True)
        for n in names:
            shutil.copyfile(FIX / n, d / n)


def make_xmps():
    XMP.mkdir(parents=True, exist_ok=True)
    make_xmp(XMP / "p469_colorin_lut.xmp", [("colorin", 7, colorin_blob())])


def colorout_args(cfg):
    if cfg["icc"] == "matrix":
        return ["--icc-type", "LIN_REC2020", "--icc-intent", "RELATIVE_COLORIMETRIC"]
    return ["--icc-type", "FILE", "--icc-file", (CFG / "color" / "out" / OUT_PROFILE).as_posix(),
            "--icc-intent", "RELATIVE_COLORIMETRIC"]


def run(raw, cfg, dev, ocl, rep):
    spec = RAWS[raw]
    tag = f"p469-{raw}-{cfg['name']}-{dev}"
    src = TMP / f"{tag}_{rep}{spec['ext']}"
    shutil.copyfile(spec["src"], src)
    xmp_dst = src.with_name(src.name + ".xmp")
    if cfg["xmp"]:
        shutil.copyfile(XMP / "p469_colorin_lut.xmp", xmp_dst)
    elif xmp_dst.exists():
        xmp_dst.unlink()
    out = OUT / f"{tag}_{rep}.tif"
    conf = [
        "--conf", f"ui_last/color/mode={cfg['mode']}",
        "--conf", "ui_last/color/softproof_type=0",
        "--conf", PROOF_CONF,
    ]
    cmd = [str(DT), src.as_posix(), out.as_posix(), *colorout_args(cfg),
           "--hq", "true", "--apply-custom-presets", "false",
           "--core", "--configdir", CFG.as_posix(), "--cachedir", CACHE.as_posix(),
           "--library", ":memory:", "--conf", "write_sidecar_files=never",
           "--conf", "plugins/imageio/format/tiff/bpp=32",
           "--conf", "plugins/imageio/format/tiff/compress=0",
           "--conf", f"opencl={'TRUE' if ocl else 'FALSE'}",
           *conf, "-d", "perf", "-d", "opencl"]
    if not ocl:
        cmd += ["--disable-opencl"]
    t0 = time.perf_counter()
    proc = subprocess.run(cmd, capture_output=True, text=True, errors="replace",
                          creationflags=0x08000000)
    wall = time.perf_counter() - t0
    text = proc.stdout + proc.stderr
    (LOGS / f"dt-{tag}-{rep}.log").write_text(text, encoding="utf-8")
    rec = {"tag": tag, "raw": raw, "cfg": cfg["name"], "dev": dev, "rep": rep, "rc": proc.returncode,
           "wall_s": wall, "mods": {}, "gpu": None, "dims": None, "kept": None}
    for m in dt_bench.MOD_RE.finditer(text):
        if m.group(3) in MOD_NAMES:
            rec["mods"].setdefault(m.group(3), []).append((float(m.group(1)) * 1000.0, m.group(4)))
    m = dt_bench.GPU_RE.search(text)
    if m:
        rec["gpu"] = f"{m.group(1)} {m.group(2)} {m.group(3)}".upper()
    if out.exists():
        rec["dims"] = dt_bench.tiff_dims(out)
        if rep == 0:
            keep = OUT / f"keep-{tag}.tif"
            os.replace(out, keep)
            rec["kept"] = keep.as_posix()
        else:
            out.unlink()
    src.unlink()
    if xmp_dst.exists():
        xmp_dst.unlink()
    with open(LOGS / "p469-samples.jsonl", "a", encoding="utf-8") as fh:
        fh.write(json.dumps(rec) + "\n")
    return rec


def compare(a, b):
    """Decoded pixel comparison of two float TIFFs, row-chunked (memory-bounded for 61 MP)."""
    import numpy as np
    import tifffile
    try:
        A, B = tifffile.memmap(a), tifffile.memmap(b)
    except Exception:
        A, B = tifffile.imread(a), tifffile.imread(b)
    assert A.shape == B.shape, (A.shape, B.shape)
    assert A.dtype == B.dtype, (A.dtype, B.dtype)
    h, w = A.shape[0], A.shape[1]
    px = vals = 0
    mx = 0.0
    for r in range(0, h, 256):
        x = np.asarray(A[r:r + 256])
        y = np.asarray(B[r:r + 256])
        ne = (x != y) & ~(np.isnan(x) & np.isnan(y))
        vals += int(ne.sum())
        px += int(ne.reshape(ne.shape[0] * w, -1).any(axis=1).sum())
        if ne.any():
            mx = max(mx, float(np.nanmax(np.abs(x.astype(np.float64) - y.astype(np.float64)))))
    print(json.dumps({"a": pathlib.Path(a).name, "b": pathlib.Path(b).name, "shape": list(A.shape),
                      "dtype": str(A.dtype), "pixels": h * w, "differing_pixels": px,
                      "differing_values": vals, "max_abs": mx}), flush=True)


def pixel_checks(raw, dev, keeps):
    """keeps: cfg name -> kept rep-0 TIFF path. Returns the compare records."""
    pairs = []
    for c in CONFIGS:
        if c["name"] != "base" and c["name"] in keeps:
            pairs.append((c["name"], "base"))
    if "softproof" in keeps and "out-lut" in keeps:
        pairs.append(("softproof", "out-lut"))
    if "gamutcheck" in keeps and "out-lut" in keeps:
        pairs.append(("gamutcheck", "out-lut"))
    res = []
    for a, b in pairs:
        r = subprocess.run([VENV_PY, "-B", str(pathlib.Path(__file__).resolve()), "--compare",
                            keeps[a], keeps[b]], capture_output=True, text=True)
        line = r.stdout.strip().splitlines()[-1] if r.stdout.strip() else r.stderr[-400:]
        try:
            rec = json.loads(line)
        except ValueError:
            rec = {"error": line}
        rec.update(raw=raw, dev=dev, pair=f"{a} vs {b}")
        res.append(rec)
        with open(LOGS / "p469-compare.jsonl", "a", encoding="utf-8") as fh:
            fh.write(json.dumps(rec) + "\n")
        print("PIXDIFF", raw, dev, rec, flush=True)
    return res


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--raw", action="append", choices=list(RAWS))
    ap.add_argument("--reps", type=int, default=5)
    ap.add_argument("--warm", type=int, default=1)
    ap.add_argument("--configs", nargs="*")
    args = ap.parse_args()
    raws = args.raw or list(RAWS)
    cfgs = [c for c in CONFIGS if not args.configs or c["name"] in args.configs]

    for d in (TMP, OUT, LOGS, CACHE, CFG):
        d.mkdir(parents=True, exist_ok=True)
    setup_profiles()
    make_xmps()

    hashes = {}
    for raw in raws:
        spec = RAWS[raw]
        if raw == "sony":
            shutil.copyfile(spec["orig"], spec["src"])
        hashes[raw] = {"orig_before": sha256(spec["orig"]), "src_before": sha256(spec["src"])}
        print(f"hash {raw} orig before {hashes[raw]['orig_before']} (expected {spec['sha']})", flush=True)
        if hashes[raw]["orig_before"] != spec["sha"] or hashes[raw]["src_before"] != spec["sha"]:
            raise SystemExit(f"hash mismatch for {raw}")

    for raw in raws:
        for dev, ocl in DEVS:
            keeps = {}
            for cfg in cfgs:
                tag = f"p469-{raw}-{cfg['name']}-{dev}"
                for w in range(args.warm):
                    run(raw, cfg, dev, ocl, f"warm{w}")
                recs = []
                for rep in range(args.reps):
                    rec = run(raw, cfg, dev, ocl, rep)
                    recs.append(rec)
                    if rec["kept"]:
                        keeps[cfg["name"]] = rec["kept"]
                    print(f"  {tag} rep {rep} rc={rec['rc']} "
                          f"colorin={rec['mods'].get('colorin')} colorout={rec['mods'].get('colorout')} "
                          f"wall={rec['wall_s']:.1f}s", flush=True)
            if args.reps:
                pixel_checks(raw, dev, keeps)
            for p in keeps.values():
                pathlib.Path(p).unlink(missing_ok=True)

    for raw in raws:
        spec = RAWS[raw]
        hashes[raw]["orig_after"] = sha256(spec["orig"])
        hashes[raw]["src_after"] = sha256(spec["src"])
        print(f"hash {raw} orig after {hashes[raw]['orig_after']} "
              f"match={hashes[raw]['orig_after'] == hashes[raw]['orig_before']}", flush=True)
    if "sony" in raws:
        RAWS["sony"]["src"].unlink(missing_ok=True)
        print("staged sony copy deleted:", not RAWS["sony"]["src"].exists(), flush=True)
    (LOGS / "p469-hashes.json").write_text(json.dumps(hashes, indent=2), encoding="utf-8")


if __name__ == "__main__":
    if "--compare" in sys.argv:
        i = sys.argv.index("--compare")
        compare(sys.argv[i + 1], sys.argv[i + 2])
    else:
        main()
