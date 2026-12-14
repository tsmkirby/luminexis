"""P4-01: interference report from the load sampler.

Prints total-CPU percentiles over the measurement window, the samples that saw
a foreign build tool (cargo/rustc/link/ninja/gcc/cc1), and the CPU-seconds each
foreign process accumulated between its first and last sighting.
"""
import collections, json, pathlib, statistics, sys, time

LOGS = pathlib.Path(__file__).resolve().parent / "work" / "logs"
FOREIGN = ("cargo", "rustc", "link", "ninja", "cmake", "gcc", "cc1")


def main():
    recs = [json.loads(l) for l in (LOGS / "load-all.jsonl").read_text().splitlines() if l.strip()]
    pcts = [r["cpu_pct"] for r in recs if r["cpu_pct"] is not None]
    print(f"samples {len(recs)}  window {time.strftime('%H:%M:%S', time.localtime(recs[0]['t']))}"
          f"-{time.strftime('%H:%M:%S', time.localtime(recs[-1]['t']))}")
    pcts.sort()
    print(f"total CPU %: min {pcts[0]} p50 {pcts[len(pcts)//2]} p90 {pcts[int(0.9*(len(pcts)-1))]} max {pcts[-1]}")

    seen = collections.defaultdict(list)
    flagged = []
    tok_re = __import__("re").compile(r"([\w .\-]+?):(\d+):([\d.]+)")
    for r in recs:
        hit = False
        for name, pid, cpu in tok_re.findall(r["procs"]):
            if name.strip().lower() in FOREIGN:
                seen[(name.strip(), pid)].append((r["t"], float(cpu)))
                hit = True
        if hit:
            flagged.append(time.strftime("%H:%M:%S", time.localtime(r["t"])))
    print("foreign build processes:",
          "; ".join(f"{k[0]}#{k[1]} seen {len(v)}x, CPU {v[0][1]:.1f}->{v[-1][1]:.1f}s" for k, v in seen.items())
          or "none")
    if flagged:
        print("samples with a foreign build:", ", ".join(flagged))
    busy = [r for r in recs if (r["cpu_pct"] or 0) >= 35]
    print("samples at >=35% total CPU:",
          ", ".join(f"{time.strftime('%H:%M:%S', time.localtime(r['t']))}={r['cpu_pct']}%" for r in busy))


if __name__ == "__main__":
    main()
