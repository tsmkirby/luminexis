"""P4-68: darktable 5.6.2 highlights (highlight reconstruction) per-module timing, full resolution, plus checks.

Timing: one highlights history entry (modversion 4, 48-byte params) per configuration, on the corpus
Leica M10 (`leica`). The entry is written as the only history item of a fresh XMP (bench/make_xmp.py
writes a complete history, it does not merge with darktable's default history). With
auto_presets_applied=0, darktable applies its raw defaults first (highlights = inpaint opposed, clip 1.0),
and our highlights entry takes that module instance (same multi_priority 0, empty multi_name). The
driver checks that exactly one `processed 'highlights'` line is logged per run, so no duplicate
highlights instance is processed.

Reconstruction modes (dt_iop_highlights_mode_t, highlights.c:57-65): clip 0, LCh 1, inpaint colour 2,
guided Laplacian 3, segmentation 4, inpaint opposed 5. Every timed mode uses clip = 0.5 so that a large
area is treated as clipped (the darktable default 1.0 clips almost nothing on a normally exposed raw).
  - laplacian: iterations 30, scales 6 (WAVELETS_7_SCALE), noise_level 0 (darktable defaults)
  - segments: recovery 1 (DT_RECOVERY_MODE_SMALL, "small segments"), strength 0.5, candidating 0.4,
    combine 2.0 (defaults)
  - all others: darktable defaults for the other fields (blendL 1.0, blendC 0.0, candidating 0.4,
    combine 2.0, solid_color 0.0)
Each mode runs with OpenCL on and with `--disable-opencl`. 1 warmup + 5 timed runs each. The number
reported is the `took X secs ... processed 'highlights'` line of `-d perf`; the device is taken from the
same line.

Checks (rep 0 outputs are kept as bench/work/keep-<tag>_0.tif and compared in --compare mode, run with
the Chromascope venv which has numpy and tifffile):
  - each mode at clip 0.5 vs clip mode (0) at clip 0.5, same device
  - each mode at clip 0.5 vs the same mode at clip 1.0 (darktable default threshold), same device
  - opposed at clip 1.0 vs no-XMP default history, same device (expected identical if the XMP entry
    replaces the default highlights instance with the same parameters)
The kept TIFFs are deleted at the end. The original raw and the working copy are hashed before and after.

  C:/msys64/ucrt64/bin/python.exe -B bench/p468_highlights.py            # timing + checks
  C:/dev/Chromascope/.venv/Scripts/python.exe -B bench/p468_highlights.py --compare
"""
import hashlib, json, pathlib, re, shutil, statistics, struct, subprocess, sys

HERE = pathlib.Path(__file__).resolve().parent
WORK = HERE / "work"
ORIG = pathlib.Path("C:/Dev/LUMINEXIS/spikes/s3_oracle/fixtures/leica_m10.dng")
CORPUS = WORK / "corpus" / "leica.dng"
VENV_PY = "C:/dev/Chromascope/.venv/Scripts/python.exe"

# dt_iop_highlights_params_t, module version 4, 48 bytes (ports/lx-op-highlights/src/lib.rs Params;
# struct in spikes/s4_dt_build/src/src/iop/highlights.c:104-122, DT_MODULE_INTROSPECTION(4, ...)).
# Twelve 4-byte fields: mode, blendL, blendC, strength, clip, noise_level, iterations, scales,
# candidating, combine, recovery, solid_color.
MODVERSION = 4
MODE = {"clip": 0, "lch": 1, "inpaint": 2, "laplacian": 3, "segments": 4, "opposed": 5}
RECOVERY_SMALL = 1
SCALES_7 = 6  # WAVELETS_7_SCALE, darktable default

# name -> params overrides (defaults: blendL 1.0, blendC 0.0, strength 0, clip 1.0, noise 0,
# iterations 30, scales 6, candidating 0.4, combine 2.0, recovery 0, solid_color 0).
CONFIGS = {
    "clip": dict(mode=MODE["clip"], clip=0.5),
    "lch": dict(mode=MODE["lch"], clip=0.5),
    "inpaint": dict(mode=MODE["inpaint"], clip=0.5),
    "laplacian": dict(mode=MODE["laplacian"], clip=0.5, iterations=30, scales=SCALES_7),
    "segments": dict(mode=MODE["segments"], clip=0.5, strength=0.5, recovery=RECOVERY_SMALL),
    "opposed": dict(mode=MODE["opposed"], clip=0.5),
}
NAMES = list(CONFIGS)


def blob(mode, blend_l=1.0, blend_c=0.0, strength=0.0, clip=1.0, noise_level=0.0, iterations=30,
         scales=SCALES_7, candidating=0.4, combine=2.0, recovery=0, solid_color=0.0):
    out = struct.pack("<i", mode)
    out += struct.pack("<3f", blend_l, blend_c, strength)
    out += struct.pack("<f", clip)
    out += struct.pack("<f", noise_level)
    out += struct.pack("<2i", iterations, scales)
    out += struct.pack("<2f", candidating, combine)
    out += struct.pack("<i", recovery)
    out += struct.pack("<f", solid_color)
    assert len(out) == 48, len(out)
    assert struct.unpack("<i", out[0:4])[0] == mode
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

    pairs = []
    for dev in ("ocl", "cpu"):
        for name in NAMES:
            if name != "clip":
                pairs.append((f"p468-{name}-{dev}", f"p468-clip-{dev}",
                              f"{name} clip 0.5 vs clip mode clip 0.5, {dev}"))
            pairs.append((f"p468-{name}-{dev}", f"p468-{name}-clip1-{dev}",
                          f"{name} clip 0.5 vs clip 1.0 (default threshold), {dev}"))
        pairs.append((f"p468-opposed-clip1-{dev}", f"p468-noxmp-{dev}",
                      f"opposed clip 1.0 vs no-XMP default history, {dev}"))
    for a, b, label in pairs:
        shape, dt, npix, pix, vals, mx = diff(a, b)
        print(f"PIXDIFF {label}: shape={shape} dtype={dt} pixels={npix} "
              f"differing_pixels={pix} differing_values={vals} max_abs={mx:.6g}", flush=True)


def main():
    sys.path.insert(0, str(HERE))
    import dt_bench
    from make_xmp import make_xmp

    dt_bench.XMP.mkdir(parents=True, exist_ok=True)
    orig_hash_orig, orig_hash_copy = sha256(ORIG), sha256(CORPUS)
    print("hash before", ORIG, orig_hash_orig, "corpus copy", orig_hash_copy, flush=True)

    xmp_of = {}
    for name in NAMES:
        for clip_tag, clip in (("", None), ("-clip1", 1.0)):
            key = name + clip_tag
            fname = f"p468_hl_{key}.xmp"
            kw = dict(CONFIGS[name])
            if clip is not None:
                kw["clip"] = clip
            make_xmp(dt_bench.XMP / fname, [("highlights", MODVERSION, blob(**kw))])
            xmp_of[key] = fname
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

    hl_re = re.compile(r"took ([0-9.]+) secs \([0-9.]+ CPU\).*processed `highlights' on (\w+)")

    def hl_lines(tag, rep):
        text = (dt_bench.LOGS / f"dt-{tag}-{rep}.log").read_text(encoding="utf-8")
        return [(float(m.group(1)) * 1000.0, m.group(2)) for m in hl_re.finditer(text)]

    results = []
    for ocl in (True, False):
        dev = "ocl" if ocl else "cpu"
        for name in NAMES:
            tag = f"p468-{name}-{dev}"
            want_dev = "GPU" if ocl else "CPU"
            print(f"[{tag}] warmup", flush=True)
            sample("leica", tag, xmp_of[name], ocl, "warm")
            runs = []
            for rep in range(5):
                rec = sample("leica", tag, xmp_of[name], ocl, rep)
                lines = hl_lines(tag, rep)
                runs.append((rec["rc"], lines))
                print(f"  rep {rep} rc={rec['rc']} highlights={lines} wall={rec['wall_s']:.2f}s", flush=True)
            ms = [lines[0][0] for rc, lines in runs if len(lines) == 1]
            devs = sorted({d for rc, lines in runs for _, d in lines})
            one_line = all(rc == 0 and len(lines) == 1 for rc, lines in runs)
            results.append((tag, ms, one_line, devs, want_dev))

    # Clip 1.0 (darktable default threshold), same mode, rep 0 only, kept for the pixel checks.
    for ocl in (True, False):
        dev = "ocl" if ocl else "cpu"
        for name in NAMES:
            tag = f"p468-{name}-clip1-{dev}"
            rec = sample("leica", tag, xmp_of[name + "-clip1"], ocl, 0)
            print(f"[{tag}] rc={rec['rc']} highlights lines={hl_lines(tag, 0)}", flush=True)

    # No-XMP baseline (darktable default history, highlights = inpaint opposed, clip 1.0), rep 0.
    for ocl in (True, False):
        dev = "ocl" if ocl else "cpu"
        tag = f"p468-noxmp-{dev}"
        rec = sample("leica", tag, None, ocl, 0)
        print(f"[{tag}] rc={rec['rc']} highlights lines={hl_lines(tag, 0)}", flush=True)

    pathlib.Path.unlink = orig_unlink

    print("\nTIMING highlights module, ms (p50 / min over 5 runs)")
    for tag, ms, one_line, devs, dev in results:
        p50 = statistics.median(ms) if ms else None
        mn = min(ms) if ms else None
        print(f"{tag}: p50={p50:.1f} min={mn:.1f} runs={[round(x, 1) for x in ms]} "
              f"devices={devs} one_line_per_run={one_line} (expected {dev})", flush=True)

    print("\nPIXEL CHECKS (rep 0 outputs)", flush=True)
    r = subprocess.run([VENV_PY, "-B", str(pathlib.Path(__file__).resolve()), "--compare"],
                       capture_output=True, text=True)
    print(r.stdout + r.stderr, flush=True)

    for p in WORK.glob("keep-p468-*_0.tif"):
        p.unlink()
    print("kept TIFFs deleted:", not list(WORK.glob("keep-p468-*_0.tif")), flush=True)

    after_orig, after_copy = sha256(ORIG), sha256(CORPUS)
    print("hash after", ORIG, after_orig, "corpus copy", after_copy, flush=True)
    print("hash unchanged:", orig_hash_orig == after_orig and orig_hash_copy == after_copy, flush=True)


if __name__ == "__main__":
    if "--compare" in sys.argv:
        compare()
    else:
        main()
