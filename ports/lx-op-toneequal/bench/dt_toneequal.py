"""Time darktable's own `toneequal` on the P4-01 harness, so the port has an oracle to measure.

`docs/bench/BASELINE.md` has no toneequal row: the P4-01 module sweep predates the module being
in scope. This script adds one, reusing `bench/dt_bench.py` unchanged (same machine, same
`darktable-cli`, same corpus, same isolation flags), so the figures sit directly beside the
existing per-module table.

  python ports/lx-op-toneequal/bench/dt_toneequal.py           # full + 1600, three thread modes
  python ports/lx-op-toneequal/bench/dt_toneequal.py 1600      # one edge length

Three modes per size:

  cpu-all   darktable's CPU pipe with the whole machine (OpenMP default team)
  cpu-1     `OMP_NUM_THREADS=1`, which is the like-for-like comparison with a single Rust thread
  ocl       OpenCL on, i.e. darktable at its best on this machine

The per-module figure is darktable's own `-d perf` line ("took N secs ... processed `toneequal'"),
not the export's wall time.

Nothing here writes outside `bench/work/`, which the P4-01 harness already owns, and no original
raw is touched: `run_once` copies the corpus file first and the sidecar setting is `never`.
"""
import json
import os
import pathlib
import struct
import sys

REPO = pathlib.Path(__file__).resolve().parents[3]
sys.path.insert(0, str(REPO / "bench"))
import dt_bench as d  # noqa: E402  (path set above)

XMP = d.XMP
BLEND = "gz11eJxjYGBgkGAAgRNODESDBnsIHll8ALZBGQQ="


def toneequal_params(
    noise=0.0,
    ultra_deep_blacks=0.0,
    deep_blacks=0.0,
    blacks=0.4,
    shadows=0.3,
    midtones=0.8,
    highlights=-0.5,
    whites=0.0,
    speculars=0.0,
    blending=5.0,
    smoothing=1.4142135623730950488,
    feathering=1.0,
    quantization=0.0,
    contrast_boost=0.0,
    exposure_boost=0.0,
    details=4,
    method=4,
    iterations=1,
):
    """The v2 parameter block, 72 bytes, in C declaration order.

    Order is `iop/toneequal.c`:169-189, which is not the slider order the GUI shows: the struct
    member names are authoritative and the descriptions are attached one band lower.
    """
    body = struct.pack(
        "<9f",
        noise,
        ultra_deep_blacks,
        deep_blacks,
        blacks,
        shadows,
        midtones,
        highlights,
        whites,
        speculars,
    )
    body += struct.pack(
        "<6f", blending, smoothing, feathering, quantization, contrast_boost, exposure_boost
    )
    body += struct.pack("<3i", details, method, iterations)
    assert len(body) == 72, len(body)
    return body.hex()


def make_xmp(path, ops):
    items = "".join(
        f'<rdf:li darktable:num="{i}" darktable:operation="{op}" darktable:enabled="1" '
        f'darktable:modversion="{ver}" darktable:params="{p}" darktable:multi_name="" '
        f'darktable:multi_name_hand_edited="0" darktable:multi_priority="0" '
        f'darktable:blendop_version="14" darktable:blendop_params="{BLEND}"/>'
        for i, (op, ver, p) in enumerate(ops)
    )
    txt = f"""<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="XMP Core 4.4.0-Exiv2">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:darktable="http://darktable.sf.net/"
   darktable:xmp_version="5" darktable:raw_params="0" darktable:auto_presets_applied="0" darktable:history_end="{len(ops)}">
   <darktable:history><rdf:Seq>{items}</rdf:Seq></darktable:history>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
"""
    pathlib.Path(path).write_text(txt, encoding="utf-8")


MODES = (
    (False, None, "cpu-all"),
    (False, "single", "cpu-1"),
    (True, None, "ocl"),
)


def main():
    if not d.DT.exists():
        print(f"darktable-cli not found at {d.DT}")
        return 1
    XMP.mkdir(parents=True, exist_ok=True)
    name = "toneequal.xmp"
    make_xmp(XMP / name, [("toneequal", 2, toneequal_params())])

    if len(sys.argv) < 2:
        edges = [None, 1600]
    elif sys.argv[1] == "full":
        edges = [None]
    else:
        edges = [int(sys.argv[1])]

    single = {
        **os.environ,
        "OMP_NUM_THREADS": "1",
        "OMP_DYNAMIC": "FALSE",
        "OMP_PROC_BIND": "false",
    }
    envs = {"cpu-all": None, "cpu-1": single, "ocl": None}

    samples = {}
    for edge in edges:
        hq = edge is None
        label = "full" if edge is None else str(edge)
        for opencl, _ignored, mode in MODES:
            tag = f"te-{label}-{mode}"
            d.run_once("leica", tag, name, edge, opencl, "warm", hq, envs[mode])
            for rep in range(5):
                rec = d.run_once("leica", tag, name, edge, opencl, rep, hq, envs[mode])
                per_mod = rec["modules"].get("toneequal") or []
                samples.setdefault(tag, []).extend(per_mod)
                print(
                    f"  {tag} rep{rep} rc={rec['rc']} dims={rec['dims']} "
                    f"toneequal={per_mod} pipe={rec['pipeline_s']} wall={rec['wall_s']:.2f}s",
                    flush=True,
                )
                with open(d.LOGS / "dt-toneequal.jsonl", "a", encoding="utf-8") as fh:
                    fh.write(json.dumps(rec) + "\n")

    print()
    print("toneequal module time, darktable's own -d perf line; 1 warmup + 5 timed runs")
    for edge in edges:
        label = "full" if edge is None else str(edge)
        for _opencl, _ignored, mode in MODES:
            tag = f"te-{label}-{mode}"
            vals = sorted(samples.get(tag, []))
            if not vals:
                print(f"  {tag:22s} n/m")
                continue
            p50 = vals[len(vals) // 2]
            print(f"  {tag:22s} p50 {p50 * 1e3:8.2f} ms  min {vals[0] * 1e3:8.2f} ms  n={len(vals)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
