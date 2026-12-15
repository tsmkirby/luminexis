"""Emit `src/rcp_table.rs`: the `rcpss` table as mantissas, plus a fast path for the port's domain.

Two things are known from `cref/probe/rcptable.c` (which proved them against the hardware):

1. `rcpss(x) == RCP[mantissa >> 12] * 2^-e` exactly, over every normal input;
2. every `RCP` entry has exponent field 126, i.e. the table's value lies in `[0.5, 1)`.

So `rcpss(x)` for a *positive normal* `x` is `mant_table[mantissa >> 12] | ((253 - exp) << 23)` -
with an underflow check for exponent fields 253 and 254. Both call sites in `rcd.c` that the shipped object
divides with `rcpps` (`V_Stat / (V_Stat + H_Stat)` and `P_Stat / (P_Stat + Q_Stat)`) have a
denominator that is a sum of two `fmaxf(..., epssq)` results, hence a positive normal float, so the
fast path covers every lane those statements visit.

The general function is kept beside it, because it is the one the hardware identity was proved for
and the fast path is derived from it rather than assumed.

    python cref/gen_rcp.py
"""

import re
import struct

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SOURCE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd\cref\probe\rcp_table.rs'
TABLE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd\src\rcp_table.rs'


def read_table():
    text = open(SOURCE, encoding='utf-8').read()
    vals = [int(x, 16) for x in re.findall(r'0x([0-9a-f]{8}),', text)]
    if len(vals) != 2048:
        raise SystemExit('expected 2048 entries, found %d' % len(vals))
    exps = {v >> 23 & 0xff for v in vals}
    if exps != {126}:
        raise SystemExit('table exponents are %s, expected {126}' % sorted(exps))
    return vals


HEAD = '''// `rcpss`'s reciprocal table, extracted from the hardware and proved against it.
//
// `cref/probe/rcptable.c` reads the instruction's table out of the CPU and shows that
// `rcpss(x) == RCP[mantissa(x) >> 12] * 2^-e(x)` holds for *every* normal input: 0 mismatches
// over 1,040,384 cases (all 254 exponents x all 2048 mantissa indices x both signs). Every entry
// below has exponent field 126, so `MANT[i]` is that entry's mantissa and the value is in
// `[0.5, 1)`.
//
// Regenerate with `python cref/gen_rcp.py`; do not hand-edit.

/// `RCP[i] & 0x7f_ffff`: the reciprocal table's mantissa for an input mantissa in
/// `[2048 + i, 2048 + i + 1) / 2048`.
#[rustfmt::skip]
const MANT: [u32; 2048] = [
'''

FAST = '''
/// `rcpss(x)` for a positive normal `x`: including the hardware's flush to zero on underflow.
///
/// Derived from [`rcpss`] rather than assumed: that function returns
/// `RCP[mantissa >> 12] * 2^-e(x)`, and every `RCP` entry has exponent 126, so the result's
/// exponent is `253 - e(x)` and its mantissa is the table's. `x` must be positive and normal,
/// which both call sites in this crate guarantee (see `rcd::div_rcp`).
#[inline]
pub(crate) fn rcpss_pos(x: f32) -> f32 {
    let bits = x.to_bits();
    let exp = bits >> 23; // no sign, so no mask needed
    if exp >= 253 {
        return 0.0;
    }
    let idx = ((bits >> 12) & 0x7ff) as usize;
    f32::from_bits(MANT[idx] | ((253 - exp) << 23))
}

/// One Newton-Raphson refinement of a reciprocal estimate, in the arrangement the object emits.
///
/// The disassembly at `rcd_demosaic._omp_fn.0+0xce4` is
///
/// ```text
/// rcpps xmm2,xmm0     r = rcpss(d)
/// mulps xmm0,xmm2     s = d*r
/// movaps xmm3,xmm2
/// addps xmm3,xmm2     t = r + r          (2r, as its own rounding)
/// mulps xmm0,xmm2     u = s*r
/// subps xmm2,xmm3     v = t - u          (2r - (d*r)*r)
/// mulps xmm1,xmm2     a * v
/// ```
///
/// so it is `2r - (d*r)*r`, **not** the algebraically equal `r*(2 - d*r)`: the two round
/// differently, and with this arrangement and the `rcpss` model above, step 4.1 reproduces the
/// shipped `PQ_Dir` on **0 of 5,408 lanes** (`cref/probe/q41nr.c`), where the other arrangement
/// leaves 828. That is why each operation is a separate `let`.
#[inline]
pub(crate) fn newton(d: f32, r: f32) -> f32 {
    let s = d * r;
    let t = r + r;
    let u = s * r;
    t - u
}
'''

GENERAL = '''
/// `rcpss` (SSE scalar reciprocal estimate) for any input, as a safe function.
///
/// The instruction returns a 12-bit reciprocal estimate that depends only on the operand's sign,
/// exponent and top 11 mantissa bits, which is the table above. `cref/probe/rcptable.c` proves the
/// identity over every normal input and this function reproduces its special cases: `rcpss(0)` is
/// a signed infinity, `rcpss(inf)` a signed zero and `rcpss(nan)` that nan quieted.
///
/// The port needs it because the shipped `rcd_demosaic._omp_fn.0` divides the two ratio statements
/// with it rather than with `divss` (`objdump`: `181a4: rcpps` plus one Newton step), so the
/// shipped lane values carry the estimate's rounding. `docs/tasks/P4-30-result.md` P4-43 §4 has
/// the measurement.
#[allow(dead_code)]
#[inline]
pub(crate) fn rcpss(a: f32) -> f32 {
    let bits = a.to_bits();
    let sign = bits & 0x8000_0000;
    let ax = bits & 0x7fff_ffff;
    let exp = ((ax >> 23) & 0xff) as i32;
    if exp == 0 {
        return f32::from_bits(sign | 0x7f80_0000);
    }
    if exp == 0xff {
        return if ax > 0x7f80_0000 {
            f32::from_bits(ax | 0x0040_0000)
        } else {
            f32::from_bits(sign)
        };
    }
    let idx = ((ax & 0x007f_ffff) >> 12) as usize;
    let ne = 126 - (exp - 127);
    if ne <= 0 {
        f32::from_bits(sign)
    } else if ne >= 255 {
        f32::from_bits(sign | 0x7f80_0000)
    } else {
        f32::from_bits(MANT[idx] | ((ne as u32) << 23) | sign)
    }
}
'''


def main():
    vals = read_table()
    out = [HEAD]
    for i in range(0, 2048, 8):
        row = ' '.join('0x%06x,' % (v & 0x7fffff) for v in vals[i:i + 8])
        out.append('    %s\n' % row)
    out.append('];\n')
    out.append(FAST)
    out.append(GENERAL)
    with open(TABLE, 'w', encoding='utf-8', newline='\n') as f:
        f.write(''.join(out))
    print('wrote %s' % TABLE)


main()
