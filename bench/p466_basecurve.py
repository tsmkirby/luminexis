"""P4-66: darktable 5.6.2 basecurve per-module timing, full resolution, plus checks.

Timing: one basecurve history entry (modversion 6, 520-byte params) appended to the
default history of the corpus Leica M10 (`leica`). Two configurations of the params,
exposure_fusion = 0 and exposure_fusion = 2 (exposure_stops 1.0, exposure_bias 1.0),
each with OpenCL on and off (`--disable-opencl`). 1 warmup + 5 timed runs each. The
number reported is the `took X secs ... processed 'basecurve'` line of `-d perf`.

Checks: rep 0 output TIFFs are kept (bench/work/keep-<tag>_0.tif) and, in --compare mode
(run with the Chromascope venv, which has numpy and tifffile), decoded pixels are compared:
  - basecurve (fusion 0) vs no basecurve, same device
  - fusion 2 vs fusion 0, same device
The kept TIFFs are deleted at the end. The original raw is hashed before and after.

  C:/msys64/ucrt64/bin/python.exe -B bench/p466_basecurve.py            # timing + checks
  C:/dev/Chromascope/.venv/Scripts/python.exe -B bench/p466_basecurve.py --compare
"""
import hashlib, json, pathlib, re, shutil, statistics, struct, subprocess, sys

HERE = pathlib.Path(__file__).resolve().parent
WORK = HERE / "work"
ORIG = pathlib.Path("C:/Dev/LUMINEXIS/spikes/s3_oracle/fixtures/leica_m10.dng")
CORPUS = WORK / "corpus" / "leica.dng"
VENV_PY = "C:/dev/Chromascope/.venv/Scripts/python.exe"

# dt_iop_basecurve_params_t, history v6, 520 bytes (docs/ports/basecurve.md; struct in
# ports/lx-op-basecurve/cref/trace_basecurve.c:59-73, DT_MODULE_INTROSPECTION(6, ...)).
# Curve: basecurve[3][20] of (x,y) f32 = 480 bytes, then basecurve_nodes[3] @480,
# basecurve_type[3] @492, exposure_fusion @504, exposure_stops @508, exposure_bias @512,
# preserve_colors @516.
# Curve used: darktable's built-in "neutral" preset (basecurve_presets, trace_basecurve.c),
# 6 nodes, MONOTONE_HERMITE (2), preserve_colors LUMINANCE (1). The preset's stored
# stops/bias are 0, which darktable replaces with 1.0 when fusion is 0 (trace line 408);
# here stops = 1.0 and bias = 1.0 are written explicitly, the introspection defaults.
NEUTRAL = [(0.0, 0.0), (0.005, 0.0025), (0.15, 0.3), (0.4, 0.7), (0.75, 0.95), (1.0, 1.0)]


def blob(fusion):
    curve = []
    for c in range(3):
        nodes = NEUTRAL if c == 0 else []
        for n in range(20):
            x, y = nodes[n] if n < len(nodes) else (0.0, 0.0)
            curve += [x, y]
    out = struct.pack("<120f", *curve)
    out += struct.pack("<3i", len(NEUTRAL), 0, 0)
    out += struct.pack("<3i", 2, 2, 2)
    out += struct.pack("<i", fusion)
    out += struct.pack("<f", 1.0)
    out += struct.pack("<f", 1.0)
    out += struct.pack("<i", 1)
    assert len(out) == 520, len(out)
    assert struct.unpack("<i", out[504:508])[0] == fusion
    return out.hex()


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def compare():
    import numpy as np
    import tifffile

    def load(tag):
        return tifffile.imread(WORK / f"keep-{tag}_0.tif")

    def diff(a, b):
        A, B = load(a), load(b)
        assert A.shape == B.shape, (A.shape, B.shape)
        ne = (A != B) & ~(np.isnan(A) & np.isnan(B))
        h, w = A.shape[0], A.shape[1]
        pix = int(ne.reshape(h * w, -1).any(axis=1).sum())
        return A.shape, str(A.dtype), h * w, pix, int(ne.sum()), float(np.nanmax(np.abs(A - B)))

    pairs = [
        ("p466-f0-ocl", "p466-noxmp-ocl", "basecurve on (fusion 0) vs no basecurve, OpenCL"),
        ("p466-f2-ocl", "p466-noxmp-ocl", "fusion 2 vs no basecurve, OpenCL"),
        ("p466-f2-ocl", "p466-f0-ocl", "fusion 2 vs fusion 0, OpenCL"),
        ("p466-f0-cpu", "p466-noxmp-cpu", "basecurve on (fusion 0) vs no basecurve, CPU"),
        ("p466-f2-cpu", "p466-noxmp-cpu", "fusion 2 vs no basecurve, CPU"),
        ("p466-f2-cpu", "p466-f0-cpu", "fusion 2 vs fusion 0, CPU"),
    ]
    for a, b, label in pairs:
        shape, dt, npix, pix, vals, mx = diff(a, b)
        print(f"PIXDIFF {label}: shape={shape} dtype={dt} pixels={npix} "
              f"differing_pixels={pix} differing_values={vals} max_abs={mx:.6g}", flush=True)


def main():
    sys.path.insert(0, str(HERE))
    import dt_bench
    from make_xmp import make_xmp

    print("hash before", ORIG, sha256(ORIG), "corpus copy", sha256(CORPUS), flush=True)

    F0, F2 = "p466_bc_f0.xmp", "p466_bc_f2.xmp"
    make_xmp(dt_bench.XMP / F0, [("basecurve", 6, blob(0))])
    make_xmp(dt_bench.XMP / F2, [("basecurve", 6, blob(2))])

    # Keep rep 0 output TIFFs for the pixel checks (names end in _0.tif).
    orig_unlink = pathlib.Path.unlink

    def keep_unlink(self, *a, **k):
        if self.suffix == ".tif" and self.name.endswith("_0.tif"):
            shutil.copyfile(self, WORK / ("keep-" + self.name))
        return orig_unlink(self, *a, **k)

    pathlib.Path.unlink = keep_unlink

    def sample(raw, tag, xmp, ocl, rep):
        rec = dt_bench.run_once(raw, tag, xmp, None, ocl, rep)
        with open(dt_bench.LOGS / "dt-samples.jsonl", "a", encoding="utf-8") as fh:
            fh.write(json.dumps(rec) + "\n")
        return rec

    bc_re = re.compile(r"took ([0-9.]+) secs \([0-9.]+ CPU\).*processed `basecurve' on (\w+)")

    def bc_lines(tag, rep):
        text = (dt_bench.LOGS / f"dt-{tag}-{rep}.log").read_text(encoding="utf-8")
        return [(float(m.group(1)) * 1000.0, m.group(2)) for m in bc_re.finditer(text)]

    results = []
    for fusion, xmp in ((0, F0), (2, F2)):
        for ocl in (True, False):
            tag = f"p466-f{fusion}-{'ocl' if ocl else 'cpu'}"
            want_dev = "GPU" if ocl else "CPU"
            print(f"[{tag}] warmup", flush=True)
            sample("leica", tag, xmp, ocl, "warm")
            runs = []
            for rep in range(5):
                rec = sample("leica", tag, xmp, ocl, rep)
                lines = bc_lines(tag, rep)
                runs.append((rec["rc"], lines))
                print(f"  rep {rep} rc={rec['rc']} basecurve={lines} wall={rec['wall_s']:.2f}s", flush=True)
            ms = [lines[0][0] for rc, lines in runs if len(lines) == 1]
            ok = all(rc == 0 and len(lines) == 1 and lines[0][1] == want_dev for rc, lines in runs)
            results.append((tag, ms, ok, want_dev))

    # No-basecurve baseline (default history), rep 0 only, kept for the pixel checks.
    for ocl in (True, False):
        tag = f"p466-noxmp-{'ocl' if ocl else 'cpu'}"
        rec = sample("leica", tag, None, ocl, 0)
        print(f"[{tag}] rc={rec['rc']} basecurve lines={bc_lines(tag, 0)}", flush=True)

    pathlib.Path.unlink = orig_unlink

    print("\nTIMING basecurve module, ms (p50 / min over 5 runs)")
    for tag, ms, ok, dev in results:
        p50 = statistics.median(ms) if ms else None
        mn = min(ms) if ms else None
        print(f"{tag}: p50={p50:.1f} min={mn:.1f} runs={[round(x, 1) for x in ms]} "
              f"device_ok={ok} (expected {dev})", flush=True)

    print("\nPIXEL CHECKS (rep 0 outputs)", flush=True)
    r = subprocess.run([VENV_PY, "-B", str(pathlib.Path(__file__).resolve()), "--compare"],
                       capture_output=True, text=True)
    print(r.stdout + r.stderr, flush=True)

    for p in WORK.glob("keep-p466-*_0.tif"):
        p.unlink()
    print("kept TIFFs deleted:", not list(WORK.glob("keep-p466-*_0.tif")), flush=True)

    print("hash after", ORIG, sha256(ORIG), "corpus copy", sha256(CORPUS), flush=True)


if __name__ == "__main__":
    if "--compare" in sys.argv:
        compare()
    else:
        main()
