"""P4-70: darktable per-module times for the GPU-twin speed comparison, Leica M10 full resolution.

Modules that the default history already runs (rawprepare, temperature, highlights, colorin,
channelmixerrgb, exposure, sigmoid, colorout) are timed from the default-history runs. AgX is not in
darktable's default history, so it is timed from one agx XMP entry (version 7, 144-byte default params)
appended to the default history. Each configuration: OpenCL on and off (`--disable-opencl`),
1 warmup + 5 timed runs, the `took X secs ... processed 'module' on DEVICE` lines of `-d perf`.

Checks: the agx run must log `processed 'agx'` in every timed run and the default run must not;
rep 0 outputs are kept and, in --compare mode (run with the Chromascope venv, which has numpy and
tifffile), decoded pixels of the AgX run are compared with the default run on the same device.
The original M10 raw and its corpus copy are hashed before and after.

  C:/msys64/ucrt64/bin/python.exe -B bench/p470_gpu_twin_speed.py            # timing + checks
  C:/dev/Chromascope/.venv/Scripts/python.exe -B bench/p470_gpu_twin_speed.py --compare
"""
import hashlib, json, pathlib, shutil, statistics, struct, subprocess, sys

HERE = pathlib.Path(__file__).resolve().parent
WORK = HERE / "work"
ORIG = pathlib.Path("C:/Dev/LUMINEXIS/spikes/s3_oracle/fixtures/leica_m10.dng")
CORPUS = WORK / "corpus" / "leica.dng"
VENV_PY = "C:/dev/Chromascope/.venv/Scripts/python.exe"
AGX_XMP = "p470_agx.xmp"
AGX_VERSION = 7  # DT_MODULE_INTROSPECTION(7, dt_iop_agx_params_t), spikes/s4_dt_build/src/src/iop/agx.c:41

# dt_iop_agx_params_t in declaration order (agx.c:98-156), defaults from its $DEFAULT annotations.
# f = float, i = gboolean / enum (int). 36 four-byte fields = 144 bytes.
AGX_FIELDS = [
    ("f", 0.0), ("f", 1.0), ("f", 1.0), ("f", 1.0), ("f", 0.6),          # look
    ("f", -10.0), ("f", 6.5), ("f", 0.1),                                # log range, dyn range scaling
    ("f", 0.606060606061), ("f", 0.18), ("f", 3.0), ("f", 0.0), ("f", 0.0),
    ("f", 1.5), ("f", 3.3), ("f", 2.2),                                  # curve
    ("i", 0),                                                            # auto_gamma
    ("f", 0.0), ("f", 1.0),                                              # target black / white
    ("i", 2), ("i", 0),                                                  # base_primaries (REC2020), disable adjustments
    ("f", 0.0), ("f", 0.0), ("f", 0.0), ("f", 0.0), ("f", 0.0), ("f", 0.0),   # red/green/blue inset, rotation
    ("f", 1.0), ("f", 1.0),                                              # master outset, unrotation
    ("f", 0.0), ("f", 0.0), ("f", 0.0), ("f", 0.0), ("f", 0.0), ("f", 0.0),   # per-primary outset, unrotation
    ("i", 0),                                                            # completely_reverse_primaries
]

MODULES = ["rawprepare", "temperature", "highlights", "colorin", "channelmixerrgb",
           "exposure", "sigmoid", "agx", "colorout"]


def agx_blob():
    out = b"".join(struct.pack("<f" if k == "f" else "<i", v) for k, v in AGX_FIELDS)
    assert len(out) == 144, len(out)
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

    def diff(a, b):
        A = tifffile.imread(WORK / f"keep-{a}_0.tif")
        B = tifffile.imread(WORK / f"keep-{b}_0.tif")
        assert A.shape == B.shape, (A.shape, B.shape)
        ne = (A != B) & ~(np.isnan(A) & np.isnan(B))
        h, w = A.shape[0], A.shape[1]
        pix = int(ne.reshape(h * w, -1).any(axis=1).sum())
        return A.shape, str(A.dtype), h * w, pix, int(ne.sum()), float(np.nanmax(np.abs(A - B)))

    pairs = [
        ("p470-agx-ocl", "p470-default-ocl", "AgX entry vs default history, OpenCL"),
        ("p470-agx-cpu", "p470-default-cpu", "AgX entry vs default history, CPU"),
    ]
    for a, b, label in pairs:
        shape, dt, npix, pix, vals, mx = diff(a, b)
        print(f"PIXDIFF {label}: shape={shape} dtype={dt} pixels={npix} "
              f"differing_pixels={pix} differing_values={vals} max_abs={mx:.6g}", flush=True)


def main():
    sys.path.insert(0, str(HERE))
    import dt_bench
    from make_xmp import make_xmp

    print("darktable-cli", subprocess.run([str(dt_bench.DT), "--version"], capture_output=True,
                                          text=True).stdout.strip().splitlines()[0], flush=True)
    print("hash before", ORIG, sha256(ORIG), "corpus copy", sha256(CORPUS), flush=True)

    make_xmp(dt_bench.XMP / AGX_XMP, [("agx", AGX_VERSION, agx_blob())])

    # Keep rep 0 output TIFFs for the pixel checks (names end in _0.tif).
    orig_unlink = pathlib.Path.unlink

    def keep_unlink(self, *a, **k):
        if self.suffix == ".tif" and self.name.endswith("_0.tif"):
            shutil.copyfile(self, WORK / ("keep-" + self.name))
        return orig_unlink(self, *a, **k)

    pathlib.Path.unlink = keep_unlink

    mod_re = dt_bench.MOD_RE

    def mods(tag, rep):
        text = (dt_bench.LOGS / f"dt-{tag}-{rep}.log").read_text(encoding="utf-8")
        return [(m.group(3), float(m.group(1)) * 1000.0, m.group(4)) for m in mod_re.finditer(text)]

    summary = {}
    for ocl in (True, False):
        for entry, xmp in (("default", None), ("agx", AGX_XMP)):
            dev = "ocl" if ocl else "cpu"
            tag = f"p470-{entry}-{dev}"
            print(f"[{tag}] warmup", flush=True)
            dt_bench.run_once("leica", tag, xmp, None, ocl, "warm")
            runs = []
            for rep in range(5):
                rec = dt_bench.run_once("leica", tag, xmp, None, ocl, rep)
                m = mods(tag, rep)
                names = [x[0] for x in m]
                ok_agx = ("agx" in names) == (entry == "agx")
                runs.append({"rc": rec["rc"], "wall_s": rec["wall_s"], "mods": m, "ok_agx": ok_agx})
                print(f"  rep {rep} rc={rec['rc']} wall={rec['wall_s']:.2f}s "
                      f"agx_check={'ok' if ok_agx else 'FAIL'} "
                      f"{ {n: (round(t, 1), d) for n, t, d in m if n in MODULES} }", flush=True)
            summary[tag] = runs

    pathlib.Path.unlink = orig_unlink

    print("\nTIMING, Leica M10 full resolution, ms (p50 / min over 5 runs; device from -d perf)")
    stats = {}
    for tag, runs in summary.items():
        print(f"\n{tag}: rc={[r['rc'] for r in runs]} agx_check={all(r['ok_agx'] for r in runs)}")
        per = {}
        for r in runs:
            seen = {}
            for n, t, d in r["mods"]:
                seen.setdefault(n, (t, d))  # first occurrence per run
            for n, (t, d) in seen.items():
                per.setdefault(n, {"ms": [], "dev": set()})
                per[n]["ms"].append(t)
                per[n]["dev"].add(d)
        for n in MODULES:
            if n not in per:
                continue
            ms = per[n]["ms"]
            p50, mn = statistics.median(ms), min(ms)
            devs = "/".join(sorted(per[n]["dev"]))
            print(f"  {n:18s} p50={p50:9.3f} min={mn:9.3f} n={len(ms)} device={devs}")
            stats.setdefault(tag, {})[n] = {"p50": p50, "min": mn, "n": len(ms), "dev": devs,
                                             "runs": ms}
    (dt_bench.LOGS / "p470-summary.json").write_text(json.dumps(stats, indent=1), encoding="utf-8")

    print("\nPIXEL CHECKS (rep 0 outputs)", flush=True)
    r = subprocess.run([VENV_PY, "-B", str(pathlib.Path(__file__).resolve()), "--compare"],
                       capture_output=True, text=True)
    print(r.stdout + r.stderr, flush=True)

    for p in WORK.glob("keep-p470-*_0.tif"):
        p.unlink()
    print("kept TIFFs deleted:", not list(WORK.glob("keep-p470-*_0.tif")), flush=True)
    print("hash after", ORIG, sha256(ORIG), "corpus copy", sha256(CORPUS), flush=True)


if __name__ == "__main__":
    if "--compare" in sys.argv:
        compare()
    else:
        main()
