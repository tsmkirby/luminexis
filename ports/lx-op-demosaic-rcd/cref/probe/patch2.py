"""Patch a copy of darktable's `rcd.c` to a candidate transcription of the shipped lowering.

`libdemosaic.dll`'s `rcd_demosaic._omp_fn.0` does not lower the two directional
discriminators one way. Step 1.2 (`V/(V+H)`, rcd.c:215) and step 4.1 (`P/(P+Q)`,
rcd.c:285) are each compiled as a four-lane packed body followed by a scalar tail:

    1e20d94a1  addps  xmm0,xmm1        ; V + H, four lanes
    1e20d94a4  rcpps  xmm2,xmm0        ; s = rcp(V+H)
    1e20d94a7  mulps  xmm0,xmm2        ; d*s
    1e20d94aa  movaps xmm3,xmm2
    1e20d94ad  addps  xmm3,xmm2        ; 2s
    1e20d94b0  mulps  xmm0,xmm2        ; d*s*s
    1e20d94b3  movaps xmm2,xmm3
    1e20d94b6  subps  xmm2,xmm0        ; 2s - d*s*s
    1e20d94b9  mulps  xmm1,xmm2        ; V * (2s - d*s*s)
    ...
    1e20d95ca  addss  xmm1,xmm0        ; the tail: V + H, one lane
    1e20d95ce  divss  xmm0,xmm1        ; V / (V+H), exactly

so the packed lanes carry one Newton-Raphson refinement of a 12-bit reciprocal and the tail
lanes are correctly rounded. This script writes the two forms into the source with the
split the disassembly's trip counts imply, so the pair can be measured.

    python cref/probe/patch2.py <in.c> <out.c> <vh|pq|both> [tail|all|body]
"""

import sys

HELPER = '''
#include <xmmintrin.h>
// --- candidate transcription (cref/probe/patch2.py) -----------------------------------------
// `libdemosaic.dll` lowers these two divisions as a packed body of `rcpps` plus one
// Newton-Raphson refinement and a scalar `divss` tail. `optimize("no-fast-math")` keeps the
// expression order the disassembly shows; without it gcc would reassociate
// `2s - d*s*s` back into `s*(2 - d*s)` and the rounding would be a different thing again.
__attribute__((optimize("no-fast-math"))) static inline float rcd_packed_div(const float v, const float d)
{
  const float s = _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(d)));
  const float ds = d * s;
  const float twos = s + s;
  const float dss = ds * s;
  return v * (twos - dss);
}
// --- end candidate transcription ------------------------------------------------------------

'''


def patch_vh(text, split):
    old = '''          for(int col = 4, indx = row * DT_RCD_TILESIZE + col; col < tileCols - 4; col++, indx++ )
          {
            const float V_Stat = fmaxf(epssq,      V0[col - 4] +      V1[col - 4] +      V2[col - 4]);
            const float H_Stat = fmaxf(epssq, bufferH[col - 4] + bufferH[col - 3] + bufferH[col - 2]);
            VH_Dir[indx] = V_Stat / ( V_Stat + H_Stat );
          }'''
    if split == 'all':
        body = 'VH_Dir[indx] = rcd_packed_div(V_Stat, V_Stat + H_Stat);'
        new = old.replace('VH_Dir[indx] = V_Stat / ( V_Stat + H_Stat );', body)
        return text.replace(old, new, 1)
    if split == 'tail':
        body = 'VH_Dir[indx] = rcd_packed_div(V_Stat, V_Stat + H_Stat);'
        new = old.replace('VH_Dir[indx] = V_Stat / ( V_Stat + H_Stat );', body)
        return text.replace(old, new, 1)
    # `body`: the four-lane packed prefix only, exact division in the tail.
    assert old in text
    new = '''          const int n_vh = tileCols - 8;
          const int vec_vh = (n_vh / 4) * 4;
          for(int col = 4, indx = row * DT_RCD_TILESIZE + col; col < tileCols - 4; col++, indx++ )
          {
            const float V_Stat = fmaxf(epssq,      V0[col - 4] +      V1[col - 4] +      V2[col - 4]);
            const float H_Stat = fmaxf(epssq, bufferH[col - 4] + bufferH[col - 3] + bufferH[col - 2]);
            VH_Dir[indx] = ((col - 4) < vec_vh) ? rcd_packed_div(V_Stat, V_Stat + H_Stat)
                                                : V_Stat / ( V_Stat + H_Stat );
          }'''
    return text.replace(old, new, 1)


def patch_pq(text, split):
    old = '''          for(int col = 4 + (FC(row, 0, filters) & 1), indx = row * DT_RCD_TILESIZE + col, indx2 = indx / 2, indx3 = (indx - w1 - 1) / 2, indx4 = (indx + w1 - 1) / 2; col < tileCols - 4; col += 2, indx += 2, indx2++, indx3++, indx4++ )
          {
            const float P_Stat = fmaxf(epssq, P_CDiff_Hpf[indx3]     + P_CDiff_Hpf[indx2] + P_CDiff_Hpf[indx4 + 1]);
            const float Q_Stat = fmaxf(epssq, Q_CDiff_Hpf[indx3 + 1] + Q_CDiff_Hpf[indx2] + Q_CDiff_Hpf[indx4]);
            PQ_Dir[indx2] = P_Stat / (P_Stat + Q_Stat);
          }'''
    assert old in text
    if split in ('all', 'tail'):
        new = old.replace('PQ_Dir[indx2] = P_Stat / (P_Stat + Q_Stat);',
                          'PQ_Dir[indx2] = rcd_packed_div(P_Stat, P_Stat + Q_Stat);')
        return text.replace(old, new, 1)
    new = '''          {
            const int n_pq = (tileCols - 4 - (4 + (FC(row, 0, filters) & 1)) + 1) / 2;
            const int vec_pq = (n_pq / 4) * 4;
            int k_pq = 0;
            for(int col = 4 + (FC(row, 0, filters) & 1), indx = row * DT_RCD_TILESIZE + col, indx2 = indx / 2, indx3 = (indx - w1 - 1) / 2, indx4 = (indx + w1 - 1) / 2; col < tileCols - 4; col += 2, indx += 2, indx2++, indx3++, indx4++, k_pq++)
            {
              const float P_Stat = fmaxf(epssq, P_CDiff_Hpf[indx3]     + P_CDiff_Hpf[indx2] + P_CDiff_Hpf[indx4 + 1]);
              const float Q_Stat = fmaxf(epssq, Q_CDiff_Hpf[indx3 + 1] + Q_CDiff_Hpf[indx2] + Q_CDiff_Hpf[indx4]);
              PQ_Dir[indx2] = (k_pq < vec_pq) ? rcd_packed_div(P_Stat, P_Stat + Q_Stat)
                                              : P_Stat / (P_Stat + Q_Stat);
            }
          }'''
    return text.replace(old, new, 1)


def main():
    src, dst, what = sys.argv[1], sys.argv[2], sys.argv[3]
    split = sys.argv[4] if len(sys.argv) > 4 else 'body'
    text = open(src, 'rb').read().decode('utf-8')
    crlf = '\r\n' in text
    text = text.replace('\r\n', '\n')
    anchor = 'static inline float _safe_in(float a, float scale)\n{\n  return fmaxf(0.0f, a) * scale;\n}\n'
    assert anchor in text
    text = text.replace(anchor, anchor + HELPER, 1)
    if what in ('both', 'vh'):
        text = patch_vh(text, split)
    if what in ('both', 'pq'):
        text = patch_pq(text, split)
    if crlf:
        text = text.replace('\n', '\r\n')
    open(dst, 'wb').write(text.encode('utf-8'))
    print('wrote', dst, what, split)


main()
