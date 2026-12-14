"""P4-01: p50/min of the lx-app UI metrics across repeated --bench-latency runs.

Reads the `lx-bench-<tag>-<n>.log` files written by bench/lx_bench.ps1 and
prints one row per (swaps, metric) with p50 across runs, the worst run's p50,
and the best run's min.
"""
import pathlib, re, statistics

LOGS = pathlib.Path(__file__).resolve().parent / "work" / "logs"

METRICS = {
    "slider live drag": r"live drag frame \d+x\d+.*?: p50=([0-9.]+) ms p95=[0-9.]+ ms min=([0-9.]+)",
    "slider committed frame": r"slider input -> committed frame \(.*?\): p50=([0-9.]+) ms p95=[0-9.]+ ms min=([0-9.]+)",
    "release -> frame": r"release -> committed visible frame: p50=([0-9.]+) ms p95=[0-9.]+ ms min=([0-9.]+)",
    "variation strip, first tile": r"variation open -> first visible tile \(n=5\): p50=([0-9.]+) ms p95=[0-9.]+ ms min=([0-9.]+)",
    "variation strip, all five": r"variation open -> all five visible tiles \(n=5\): p50=([0-9.]+) ms p95=[0-9.]+ ms min=([0-9.]+)",
    "compare characters, first": r"compare open -> first tile \(n=5\): p50=([0-9.]+) ms p95=[0-9.]+ ms min=([0-9.]+)",
    "compare characters, all four": r"compare open -> all four tiles \(n=5\): p50=([0-9.]+) ms p95=[0-9.]+ ms min=([0-9.]+)",
    "colour touch, one step": r"colour-touch drag input -> shown frame \(.*?\): p50=([0-9.]+) ms p95=[0-9.]+ ms min=([0-9.]+)",
}


def read_text(p):
    raw = p.read_bytes()
    return raw.decode("utf-16") if raw[:2] in (b"\xff\xfe", b"\xfe\xff") else raw.decode("utf-8", "replace")


def main():
    per = {}  # (swaps, metric) -> list of (p50, min)
    for p in sorted(LOGS.glob("lx-bench-bench-*.log")):
        if not re.search(r"-\d+\.log$", p.name):
            continue
        tag = re.sub(r"^lx-bench-bench-(\w+)-\d+\.log$", r"\1", p.name)
        text = read_text(p)
        for metric, rx in METRICS.items():
            m = re.search(rx, text)
            if m:
                per.setdefault((tag, metric), []).append((float(m.group(1)), float(m.group(2))))
    print("| swaps | metric | runs | p50 of run p50s | worst run p50 | best run min |")
    print("|---|---|---:|---:|---:|---:|")
    for tag in ("all", "off"):
        for metric in METRICS:
            vals = per.get((tag, metric))
            if not vals:
                continue
            p50s = [v[0] for v in vals]
            mins = [v[1] for v in vals]
            print(f"| {tag} | {metric} | {len(vals)} | {statistics.median(p50s):.1f} | {max(p50s):.1f} | {min(mins):.1f} |")


if __name__ == "__main__":
    main()
