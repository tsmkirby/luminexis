"""P4-67: darktable 5.6.2 toneequal (tone equalizer) per-module timing, full resolution, plus checks.

Timing: one toneequal history entry (modversion 2, 72-byte params) appended to the default
history of the corpus Leica M10 (`leica`). Params are darktable's defaults with a visible edit:
+1 EV on the -6, -5 and -4 EV bands (deep_blacks, blacks, shadows). Two configurations of
`details`:
  - EIGF (4, darktable default), default smoothing (sqrt 2), feathering 1.0, iterations 1
  - GUIDED (2, "guided filter"), otherwise identical
each with OpenCL on and off (`--disable-opencl`). 1 warmup + 5 timed runs each. The number
reported is the `took X secs ... processed 'toneequal'` line of `-d perf`.

Checks: rep 0 output TIFFs are kept (bench/work/keep-<tag>_0.tif) and, in --compare mode
(run with the Chromascope venv, which has numpy and tifffile), decoded pixels are compared:
  - toneequal (EIGF) vs no toneequal, same device
  - toneequal (GUIDED) vs no toneequal, same device
  - GUIDED vs EIGF, same device
The kept TIFFs are deleted at the end. The original raw is hashed before and after.

  C:/msys64/ucrt64/bin/python.exe -B bench/p467_toneequal.py            # timing + checks
  C:/dev/Chromascope/.venv/Scripts/python.exe -B bench/p467_toneequal.py --compare
"""
import hashlib, json, pathlib, re, shutil, statistics, struct, subprocess, sys

HERE = pathlib.Path(__file__).resolve().parent
WORK = HERE / "work"
ORIG = pathlib.Path("C:/Dev/LUMINEXIS/spikes/s3_oracle/fixtures/leica_m10.dng")
CORPUS = WORK / "corpus" / "leica.dng"
VENV_PY = "C:/dev/Chromascope/.venv/Scripts/python.exe"

# dt_iop_toneequalizer_params_t, history v2, 72 bytes (ports/lx-op-toneequal/src/lib.rs Params;
# struct in spikes/s4_dt_build/src/src/iop/toneequal.c:170-190, DT_MODULE_INTROSPECTION(2, ...)).
# 18 four-byte fields: nine band gains (-8 EV .. 0 EV: noise, ultra_deep_blacks, deep_blacks,
# blacks, shadows, midtones, highlights, whites, speculars), blending, smoothing, feathering,
# quantization, contrast_boost, exposure_boost, then details (int), method (int), iterations (int).
# Enums: details DT_TONEEQ_GUIDED = 2, DT_TONEEQ_EIGF = 4; method DT_TONEEQ_NORM_2 = 4.
EDIT = {"deep_blacks": 1.0, "blacks": 1.0, "shadows": 1.0}  # -6, -5, -4 EV, +1 EV each
BANDS = ["noise", "ultra_deep_blacks", "deep_blacks", "blacks", "shadows",
         "midtones", "highlights", "whites", "speculars"]
DETAILS_EIGF, DETAILS_GUIDED = 4, 2
METHOD_NORM_2 = 4


def blob(details):
    gains = [EDIT.get(b, 0.0) for b in BANDS]
    out = struct.pack("<9f", *gains)
    out += struct.pack("<f", 5.0)                  # blending (smoothing diameter)
    out += struct.pack("<f", 2.0 ** 0.5)           # smoothing = M_SQRT2_F
    out += struct.pack("<f", 1.0)                  # feathering
    out += struct.pack("<f", 0.0)                  # quantization
    out += struct.pack("<f", 0.0)                  # contrast_boost
    out += struct.pack("<f", 0.0)                  # exposure_boost
    out += struct.pack("<3i", details, METHOD_NORM_2, 1)  # details, method, iterations
    assert len(out) == 72, len(out)
    assert struct.unpack("<i", out[60:64])[0] == details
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
        ("p467-eigf-ocl", "p467-noxmp-ocl", "toneequal EIGF vs no toneequal, OpenCL"),
        ("p467-guided-ocl", "p467-noxmp-ocl", "toneequal GUIDED vs no toneequal, OpenCL"),
        ("p467-guided-ocl", "p467-eigf-ocl", "GUIDED vs EIGF, OpenCL"),
        ("p467-eigf-cpu", "p467-noxmp-cpu", "toneequal EIGF vs no toneequal, CPU"),
        ("p467-guided-cpu", "p467-noxmp-cpu", "toneequal GUIDED vs no toneequal, CPU"),
        ("p467-guided-cpu", "p467-eigf-cpu", "GUIDED vs EIGF, CPU"),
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

    EF, GF = "p467_te_eigf.xmp", "p467_te_guided.xmp"
    make_xmp(dt_bench.XMP / EF, [("toneequal", 2, blob(DETAILS_EIGF))])
    make_xmp(dt_bench.XMP / GF, [("toneequal", 2, blob(DETAILS_GUIDED))])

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

    te_re = re.compile(r"took ([0-9.]+) secs \([0-9.]+ CPU\).*processed `toneequal' on (\w+)")

    def te_lines(tag, rep):
        text = (dt_bench.LOGS / f"dt-{tag}-{rep}.log").read_text(encoding="utf-8")
        return [(float(m.group(1)) * 1000.0, m.group(2)) for m in te_re.finditer(text)]

    results = []
    for name, xmp in (("eigf", EF), ("guided", GF)):
        for ocl in (True, False):
            tag = f"p467-{name}-{'ocl' if ocl else 'cpu'}"
            want_dev = "GPU" if ocl else "CPU"
            print(f"[{tag}] warmup", flush=True)
            sample("leica", tag, xmp, ocl, "warm")
            runs = []
            for rep in range(5):
                rec = sample("leica", tag, xmp, ocl, rep)
                lines = te_lines(tag, rep)
                runs.append((rec["rc"], lines))
                print(f"  rep {rep} rc={rec['rc']} toneequal={lines} wall={rec['wall_s']:.2f}s", flush=True)
            ms = [lines[0][0] for rc, lines in runs if len(lines) == 1]
            ok = all(rc == 0 and len(lines) == 1 and lines[0][1] == want_dev for rc, lines in runs)
            results.append((tag, ms, ok, want_dev))

    # No-toneequal baseline (default history), rep 0 only, kept for the pixel checks.
    for ocl in (True, False):
        tag = f"p467-noxmp-{'ocl' if ocl else 'cpu'}"
        rec = sample("leica", tag, None, ocl, 0)
        print(f"[{tag}] rc={rec['rc']} toneequal lines={te_lines(tag, 0)}", flush=True)

    pathlib.Path.unlink = orig_unlink

    print("\nTIMING toneequal module, ms (p50 / min over 5 runs)")
    for tag, ms, ok, dev in results:
        p50 = statistics.median(ms) if ms else None
        mn = min(ms) if ms else None
        print(f"{tag}: p50={p50:.1f} min={mn:.1f} runs={[round(x, 1) for x in ms]} "
              f"device_ok={ok} (expected {dev})", flush=True)

    print("\nPIXEL CHECKS (rep 0 outputs)", flush=True)
    r = subprocess.run([VENV_PY, "-B", str(pathlib.Path(__file__).resolve()), "--compare"],
                       capture_output=True, text=True)
    print(r.stdout + r.stderr, flush=True)

    for p in WORK.glob("keep-p467-*_0.tif"):
        p.unlink()
    print("kept TIFFs deleted:", not list(WORK.glob("keep-p467-*_0.tif")), flush=True)

    print("hash after", ORIG, sha256(ORIG), "corpus copy", sha256(CORPUS), flush=True)


if __name__ == "__main__":
    if "--compare" in sys.argv:
        compare()
    else:
        main()
