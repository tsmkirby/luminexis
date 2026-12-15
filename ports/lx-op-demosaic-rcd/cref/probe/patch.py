"""Patch a copy of darktable's `rcd.c` to the lowering the shipped DLL emits.

The two `V/(V+H)` and `P/(P+Q)` divisions are the only `a / b` in `rcd.c` that gcc
vectorises, and the shipped object lowers both to `rcpps` plus one Newton-Raphson step
(libdemosaic.dll, `rcd_demosaic._omp_fn.0` text 0x1e20d94a4 and 0x1e20da182):

    rcpps  xmm2,xmm0        s   = rcpss(d)
    mulps  xmm0,xmm2        ds  = d * s
    movaps xmm3,xmm2
    addps  xmm3,xmm2        2s  = s + s
    mulps  xmm0,xmm2        dss = ds * s
    movaps xmm2,xmm3
    subps  xmm2,xmm0        r   = 2s - dss
    mulps  xmm1,xmm2        v * r

    python cref/probe/patch.py <in.c> <out.c> [both|vh|pq|scalar]
"""

import sys

HELPER = '''
#include <xmmintrin.h>
// --- shipped-build lowering (cref/probe/patch.py) -------------------------------------------
// `libdemosaic.dll` `rcd_demosaic._omp_fn.0` lowers `V_Stat / (V_Stat + H_Stat)`
// (0x1e20d94a4) and `P_Stat / (P_Stat + Q_Stat)` (0x1e20da182) to a packed reciprocal
// approximation plus one Newton-Raphson refinement:
//
//   rcpps  xmm2,xmm0 ; s = rcpss(d)
//   mulps  xmm0,xmm2 ; ds = d * s
//   addps  xmm3,xmm2 ; 2s = s + s
//   mulps  xmm0,xmm2 ; dss = ds * s
//   subps  xmm2,xmm0 ; r = 2s - dss
//   mulps  xmm1,xmm2 ; v * r
static inline float rcd_dll_div(const float v, const float d)
{
  const float s = _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(d)));
  const float ds = d * s;
  const float twice_s = s + s;
  const float dss = ds * s;
  return v * (twice_s - dss);
}
// --- end shipped-build lowering -------------------------------------------------------------

'''


def main():
    src, dst = sys.argv[1], sys.argv[2]
    what = sys.argv[3] if len(sys.argv) > 3 else 'both'
    text = open(src, 'rb').read().decode('utf-8')
    crlf = '\r\n' in text
    text = text.replace('\r\n', '\n')

    anchor = 'static inline float _safe_in(float a, float scale)\n{\n  return fmaxf(0.0f, a) * scale;\n}\n'
    assert anchor in text, 'anchor not found'
    text = text.replace(anchor, anchor + HELPER, 1)
    text = text.replace('#include <malloc.h>', '#include <malloc.h>\n#include <xmmintrin.h>', 1)

    if what in ('both', 'vh'):
        old = 'VH_Dir[indx] = V_Stat / ( V_Stat + H_Stat );'
        assert old in text
        text = text.replace(old, 'VH_Dir[indx] = rcd_dll_div(V_Stat, V_Stat + H_Stat);', 1)
    if what in ('both', 'pq'):
        old = 'PQ_Dir[indx2] = P_Stat / (P_Stat + Q_Stat);'
        assert old in text
        text = text.replace(old, 'PQ_Dir[indx2] = rcd_dll_div(P_Stat, P_Stat + Q_Stat);', 1)

    if crlf:
        text = text.replace('\n', '\r\n')
    open(dst, 'wb').write(text.encode('utf-8'))
    print('wrote', dst, what)


main()
