"""P4-01: darktable's CPU pipe pinned to one thread, to compare like for like
with our single-threaded Rust kernels (darktable's CPU totals include OpenMP
spin, so wall time with the whole machine cannot be divided into a per-core
figure).

  python bench/dt_single_thread.py            # default, sharpen, colorequal, cbrgb pipes
  python bench/dt_single_thread.py 1600       # same at 1600 px with --hq false
"""
import json, os, pathlib, sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import dt_bench as d

XMPS = (None, "sharpen.xmp", "colorequal.xmp", "colorbalancergb.xmp")
ENV = {**os.environ, "OMP_NUM_THREADS": "1", "OMP_DYNAMIC": "FALSE", "OMP_PROC_BIND": "false"}


def main():
    edge = None if len(sys.argv) < 2 else int(sys.argv[1])
    hq = edge is None
    tag_base = "st-" + ("full" if edge is None else f"{edge}")
    for xmp in XMPS:
        name = (xmp or "default").replace(".xmp", "")
        tag = f"{tag_base}-{name}"
        d.run_once("leica", tag, xmp, edge, False, "warm", hq, ENV)
        for rep in range(5):
            rec = d.run_once("leica", tag, xmp, edge, False, rep, hq, ENV)
            print(f"  {tag} rep{rep} pipe {rec['pipeline_s']} dims {rec['dims']}", flush=True)
            with open(d.LOGS / "dt-samples.jsonl", "a", encoding="utf-8") as fh:
                fh.write(json.dumps(rec) + "\n")


if __name__ == "__main__":
    main()
