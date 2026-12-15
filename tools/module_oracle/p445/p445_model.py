"""P4-45: is the PQ/HLG residual the darktable grid or the lcms evaluation?

Reads the two builds' dumps from p445_pq.sh (each block is the 4096-entry f32
table darktable hands lcms, then the 4096-entry 16-bit table lcms itself built
from it), and re-runs the port's own lcms model over each dt table. If the model
reproduces lcms' own table for both grids, then the whole residual is the grid,
i.e. darktable's `-ffast-math` lowering of `_PQ_fct`/`_HLG_fct`, and the lcms
evaluation the port already models is correct.

No numpy: the tables are small and this has to run in the shipped Python.
"""
import math
import struct
import sys

WORK = r"C:\Dev\LUMINEXIS\tools\module_oracle\work"
CAP = r"C:\Dev\LUMINEXIS\ports\fixtures\colorout\builtins-t{}i0.profile.icc"
NAMES = [("22", "PQ"), ("23", "HLG")]


def f32(x):
    return struct.unpack("<f", struct.pack("<f", x))[0]


def read_dump(path):
    b = open(path, "rb").read()
    nf, nu = 4096 * 4, 4096 * 2
    out, off = [], 0
    for _ in range(2):
        vals = list(struct.unpack("<4096f", b[off : off + nf]))
        off += nf
        t16 = list(struct.unpack("<4096H", b[off : off + nu]))
        off += nu
        out.append((vals, t16))
    assert off == len(b), (off, len(b))
    return out


def read_trc16(path):
    b = open(path, "rb").read()
    count = struct.unpack(">I", b[128:132])[0]
    for k in range(count):
        e = b[132 + 12 * k : 144 + 12 * k]
        if e[:4] == b"rTRC":
            off = struct.unpack(">I", e[4:8])[0]
            cnt = struct.unpack(">I", b[off + 8 : off + 12])[0]
            return list(struct.unpack(">%dH" % cnt, b[off + 12 : off + 12 + 2 * cnt]))
    return []


def quick_saturate_word(d):
    # cmsQuickSaturateWord: two guards, then floor(d + 0.5) as an integer cast.
    if d <= -1.0:
        return 0
    if d >= 65535.0:
        return 0xFFFF
    d = math.floor(d + 0.5)
    if d < 0.0:
        return 0
    if d >= 65535.0:
        return 0xFFFF
    return int(d)


def lin_lerp1d_float(values, v):
    """LinLerp1Dfloat in the f32 it is written in (cmsintrp.c:231-261)."""
    dom = f32(len(values) - 1)
    if v < 1.0e-9 or math.isnan(v):
        clamped = 0.0
    elif v > 1.0:
        clamped = 1.0
    else:
        clamped = v
    if clamped == 1.0 or dom == 0.0:
        return values[-1]
    val2 = f32(clamped * dom)
    cell0 = int(math.floor(val2))
    cell1 = int(math.ceil(val2))
    rest = f32(val2 - cell0)
    y0, y1 = values[cell0], values[cell1]
    return f32(y0 + f32(y1 - y0) * rest)


def tabulated_table16(values):
    """The port's model of cmsBuildTabulatedToneCurveFloat + cmsBuildSegmentedToneCurve."""
    n = len(values)
    out = []
    for i in range(4096):
        r = i / 4095.0
        if r > 1.0:
            v = values[n - 1]
        elif r > 0.0:
            v = lin_lerp1d_float(values, f32(r))
        else:
            v = values[0]
        out.append(quick_saturate_word(v * 65535.0))
    return out


def main():
    fast = read_dump(WORK + r"\p445_pq_fast.bin")
    slow = read_dump(WORK + r"\p445_pq_slow.bin")
    bad_total = 0
    for k, (t, name) in enumerate(NAMES):
        cap = read_trc16(CAP.format(t))
        print("== %s: captured %d rows" % (name, len(cap)))
        for label, d in (("shipped", fast[k]), ("sourcetext", slow[k])):
            vals, lcms16 = d
            model = tabulated_table16(vals)
            model_bad = sum(1 for a, b in zip(model, lcms16) if a != b)
            cap_bad = [i for i in range(len(model)) if model[i] != cap[i]]
            print(
                "  %-10s dt f32 grid -> model differs from lcms' own u16 on %d rows; "
                "model vs captured differs on %d rows%s"
                % (label, model_bad, len(cap_bad), ("" if not cap_bad else " %s" % cap_bad[:8]))
            )
        dv = [i for i in range(4096) if fast[k][0][i] != slow[k][0][i]]
        print("  the two grids differ on %d of 4096 f32 entries" % len(dv))
        for i in dv[:4]:
            print(
                "    row %d: shipped %r (%08x) vs source text %r (%08x)"
                % (
                    i,
                    fast[k][0][i],
                    struct.unpack("<I", struct.pack("<f", fast[k][0][i]))[0],
                    slow[k][0][i],
                    struct.unpack("<I", struct.pack("<f", slow[k][0][i]))[0],
                )
            )
        bad_total += len([i for i in range(4096) if tabulated_table16(fast[k][0])[i] != cap[i]])
    print("total captured-row residual with the shipped grid: %d" % bad_total)
    return 0


if __name__ == "__main__":
    sys.exit(main())
