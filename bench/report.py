"""P4-01: turn the raw logs into the markdown rows of docs/bench/BASELINE.md.

  python bench/report.py            # tables A, B, C as markdown
  python bench/report.py a|b|c|mem  # one table

Sources (all under bench/work/logs/, git-ignored):
  dt-samples.jsonl   one JSON record per darktable-cli timed run
  bridge-*.txt       bridge-bench stdout
  lx-bench-*.log*    lx-app --bench-latency / --screenshot stdout+stderr
  rust-*.txt         the port crates' examples/bench.rs
  load-all.jsonl     the load sampler
"""
import collections, json, pathlib, re, sys

HERE = pathlib.Path(__file__).resolve().parent
LOGS = HERE / "work" / "logs"


def read_text(path):
    """Tee-Object writes UTF-16LE on this PowerShell; the Python logs are UTF-8."""
    raw = pathlib.Path(path).read_bytes()
    if raw[:2] in (b"\xff\xfe", b"\xfe\xff"):
        return raw.decode("utf-16")
    return raw.decode("utf-8", errors="replace")


def p50_min(v):
    s = sorted(v)
    return s[len(s) // 2], s[0]


def dt_records():
    path = LOGS / "dt-samples.jsonl"
    if not path.exists():
        return []
    return [json.loads(l) for l in path.read_text(encoding="utf-8").splitlines() if l.strip()]


def table_a():
    recs = [r for r in dt_records() if r["tag"].startswith("whole-")]
    whole = collections.defaultdict(lambda: collections.defaultdict(list))
    for r in recs:
        # Older records predate the `hq` field; the tag names the mode.
        hq = "early" not in r["tag"]
        for f in ("wall_s", "pipeline_s", "exported_at_s", "load_s"):
            if r.get(f) is not None:
                whole[(r["raw"], r["long_edge"], r["opencl"], hq)][f].append(r[f] * 1e3)
    rows = []
    for raw in ("d750", "z62", "leica", "canon"):
        for edge in (None, 1600):
            for ocl in (True, False):
                for hq in ((True, False) if edge else (True,)):
                    k = (raw, edge, ocl, hq)
                    if k not in whole:
                        continue
                    w = whole[k]
                    wp, wm = p50_min(w["wall_s"])
                    pp, pm = p50_min(w["pipeline_s"])
                    rows.append((raw, "full" if edge is None else str(edge), ocl, hq,
                                 len(w["wall_s"]), wp, wm, pp, pm))
    print("| raw | size | downscale | darktable | wall p50 | wall min | pipe p50 | pipe min |")
    print("|---|---|---|---|---:|---:|---:|---:|")
    for raw, size, ocl, hq, n, wp, wm, pp, pm in rows:
        print(f"| {raw} | {size} | {'finalscale (--hq true)' if hq else 'early (--hq false)'} "
              f"| OpenCL {'on' if ocl else 'off'} | {wp:.0f} | {wm:.0f} | {pp:.0f} | {pm:.0f} |")


BRIDGE_RE = re.compile(r"render (\w+) (\d+)x(\d+): p50 ([0-9.]+) ms min ([0-9.]+) ms")
PREVIEW_RE = re.compile(r"preview_render (\d+)x(\d+) after an exposure change: first (\d+) ms, p50 ([0-9.]+) ms min ([0-9.]+) ms")


def table_a_bridge():
    print("| raw | size | LUMINEXIS bridge | p50 | min |")
    print("|---|---|---|---:|---:|")
    for raw in ("d750", "z62", "leica", "canon"):
        p = LOGS / f"bridge-render-{raw}.txt"
        if not p.exists():
            continue
        for m in BRIDGE_RE.finditer(read_text(p)):
            label = {"full": "full", "fit1600": "1600"}[m.group(1)]
            print(f"| {raw} | {label} | Engine::render | {float(m.group(4)):.0f} | {float(m.group(5)):.0f} |")
        q = LOGS / f"bridge-preview-{raw}.txt"
        if q.exists():
            text = read_text(q)
            m = PREVIEW_RE.search(text)
            if m:
                print(f"| {raw} | {m.group(1)} | preview_render, cached, exposure change | "
                      f"{float(m.group(4)):.0f} | {float(m.group(5)):.0f} |")


def module_rows():
    """Per-module p50/min for every darktable config, plus our kernel figures."""
    recs = dt_records()
    agg = collections.defaultdict(lambda: collections.defaultdict(list))
    for r in recs:
        for mod, vals in r["modules"].items():
            agg[(r["xmp"], r["opencl"])][mod].extend(v * 1e3 for v in vals)
    return agg


def table_b():
    agg = module_rows()
    kernels = {}
    for name in ("exposure", "sharpen", "colorbalancergb"):
        p = LOGS / f"rust-{name}.txt"
        if p.exists():
            m = re.search(r"p50 ([0-9.]+) ms min ([0-9.]+) ms", read_text(p))
            if m:
                kernels[name] = (float(m.group(1)), float(m.group(2)))
    print("| module | darktable OpenCL on p50 / min | darktable CPU p50 / min | our Rust kernel p50 / min |")
    print("|---|---:|---:|---:|")
    for mod in ("exposure", "sharpen", "colorequal", "colorbalancergb", "sigmoid", "colorin",
                "demosaic", "highlights", "channelmixerrgb"):
        cells = []
        for ocl in (True, False):
            vals = agg[(None, ocl)].get(mod) or []
            if not vals:
                for xmp in ("sharpen.xmp", "colorequal.xmp", "colorbalancergb.xmp"):
                    vals = agg[(xmp, ocl)].get(mod) or []
                    if vals:
                        break
            cells.append(f"{p50_min(vals)[0]:.0f} / {p50_min(vals)[1]:.0f}" if vals else "-")
        k = kernels.get(mod)
        print(f"| {mod} | {cells[0]} | {cells[1]} | {f'{k[0]:.1f} / {k[1]:.1f}' if k else 'no port'} |")


def table_c():
    rows = []
    for p in sorted(LOGS.glob("lx-bench-bench-*.log")):
        tag = p.stem.replace("lx-bench-", "")
        text = read_text(p)
        err = pathlib.Path(str(p) + ".err")
        swapped = "-"
        if err.exists():
            m = re.search(r"swaps=(\S+)", read_text(err))
            if m:
                swapped = m.group(1)
        for label, rx in (
            ("slider live", r"live drag frame (\d+x\d+).*?: (p50=[0-9.]+ ms p95=[0-9.]+ ms min=[0-9.]+)"),
            ("variation first", r"variation open -> first visible tile \(n=5\): (p50=[0-9.]+ ms p95=[0-9.]+ ms min=[0-9.]+)"),
            ("variation all", r"variation open -> all five visible tiles \(n=5\): (p50=[0-9.]+ ms p95=[0-9.]+ ms min=[0-9.]+)"),
            ("compare first", r"compare open -> first tile \(n=5\): (p50=[0-9.]+ ms p95=[0-9.]+ ms min=[0-9.]+)"),
            ("compare all", r"compare open -> all four tiles \(n=5\): (p50=[0-9.]+ ms p95=[0-9.]+ ms min=[0-9.]+)"),
            ("colour touch", r"colour-touch drag input -> shown frame \((\d+x\d+), n=\d+, \w+, swaps=[^)]*\): (p50=[0-9.]+ ms p95=[0-9.]+ ms min=[0-9.]+)"),
        ):
            m = re.search(rx, text)
            if m:
                rows.append((tag, swapped, label, m.groups()[-1]))
    print("| run | swaps | metric | samples |")
    print("|---|---|---|---|")
    for tag, swapped, label, stats in rows:
        print(f"| {tag} | {swapped} | {label} | {stats} |")


def mem_rows():
    print("### peak working set (sampled, MB)")
    for p in sorted(LOGS.glob("dt-mem-*.json")):
        print(read_text(p))


def main():
    what = sys.argv[1] if len(sys.argv) > 1 else "all"
    if what in ("all", "a"):
        print("## A1 darktable\n")
        table_a()
        print("\n## A2 bridge\n")
        table_a_bridge()
    if what in ("all", "b"):
        print("## B\n")
        table_b()
    if what in ("all", "c"):
        print("## C\n")
        table_c()
    if what in ("all", "mem"):
        mem_rows()


if __name__ == "__main__":
    main()

