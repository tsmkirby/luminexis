"""Diff S6 bridge float buffers against spikes/s3_oracle/oracle.py (CPU, linear Rec.2020)."""
import hashlib, json, sys, pathlib
import numpy as np

ROOT = pathlib.Path(__file__).resolve().parent
S3 = ROOT.parent / "s3_oracle"
sys.path.insert(0, str(S3))
import oracle  # noqa: E402

FIXTURES = {
    "leica": pathlib.Path(r"C:\Users\tsmki\AppData\Local\Temp\claude\ff880137324c2f54\b3604184-b6e5-4642-8a0b-9a7b4f1e0e71\scratchpad\raw_dl\leica_m10.dng"),
    "canon": pathlib.Path(r"C:\Users\tsmki\AppData\Local\Temp\claude\ff880137324c2f54\b3604184-b6e5-4642-8a0b-9a7b4f1e0e71\scratchpad\raw_dl\canon_r6.cr3"),
}

def sha256(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()

def load_f32(path, w, h):
    a = np.fromfile(path, dtype="<f4")
    need = w * h * 4
    if a.size != need:
        raise SystemExit(f"{path} has {a.size} floats, expected {need}")
    return a.reshape(h, w, 4)

def main():
    manifest_path = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "work" / "manifest.json")
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    before = {k: sha256(v) for k, v in FIXTURES.items()}
    out = {"fixture_sha256_before": before, "cases": {}}
    for case in manifest["oracle"]:
        raw = case["raw"]
        xmp = case["xmp"]
        print(f"oracle {case['name']}", flush=True)
        ref = oracle.render(raw, xmp, "rec2020_linear", False)
        got = load_f32(case["file"], case["w"], case["h"])
        rgb = got[..., :3]
        if ref.shape != rgb.shape:
            out["cases"][case["name"]] = {"error": f"shape {rgb.shape} vs {ref.shape}"}
            print("  SHAPE", rgb.shape, ref.shape, flush=True)
            continue
        d = np.abs(rgb - ref)
        rec = {
            "max_abs": float(d.max()),
            "mean_abs": float(d.mean()),
            "p99": float(np.percentile(d, 99)),
            "bridge_mean_rgb": rgb.reshape(-1, 3).mean(0).tolist(),
            "oracle_mean_rgb": ref.reshape(-1, 3).mean(0).tolist(),
            "alpha_max": float(np.max(np.abs(got[..., 3]))),
            "alpha_min": float(got[..., 3].min()),
            "oracle_s": oracle.last_render_seconds,
            "bridge_s": case["render_s"],
            "w": case["w"],
            "h": case["h"],
        }
        out["cases"][case["name"]] = rec
        print(f"  max {rec['max_abs']:.3e} mean {rec['mean_abs']:.3e} alpha_max {rec['alpha_max']:.3e}", flush=True)
        del ref, got, rgb, d
    after = {k: sha256(v) for k, v in FIXTURES.items()}
    out["fixture_sha256_after"] = after
    out["fixtures_unchanged"] = before == after
    dest = ROOT / "work" / "oracle_diff.json"
    dest.write_text(json.dumps(out, indent=1), encoding="utf-8")
    print("wrote", dest, "unchanged", out["fixtures_unchanged"], flush=True)

if __name__ == "__main__":
    main()
