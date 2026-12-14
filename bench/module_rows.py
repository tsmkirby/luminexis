"""P4-01: exact per-module rows used in docs/bench/BASELINE.md table B."""
import collections, json, pathlib, sys

LOGS = pathlib.Path(__file__).resolve().parent / "work" / "logs"
WANT = ["exposure", "sharpen", "colorequal", "colorbalancergb", "sigmoid", "colorin",
        "demosaic", "highlights", "channelmixerrgb"]


def st(v):
    s = sorted(v)
    return s[len(s) // 2], s[0]


def rows(prefix):
    agg = collections.defaultdict(list)
    for line in (LOGS / "dt-samples.jsonl").read_text().splitlines():
        if not line.strip():
            continue
        r = json.loads(line)
        if not r["tag"].startswith(prefix):
            continue
        for m, vals in r["modules"].items():
            agg[(r["tag"], m)].extend(v * 1e3 for v in vals)
    return agg


def main():
    prefix = sys.argv[1] if len(sys.argv) > 1 else "mod-"
    agg = rows(prefix)
    tags = sorted({t for t, _ in agg})
    for tag in tags:
        print(f"-- {tag}")
        for m in WANT:
            key = (tag, m)
            if key in agg:
                p, mn = st(agg[key])
                print(f"   {m:16s} {p:7.1f} {mn:7.1f}")


if __name__ == "__main__":
    main()
