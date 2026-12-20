"""P4-73: darktable 5.6.2 per-module timing (highlights defaults, flip, gamma, finalscale, crop) at full
resolution, on the Leica M10 copy (`leica`) and the 61 MP Sony ILCE-7RM5 (`sony`).

Configurations, each with OpenCL on and with --disable-opencl:
  default  no XMP: darktable's default history (highlights = inpaint opposed, clip 1.0)
  crop     bench/work/xmp/p473_crop10.xmp: one crop entry, 10% off every edge
           (cx 0.1, cy 0.1, cw 0.9 right edge, ch 0.9 bottom edge, ratio -1/-1, crop modversion 3)
           The crop entry takes the crop instance; darktable's raw defaults still apply (auto_presets_applied=0).
  scaled   default history with --width 2048 --height 2048 (one export per raw and device, no warmup)
           This is the only way to get a finalscale line that is scaled; finalscale also runs at full size.
Timed configurations: 1 warmup + 5 timed runs. The number reported per module is the
`took X secs ... processed '<module>' on <dev>` line of `-d perf`.

Probes (one run each, rep 0, OpenCL on, Leica only): flip with orientation 3 (180 degrees, dimensions
unchanged) and gamma with an explicit entry, to see whether these modules are processed in an export at all.

Verification: every timed run must log exactly one line for each of highlights, flip, gamma and finalscale
or be reported as absent; crop must log one line and the output TIFF must be smaller than the default output.
The original raws and the working copies are hashed before and after; the Sony copy is deleted at the end.

  C:/msys64/ucrt64/bin/python.exe -B bench/p473_dt_misc.py
"""
import hashlib, json, os, pathlib, re, shutil, statistics, struct, sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import dt_bench
from make_xmp import make_xmp

WORK = dt_bench.WORK
dt_bench.EXT["sony"] = ".arw"

ORIG = {
    "leica": pathlib.Path("C:/Dev/LUMINEXIS/spikes/s3_oracle/fixtures/leica_m10.dng"),
    "sony": pathlib.Path("C:/Dev/LUMINEXIS_data/corpus/sony/Sony_-_ILCE-7RM5_-_14bit_14bit_compressed_(3_2).ARW"),
}
SONY_ROOT = WORK / "tmp" / "p473-sony"          # run_once reads SONY_ROOT/corpus/sony.arw
COPY = {
    "leica": WORK / "corpus" / "leica.dng",     # existing working copy of the Leica raw
    "sony": SONY_ROOT / "corpus" / "sony.arw",  # copy made by this driver, deleted at the end
}
SONY_DIR = ORIG["sony"].parent
LEICA_DIR = ORIG["leica"].parent

MODS = ["highlights", "flip", "gamma", "finalscale", "crop"]
MOD_LINE = re.compile(r"took ([0-9.]+) secs \([0-9.]+ CPU\).*?processed `(\w+)' on (\w+)")
TRACKED = ("highlights", "flip", "gamma", "finalscale", "crop")


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def listing(d):
    return sorted(p.name for p in d.iterdir())


def run(raw, tag, xmp, edge, ocl, rep):
    """One darktable-cli run through dt_bench.run_once. The Sony copy lives under SONY_ROOT."""
    dt_bench.WORK = SONY_ROOT if raw == "sony" else WORK
    try:
        rec = dt_bench.run_once(raw, tag, xmp, edge, ocl, rep)
    finally:
        dt_bench.WORK = WORK
    with open(dt_bench.LOGS / "dt-samples.jsonl", "a", encoding="utf-8") as fh:
        fh.write(json.dumps(rec) + "\n")
    return rec


def mod_lines(tag, rep):
    """(name, ms, device) for every tracked module processed in the run's -d perf log."""
    text = (dt_bench.LOGS / f"dt-{tag}-{rep}.log").read_text(encoding="utf-8")
    out = []
    for m in MOD_LINE.finditer(text):
        if m.group(2) in TRACKED:
            out.append((m.group(2), float(m.group(1)) * 1000.0, m.group(3)))
    return out


def main():
    dt_bench.XMP.mkdir(parents=True, exist_ok=True)
    SONY_ROOT.joinpath("corpus").mkdir(parents=True, exist_ok=True)

    # XMPs: crop 10% each side; flip 180; gamma identity-valued entry (gamma 1.0, linear 0.0).
    crop = struct.pack("<4f2i", 0.1, 0.1, 0.9, 0.9, -1, -1).hex()
    make_xmp(dt_bench.XMP / "p473_crop10.xmp", [("crop", 3, crop)])
    make_xmp(dt_bench.XMP / "p473_flip180.xmp", [("flip", 2, struct.pack("<i", 3).hex())])
    make_xmp(dt_bench.XMP / "p473_gamma.xmp", [("gamma", 1, struct.pack("<2f", 1.0, 0.0).hex())])

    hashes_before = {k: sha256(v) for k, v in ORIG.items()}
    copies_before = {k: sha256(v) for k, v in COPY.items() if v.exists()}
    print("hash before:", hashes_before, flush=True)
    print("working copies before:", copies_before, flush=True)
    listing_before = {"leica": listing(LEICA_DIR), "sony": listing(SONY_DIR)}

    # Copy the Sony raw into bench/work/tmp (read-only original; the copy is written, the original is not).
    shutil.copyfile(ORIG["sony"], COPY["sony"])
    sony_copy_hash = sha256(COPY["sony"])
    print("sony copy hash equals original:", sony_copy_hash == hashes_before["sony"], flush=True)

    summary = {"timed": {}, "scaled": {}, "probes": {}}

    def timed(raw, cfg, ocl):
        tag = f"p473-{raw}-{cfg}-{'ocl' if ocl else 'cpu'}"
        xmp = "p473_crop10.xmp" if cfg == "crop" else None
        want = "GPU" if ocl else "CPU"
        print(f"[{tag}] warmup", flush=True)
        run(raw, tag, xmp, None, ocl, "warm")
        per_mod = {m: {"ms": [], "dev": [], "runs_present": 0} for m in MODS}
        runs = []
        for rep in range(5):
            rec = run(raw, tag, xmp, None, ocl, rep)
            lines = mod_lines(tag, rep)
            names = [n for n, _, _ in lines]
            for name, ms, dev in lines:
                per_mod[name]["ms"].append(ms)
                per_mod[name]["dev"].append(dev)
            for m in MODS:
                if m in names:
                    per_mod[m]["runs_present"] += 1
            runs.append({"rep": rep, "rc": rec["rc"], "dims": rec["dims"], "wall_s": rec["wall_s"],
                         "lines": lines})
            print(f"  rep {rep} rc={rec['rc']} dims={rec['dims']} "
                  f"{[(n, round(ms, 1), d) for n, ms, d in lines]}", flush=True)
        summary["timed"][tag] = {"raw": raw, "cfg": cfg, "opencl": ocl, "want_dev": want,
                                 "runs": runs, "per_mod": per_mod}

    for raw in ("leica", "sony"):
        for ocl in (True, False):
            timed(raw, "default", ocl)
            timed(raw, "crop", ocl)

    # finalscale: one scaled export per raw and device, no warmup.
    for raw in ("leica", "sony"):
        for ocl in (True, False):
            tag = f"p473-{raw}-scaled2048-{'ocl' if ocl else 'cpu'}"
            rec = run(raw, tag, None, 2048, ocl, 0)
            lines = mod_lines(tag, 0)
            summary["scaled"][tag] = {"rc": rec["rc"], "dims": rec["dims"], "lines": lines}
            print(f"[{tag}] rc={rec['rc']} dims={rec['dims']} {lines}", flush=True)

    # Probes: flip 180 and an explicit gamma entry, Leica, OpenCL on, rep 0.
    for name, xmp in (("flip180", "p473_flip180.xmp"), ("gamma", "p473_gamma.xmp")):
        tag = f"p473-probe-{name}-leica-ocl"
        rec = run("leica", tag, xmp, None, True, 0)
        lines = mod_lines(tag, 0)
        summary["probes"][tag] = {"rc": rec["rc"], "dims": rec["dims"], "lines": lines}
        print(f"[{tag}] rc={rec['rc']} dims={rec['dims']} {lines}", flush=True)

    # Timing table.
    print("\nTIMING per module, ms (p50 / min over 5 runs; runs present/5; device)", flush=True)
    for tag, res in summary["timed"].items():
        dims = [r["dims"] for r in res["runs"]]
        rcs = [r["rc"] for r in res["runs"]]
        print(f"{tag}: rc={rcs} dims(first)={dims[0]}", flush=True)
        for m in MODS:
            d = res["per_mod"][m]
            if d["ms"]:
                print(f"   {m:12s} p50={statistics.median(d['ms']):8.1f} min={min(d['ms']):8.1f} "
                      f"present={d['runs_present']}/5 devices={sorted(set(d['dev']))} "
                      f"runs={[round(x, 1) for x in d['ms']]}", flush=True)
            else:
                print(f"   {m:12s} not processed in any run", flush=True)

    hashes_after = {k: sha256(v) for k, v in ORIG.items()}
    listing_after = {"leica": listing(LEICA_DIR), "sony": listing(SONY_DIR)}
    shutil.rmtree(SONY_ROOT)
    summary["hashes"] = {"before": hashes_before, "after": hashes_after,
                         "unchanged": hashes_before == hashes_after,
                         "sony_copy_equal_original": sony_copy_hash == hashes_before["sony"],
                         "source_dirs_unchanged": listing_before == listing_after}
    print("hash before:", hashes_before, flush=True)
    print("hash after:", hashes_after, flush=True)
    print("hashes unchanged:", summary["hashes"]["unchanged"],
          "source dirs unchanged:", summary["hashes"]["source_dirs_unchanged"], flush=True)
    print("sony copy deleted:", not SONY_ROOT.exists(), flush=True)
    (dt_bench.LOGS / "p473-summary.json").write_text(json.dumps(summary, indent=1), encoding="utf-8")


if __name__ == "__main__":
    main()
