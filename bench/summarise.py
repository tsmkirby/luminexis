"""Summarise bench/work/logs/dt-samples.jsonl: p50/min per configuration.

Also reports the per-module times the same way, and flags any run whose OpenCL
state does not match the request (a silent CPU fallback would otherwise look
like a very fast or very slow GPU run).
"""
import collections, json, pathlib, statistics, sys

HERE = pathlib.Path(__file__).resolve().parent
SAMPLES = HERE / "work" / "logs" / "dt-samples.jsonl"


def pct(v, p):
    s = sorted(v)
    return s[round(p * (len(s) - 1))]


def main():
    recs = [json.loads(l) for l in SAMPLES.read_text(encoding="utf-8").splitlines() if l.strip()]
    mods = collections.defaultdict(lambda: collections.defaultdict(lambda: collections.defaultdict(list)))
    whole = collections.defaultdict(lambda: collections.defaultdict(list))
    gpu_mismatch = []
    for r in recs:
        key = r["tag"]
        for field in ("wall_s", "pipeline_s", "pipeline_cpu_s", "load_s", "exported_at_s"):
            if r.get(field) is not None:
                whole[key][field].append(r[field] * 1e3)
        for mod, vals in r["modules"].items():
            mods[key][mod]["wall_ms"].extend(v * 1e3 for v in vals)
        for mod, vals in r.get("mod_cpu", {}).items():
            mods[key][mod]["cpu_ms"].extend(v * 1e3 for v in vals)
        if r["opencl"] and r.get("events") is None:
            gpu_mismatch.append(key)
        if not r["opencl"] and r.get("gpu") == "YES AVAILABLE ENABLED":
            gpu_mismatch.append(key + " (opencl left on)")

    print("== whole pipe (ms) ==")
    print(f"{'config':40s} {'n':>2s} {'wall p50':>9s} {'wall min':>9s} {'pipe p50':>9s} {'pipe min':>9s} {'cpu p50':>9s}")
    for key in sorted(whole):
        w = whole[key]
        n = len(w["wall_s"])
        print(f"{key:40s} {n:2d} {pct(w['wall_s'],0.5):9.0f} {min(w['wall_s']):9.0f} "
              f"{pct(w['pipeline_s'],0.5):9.0f} {min(w['pipeline_s']):9.0f} "
              f"{pct(w['pipeline_cpu_s'],0.5):9.0f}")

    print("\n== per module (ms, darktable's own per-piece figure) ==")
    for key in sorted(mods):
        print(f"-- {key}")
        for mod in ("rawprepare", "temperature", "highlights", "demosaic", "exposure",
                    "colorin", "channelmixerrgb", "sharpen", "colorequal",
                    "colorbalancergb", "sigmoid", "finalscale", "colorout"):
            if mod not in mods[key]:
                continue
            d = mods[key][mod]
            print(f"   {mod:16s} n={len(d['wall_ms']):2d} p50 {pct(d['wall_ms'],0.5):7.1f} "
                  f"min {min(d['wall_ms']):7.1f} cpu_p50 {pct(d['cpu_ms'],0.5):7.1f}")

    if gpu_mismatch:
        print("\n!! OpenCL state mismatches:", sorted(set(gpu_mismatch)))


if __name__ == "__main__":
    main()
