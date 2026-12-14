"""P4-01: the final figures for docs/bench/BASELINE.md.

Combines every source in bench/work/logs: darktable sweeps, the bridge bench,
the port kernels, and the lx-app runs. Prints one block per table.
"""
import collections, json, pathlib, re, statistics, sys

LOGS = pathlib.Path(__file__).resolve().parent / "work" / "logs"


def read_text(p):
    raw = pathlib.Path(p).read_bytes()
    return raw.decode("utf-16") if raw[:2] in (b"\xff\xfe", b"\xfe\xff") else raw.decode("utf-8", "replace")


def p50_min(v):
    s = sorted(v)
    return s[len(s) // 2], s[0]


def dt():
    return [json.loads(l) for l in (LOGS / "dt-samples.jsonl").read_text().splitlines() if l.strip()]


def by_tag(recs, prefix, field="modules"):
    agg = collections.defaultdict(lambda: collections.defaultdict(list))
    for r in recs:
        if not r["tag"].startswith(prefix):
            continue
        for mod, vals in r[field].items():
            agg[r["tag"]][mod].extend(v * 1e3 for v in vals)
    return agg


def whole(recs):
    agg = collections.defaultdict(lambda: collections.defaultdict(list))
    for r in recs:
        if not r["tag"].startswith("whole-"):
            continue
        for f in ("wall_s", "pipeline_s", "load_s", "exported_at_s", "pipeline_cpu_s"):
            if r.get(f) is not None:
                agg[r["tag"]][f].append(r[f] * 1e3)
    return agg


def bridge():
    out = collections.defaultdict(list)
    for p in sorted(LOGS.glob("bridge-render-*.txt")) + sorted(LOGS.glob("bridge-preview-*.txt")):
        for m in re.finditer(r"^(\w+) (\w+) (\S+): (?:first \d+ ms, )?p50 ([0-9.]+) ms min ([0-9.]+) ms",
                             read_text(p), re.M):
            pass
    for p in sorted(LOGS.glob("bridge-render-*.txt")):
        raw = p.stem.split("-")[-1]
        if raw == "run2":
            continue
        for m in re.finditer(r"render (full|fit1600) \d+x\d+: p50 ([0-9.]+) ms min ([0-9.]+) ms", read_text(p)):
            out[(raw, m.group(1))].append((float(m.group(2)), float(m.group(3))))
    for p in sorted(LOGS.glob("bridge-preview-*.txt")):
        raw = p.stem.split("-")[-1]
        if raw == "run2":
            continue
        for m in re.finditer(r"preview_render \d+x\d+ after an exposure change: first \d+ ms, "
                             r"p50 ([0-9.]+) ms min ([0-9.]+) ms", read_text(p)):
            out[(raw, "preview")].append((float(m.group(1)), float(m.group(2))))
    for p in sorted(LOGS.glob("bridge-render-run2.txt")):
        for m in re.finditer(r"(\w+) render (full|fit1600) \S+: p50 ([0-9.]+) ms min ([0-9.]+) ms", read_text(p)):
            out[(m.group(1), m.group(2))].append((float(m.group(3)), float(m.group(4))))
    for p in sorted(LOGS.glob("bridge-preview-run2.txt")):
        for m in re.finditer(r"(\w+) preview_render \S+ after an exposure change: first \d+ ms, "
                             r"p50 ([0-9.]+) ms min ([0-9.]+) ms", read_text(p)):
            out[(m.group(1), "preview")].append((float(m.group(2)), float(m.group(3))))
    return {k: (round(statistics.median([v[0] for v in vs]), 1), round(min(v[1] for v in vs), 1))
            for k, vs in out.items()}


def kernel():
    out = {}
    for p in sorted(LOGS.glob("rust-*.txt")):
        text = read_text(p)
        m = re.search(r"p50 ([0-9.]+) ms min ([0-9.]+) ms", text)
        if not m:
            continue
        out[p.stem.replace("rust-", "")] = (float(m.group(1)), float(m.group(2)))
    return out


def main():
    recs = dt()
    w = whole(recs)
    b = bridge()
    k = kernel()
    print("== whole pipe (ms, pipeline time only; OCL columns from -d perf) ==")
    for raw in ("d750", "z62", "leica", "canon"):
        for edge, suffix in (("full", "full"), ("1600", "1600"), ("1600", "1600early")):
            for ocl in ("ocl", "cpu"):
                tag = f"whole-{suffix}-{ocl}-{raw}"
                if tag not in w:
                    continue
                d = w[tag]
                pp, pm = p50_min(d["pipeline_s"])
                wp, wm = p50_min(d["wall_s"])
                cp, _ = p50_min(d["pipeline_cpu_s"])
                print(f"{raw:6s} {edge:5s} {suffix:10s} {ocl:4s} n={len(d['pipeline_s']):2d} "
                      f"pipe {pp:6.0f}/{pm:6.0f}  wall {wp:6.0f}/{wm:6.0f}  cpu {cp/1e3:6.2f}s")
            br = b.get((raw, "full" if edge == "full" else "fit1600"))
            if br:
                print(f"{raw:6s} {edge:5s} bridge     ---- n=? pipe {br[0]:6.1f}/{br[1]:6.1f}")
    print("\n== bridge (merged two passes, ms) ==")
    for key in sorted(b):
        print(f"{key[0]:6s} {key[1]:8s} p50 {b[key][0]:7.1f} min {b[key][1]:7.1f}")
    print("\n== kernels (single-threaded, ms) ==")
    for key in sorted(k):
        print(f"{key:28s} p50 {k[key][0]:8.2f} min {k[key][1]:8.2f}")
    print("\n== per module, full res (ms) ==")
    agg = by_tag(recs, "mod-")
    cpu = by_tag(recs, "mod-", "mod_cpu")
    for mod in ("exposure", "sharpen", "colorequal", "colorbalancergb", "sigmoid", "colorin",
                "demosaic", "highlights", "channelmixerrgb"):
        for mode in ("ocl", "cpu"):
            for tag in agg:
                if tag.startswith(f"mod-{mod}-{mode}") or (mod in agg[tag] and tag.endswith(mode)):
                    if mod in agg[tag]:
                        wv = p50_min(agg[tag][mod])
                        cv = p50_min(cpu[tag].get(mod, [0]))
                        print(f"{mod:16s} {mode:4s} {tag:24s} wall {wv[0]:7.1f}/{wv[1]:7.1f} "
                              f"cpu {cv[0]/1e3:6.2f}s  par {cv[0]/max(wv[0],0.001):5.1f}x")
                        break
    print("\n== per module, 1600 early (ms) ==")
    agg = by_tag(recs, "mod1600e-")
    for tag in sorted(agg):
        for mod in ("exposure", "sharpen", "colorequal", "colorbalancergb", "sigmoid", "colorin",
                    "demosaic", "highlights", "channelmixerrgb"):
            if mod in agg[tag]:
                v = p50_min(agg[tag][mod])
                print(f"{tag:32s} {mod:16s} {v[0]:7.1f}/{v[1]:7.1f}")


if __name__ == "__main__":
    main()
