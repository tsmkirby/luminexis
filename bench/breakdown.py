"""P4-01: where darktable's wall time goes, per configuration.

wall (measured by us) = process start + decode + pipeline + encode/write + exit.
The log gives decode (`dt_dev_load_raw`), the pipeline total, and darktable's
own clock at the `exported to` line, so file write is the remainder up to that
line. Printed as p50/min in ms.
"""
import collections, json, pathlib

LOGS = pathlib.Path(__file__).resolve().parent / "work" / "logs"


def p50_min(v):
    s = sorted(v)
    return s[len(s) // 2], s[0]


def main():
    recs = [json.loads(l) for l in (LOGS / "dt-samples.jsonl").read_text().splitlines() if l.strip()]
    agg = collections.defaultdict(lambda: collections.defaultdict(list))
    for r in recs:
        k = r["tag"]
        for f in ("wall_s", "load_s", "pipeline_s", "exported_at_s", "pipeline_cpu_s"):
            if r.get(f) is not None:
                agg[k][f].append(r[f] * 1e3)
    print(f"{'config':22s} {'n':>2s} {'wall':>7s} {'decode':>7s} {'pipeline':>9s} {'write':>7s} {'startup':>8s} {'cpu_s':>7s}")
    for k in sorted(agg):
        d = agg[k]
        if "exported_at_s" not in d or (len(sys.argv) > 1 and sys.argv[1] not in k):
            continue
        n = len(d["wall_s"])
        write = [e - p - l for e, p, l in zip(d["exported_at_s"], d["pipeline_s"], d["load_s"])]
        startup = [w - e for w, e in zip(d["wall_s"], d["exported_at_s"])]
        print(f"{k:22s} {n:2d} {p50_min(d['wall_s'])[0]:7.0f} {p50_min(d['load_s'])[0]:7.0f} "
              f"{p50_min(d['pipeline_s'])[0]:9.0f} {p50_min(write)[0]:7.0f} {p50_min(startup)[0]:8.0f} "
              f"{p50_min(d['pipeline_cpu_s'])[0] / 1e3:7.2f}")


if __name__ == "__main__":
    main()
