"""P4-01: gap arithmetic for docs/bench/BASELINE.md (LUMINEXIS / darktable-best)."""
import json, pathlib, re, statistics

LOGS = pathlib.Path(__file__).resolve().parent / "work" / "logs"


def read_text(p):
    raw = pathlib.Path(p).read_bytes()
    return raw.decode("utf-16") if raw[:2] in (b"\xff\xfe", b"\xfe\xff") else raw.decode("utf-8", "replace")


def p50min(v):
    s = sorted(v)
    return s[len(s) // 2], s[0]


def gather(prefix):
    agg = {}
    for line in (LOGS / "dt-samples.jsonl").read_text().splitlines():
        if not line.strip():
            continue
        r = json.loads(line)
        if not r["tag"].startswith(prefix):
            continue
        d = agg.setdefault(r["tag"], {})
        d.setdefault("pipe", []).append(r["pipeline_s"] * 1e3)
        d.setdefault("wall", []).append(r["wall_s"] * 1e3)
        d.setdefault("cpu", []).append((r["pipeline_cpu_s"] or 0) * 1e3)
        for m, vals in r["modules"].items():
            d.setdefault("m:" + m, []).extend(v * 1e3 for v in vals)
    return agg


def bridge():
    out = {}
    for p in sorted(LOGS.glob("bridge-render-*.txt")):
        raw = p.stem.split("-")[-1]
        if raw == "run2":
            for m in re.finditer(r"(\w+) render (full|fit1600) \S+: p50 ([0-9.]+) ms min ([0-9.]+) ms",
                                 read_text(p)):
                out.setdefault((m.group(1), m.group(2)), []).append((float(m.group(3)), float(m.group(4))))
            continue
        for m in re.finditer(r"render (full|fit1600) \d+x\d+: p50 ([0-9.]+) ms min ([0-9.]+) ms",
                             read_text(p)):
            out.setdefault((raw, m.group(1)), []).append((float(m.group(2)), float(m.group(3))))
    for p in sorted(LOGS.glob("bridge-preview-*.txt")):
        raw = p.stem.split("-")[-1]
        if raw == "run2":
            for m in re.finditer(r"(\w+) preview_render \S+ after an exposure change: first \d+ ms, "
                                 r"p50 ([0-9.]+) ms min ([0-9.]+) ms", read_text(p)):
                out.setdefault((m.group(1), "preview"), []).append((float(m.group(2)), float(m.group(3))))
            continue
        for m in re.finditer(r"preview_render \d+x\d+ after an exposure change: first \d+ ms, "
                             r"p50 ([0-9.]+) ms min ([0-9.]+) ms", read_text(p)):
            out.setdefault((raw, "preview"), []).append((float(m.group(1)), float(m.group(2))))
    for pat, kind in ():
        pass
    return {k: (round(statistics.median([a for a, _ in v]), 1), round(min(b for _, b in v), 1))
            for k, v in out.items()}


def main():
    whole = gather("whole-")
    b = bridge()
    print("TABLE A: pipe p50/min, bridge, gap")
    for raw in ("d750", "z62", "leica", "canon"):
        for size, dtq, bq in (("full", ("full",), "full"), ("1600", ("1600", "1600early"), "fit1600")):
            cands = []
            for suffix in dtq:
                for ocl in ("ocl", "cpu"):
                    tag = f"whole-{suffix}-{ocl}-{raw}"
                    if tag in whole:
                        cands.append((tag, *p50min(whole[tag]["pipe"])))
            best = min(cands, key=lambda c: c[1])
            br = b[(raw, bq)]
            print(f"{raw:6s} {size:5s} dtbest {best[1]:6.1f} ({best[0].replace('whole-','')}) "
                  f"bridge {br[0]:6.1f} gap {br[0]/best[1]:.2f} | bridge min {br[1]:6.1f} "
                  f"dt best min {best[2]:6.1f} gap {br[1]/best[2]:.2f}")
    print("\nTABLE B: module wall p50/min per config + gap to dt best")
    mods = set()
    for tag, d in whole.items():
        mods |= {k[2:] for k in d if k.startswith("m:")}
    for mod in sorted(mods):
        rows = {}
        for tag, d in whole.items():
            v = d.get("m:" + mod)
            if v:
                rows[tag.replace("whole-", "")] = p50min(v)
        best = min(rows.items(), key=lambda kv: kv[1][0])
        print(f"{mod:16s} best {best[1][0]:7.1f} ({best[0]})  " +
              " ".join(f"{k}={v[0]:.0f}/{v[1]:.0f}" for k, v in sorted(rows.items())))
    print("\nTABLE B (1600 early and hq) module times")
    for prefix in ("mod1600e-", "mod1600-", "mod-"):
        agg = gather(prefix)
        for tag in sorted(agg):
            d = agg[tag]
            for mod in ("exposure", "sharpen", "colorequal", "colorbalancergb"):
                if "m:" + mod in d:
                    p, m = p50min(d["m:" + mod])
                    print(f"{prefix} {tag:34s} {mod:16s} {p:7.1f}/{m:7.1f}")


if __name__ == "__main__":
    main()
