"""P4-65: darktable 5.6.2 filmicrgb per-module timing, full resolution.

Reuses bench/dt_bench.py (run_once / sweep) and bench/make_xmp.py (make_xmp).
Writes two XMPs into bench/work/xmp: reconstruction off and on (byte 112 = 1).
"""
import struct, sys

sys.path.insert(0, "C:/Dev/LUMINEXIS/bench")
import dt_bench  # noqa: E402
from make_xmp import make_xmp  # noqa: E402

# dt_iop_filmicrgb_params_t, 29 x 4 bytes = 116 bytes (docs/ports/filmicrgb.md table;
# ports/lx-op-filmicrgb/cref/trace_filmicrgb.c:167-198). Defaults from the same struct
# ($DEFAULT tags) and ports/lx-op-filmicrgb/src/lib.rs Params::default().
FIELDS = [
    ("grey_point_source", "f", 18.45),              # 0
    ("black_point_source", "f", -8.0),              # 4
    ("white_point_source", "f", 4.0),               # 8
    ("reconstruct_threshold", "f", 0.0),            # 12
    ("reconstruct_feather", "f", 3.0),              # 16
    ("reconstruct_bloom_vs_details", "f", 100.0),   # 20
    ("reconstruct_grey_vs_color", "f", 100.0),      # 24
    ("reconstruct_structure_vs_texture", "f", 0.0), # 28
    ("security_factor", "f", 0.0),                  # 32
    ("grey_point_target", "f", 18.45),              # 36
    ("black_point_target", "f", 0.01517634),        # 40
    ("white_point_target", "f", 100.0),             # 44
    ("output_power", "f", 4.0),                     # 48
    ("latitude", "f", 0.01),                        # 52
    ("contrast", "f", 1.0),                         # 56
    ("saturation", "f", 0.0),                       # 60
    ("balance", "f", 0.0),                          # 64
    ("noise_level", "f", 0.2),                      # 68
    ("preserve_color", "i", 3),                     # 72  POWER_NORM
    ("version", "i", 4),                            # 76  COLORSCIENCE_V5 (v7 2023)
    ("auto_hardness", "i", 1),                      # 80
    ("custom_grey", "i", 0),                        # 84
    ("high_quality_reconstruction", "i", 1),        # 88
    ("noise_distribution", "i", 1),                 # 92  GAUSSIAN
    ("shadows", "i", 0),                            # 96  POLY_4
    ("highlights", "i", 0),                         # 100 POLY_4
    ("compensate_icc_black", "i", 0),               # 104
    ("spline_version", "i", 2),                     # 108 V3
    ("enable_highlight_reconstruction", "i", 0),    # 112
]


def blob(recon):
    vals = dict((n, v) for n, _, v in FIELDS)
    vals["enable_highlight_reconstruction"] = recon
    out = b""
    for name, kind, _ in FIELDS:
        out += struct.pack("<" + ("f" if kind == "f" else "i"), vals[name])
    assert len(out) == 116, len(out)
    assert struct.unpack("<i", out[112:116])[0] == recon
    return out.hex()


OFF = "p465_filmic_recon_off.xmp"
ON = "p465_filmic_recon_on.xmp"
make_xmp(dt_bench.XMP / OFF, [("filmicrgb", 6, blob(0))])
make_xmp(dt_bench.XMP / ON, [("filmicrgb", 6, blob(1))])

configs = []
for xmp in (OFF, ON):
    for ocl in (True, False):
        configs.append(("leica", xmp, None, ocl))


def tag_of(raw, xmp, edge, ocl):
    rec = "recon-on" if xmp == ON else "recon-off"
    return f"p465-{rec}-{'ocl' if ocl else 'cpu'}"


if __name__ == "__main__":
    dt_bench.sweep(tag_of, configs, reps=5, warmups=1, hq=True)
    print("done", flush=True)
