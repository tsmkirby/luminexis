# P1-10 sharpen: asm-derived operation order (result: 36/36 bit-exact)

DLL: `spikes/s4_dt_build/install/lib/darktable/plugins/libsharpen.dll` (byte-identical to `luminexis/runtime/darktable/lib/darktable/plugins/libsharpen.dll`).
Disassembled with MSYS2 UCRT64 `objdump -d -M intel`. Target is baseline x86-64 SSE2: no FMA anywhere (grep -c vfmadd = 0), which is why the FMA experiments got worse.

## Before / after
- Before: 24/36 bit-exact; 12 cases at 2-6 ulp (max 3e-5..9e-5).
- After: 36/36 bit-exact (max_ulp=0, max=0), TOLERANCE and fixtures untouched, unit tests pass.

## Asm evidence and derived order
1. **sigma2** (`process`, ~22f88294f): `cvtss2sd; mulsd xmm2,xmm2; mulsd xmm2,[1/6.25 double]; cvtsd2ss`. So sigma2 = (float)((double)r * (double)r * (1/6.25)), i.e. r*r first, then the constant. The old port did ((1/6.25)*r)*r, which rounds differently. This was the main bug.
2. **init_gaussian_kernel** (inlined-out, 22f881300): `divss xmm7 = 1.0 / (2*sigma2)` hoisted before the loop (22f881387); per tap `cvtsi2ss(-l*l); mulss xmm0,xmm7; call expf` (22f8813a1..a5), weight summed in order with `addss` (22f8813b4). Normalisation: `divss xmm2 = 1.0/weight` (22f8813c9), then `mulps`/`mulss` of every tap by that reciprocal (22f881407, 22f88145a). So the divides by (2*sigma2) and by weight are reciprocal-multiplies (fast-math).
3. **Vertical bulk** (columns 0..width&~3), 22f881720-22f8817fa: four-lane `mulps` then `addps` onto the accumulator, k strictly ascending (unrolled by 2 but chained: (acc+p0)+p1). Per channel this is a plain sequential sum; no FMA, no reassociation.
4. **Vertical leftover columns** (width%4), 22f881900-22f8819d2: the k loop is vectorised: `unpcklps/movlhps` gather 4 input taps, `mulps` with 4 mat taps (`movups [r8-0x10]`), `addps` into one accumulator (lane l = terms 4q+l), then `movhlps; addps` (l0+l2, l1+l3) and `shufps 0x55; addps` -> (l0+l2)+(l1+l3), then the remaining `wd%4` terms one at a time with `mulss/addss` (22f881980-22f8819b0). For 2*rad <= 2 (rad=1) it jumps to the scalar path (22f881cd0 -> 22f881961).
5. **Horizontal pass**, 22f881b00-22f881b88: identical structure on `mat` x `temp_buf`: `movups; mulps; addps` 4 lanes, combine `movhlps/addps`, `shufps 0x55/addps`, then `addss` tail of wd%4 (1 or 3) terms; rad=1 (`cmp ebx,2; jbe`) goes sequential (22f881ce4).
6. **Mix** (22f881b8c-22f881bbf): `diff = in - sum` (subss); `absdiff = |diff|`; `if absdiff > thr` : `max(absdiff-thr, 0)` with sign of diff (`andps` masks), else 0; `detail*amount` is `mulss` then `addss in` (separate, no FMA). Same as the old port.

## Why earlier experiments failed
They changed the horizontal reduction only; the sigma2 rounding and reciprocal-multiply kernel were still wrong, so every kernel tap differed by an ulp for some radii, and the pairwise combine order variants could not fix that. The 4-lane (l0+l2)+(l1+l3) combine plus tail is required, and the vertical bulk must stay sequential.

## Code
`ports/lx-op-sharpen/src/lib.rs`: `red4` (reduction order), `gaussian_kernel`, sigma2 expression, leftover-column path.
