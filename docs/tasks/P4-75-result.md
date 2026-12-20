# P4-75 phase 1 — Markesteijn 1-pass

## Progress

- Read `docs/PORTING.md`, RCD crate/oracle layout and RCD dossier, darktable `xtrans.c:45–514` and `vng.c:20–141`.
- Shipped object symbol census: `xtrans_markesteijn_interpolate` is inlined into `process`; `xtrans_markesteijn_interpolate._omp_fn.0` and `_vng_lininterpolate` are local symbols. The RCD globalize-and-call approach therefore needs a verified outlined-worker context or a process harness.
- Work in progress: scalar Rust source transcription. Exactness has not yet been established.

## Synthetic parity achieved

- Shipped object SHA-256 `8ec2cda53b0c0d330875a8c6f56c15198cd03caf074a0e86626954afc76822b0`.
- `cref/build_shipped.py` globalizes outlined tile worker and `_vng_lininterpolate`; C driver reconstructs the worker context from `process:0x2f9b6–0x2fad2` and worker `0xd330`. Scratch zeroed, aligned to 64 bytes, sized for 8 OpenMP workers. The driver supplies memcpy for `dt_iop_image_copy`. No source rebuild. The C caller's hex map is a source transcription. Repeat generation gave identical SHA-256 for all five fixtures.
- Initial strict comparison 2889 divergent lanes (all interior/reconstructed): flat 0, gradient 149, edge 78, clipped 11, seam 2651. Gradient first at (12,12,G) Rust 0.14257813/ship 0.14270866; edge first (12,14,R) one ULP. No border or sampled mismatches.
- Worker disassembly final normalization `0x104bc–0x104cf` shows scalar reciprocal followed by three multiplies. RCD's existing `cref/probe/tu.optimized` contains the Markesteijn worker lowering, including `g_542`, `_1184`, `_1185` (green block), `vect_y_409.3861_802` (vector Y conversion), `_3158` and `_3143` (opposite chroma). Multiplication by rounded 1/3 reduced residuals to 233; green block reassociation and vector Y sum order reduced to 30; grouping the two neighboring greens in the opposite-color estimate removed all remaining residuals.
- `cargo test --offline --manifest-path ports/lx-op-demosaic-xtrans/Cargo.toml --test oracle_pixels -- --nocapture` passed 80328 lanes across five synthetic fixtures at zero tolerance. Release retest also passed after final correction.
- Next: real X-T5 crop, then thread invariance if exact.



## Real crop and threading gate achieved

- Real fixture `xt5`: rawler 0.8.0 decoded the named X-T5 compressed RAF, 7872x5196. Center 128x128 crop starts at zero-based sensor coordinate (3872,2534); use raw CFA matrix phased to that coordinate (`102120211011011211120102011211211011`). Normalize each sampled code using `(code - 1020.0f32) / (16383.0f32 - 1020.0f32)`. This isolates the demosaic kernel; no WB or upstream darktable pipeline capture is implied. Input and output SHA-256 `af633543c9646af69cbab50c13274b2db2cdf06e199aac733c212c338835943a` and `eedc628880ceac6b924868ab8133be750a730b93e8a326b3ac40a2d2690f40ad` respectively. The 65,536 output lanes are bit-identical. Extraction and oracle reproduction passed twice. Original RAF SHA-256 `b2a067e7fda16338f15c2532caa12b238b2415dc1c75a96a6d24d3445cfd0ae3` remained identical on both hash checks.
- Added lx-par dispatch for disjoint complete tile-row output bands of 98 rows; last partial band runs on caller. All CFA and tile coordinates remain global. Border interpolation runs after tiles. `thread_invariance.rs` compared a 419x567 frame with five full tile-row bands and one partial tail at one and eight workers, repeated eight-worker run, 950,292 lanes exact.
- Expanded the synthetic gate to all 36 offsets of the 6x6 CFA matrix and a 219x233 multi-tile edge fixture (two complete parallel tile-row bands plus a partial tail). Final total **43 fixtures, 579,076 output lanes, zero mismatches**. This includes 42 synthetic fixtures and the real X-T5 crop. All four lanes compared. `tests/cref-ship.sha256` pins every input and oracle output; `oracle.rs` checks all 86 binary digests before or independently of the exact pixel comparison. Binary fixtures and build products live under ignored `target/` directories.
- Final debug and release `cargo test --offline` succeeded (three integration gates: file digests, zero-tolerance pixel oracle, thread invariance). No pre-existing tests changed. All commands completed within the time limit; no access-denied build paths.

## Reproduce from the worktree root (PowerShell)

```powershell
$env:CARGO_BUILD_JOBS = '8'
$env:LX_THREADS = '8'
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-demosaic-xtrans/cref/build_shipped.py
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-demosaic-xtrans/cref/fixtures.py
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-demosaic-xtrans/cref/real_fixture.py
cargo test --offline --release --manifest-path ports/lx-op-demosaic-xtrans/Cargo.toml -- --nocapture
```

## Handoff

Phase 1's ordered gates are complete for the isolated Markesteijn 1-pass kernel and these fixtures. Current API accepts finite single-channel mosaics, supplied valid X-Trans pattern, dimensions >=24, and a caller-owned RGBA buffer. Full pipeline integration (method dispatch, small-ROI fallback, strip scheduling, metadata and optional stages), additional stress inputs, and wider real-frame coverage remain open. The next algorithm phase can use the same shipped-worker context with its own pass/pad/ndir values, then establish fresh gates. The reference harness uses zero-initialized scratch by design and source-order hex setup; it is an isolated shipped machine-code oracle, rather than a full darktable pixelpipe replay.

## Phase 2

### Done

- Markesteijn 3-pass shares the 1-pass worker transcription and uses the shipped object's eight-direction worker and 17-pixel linear border as the reference. Added a 141×127 stress mosaic with values from −2 through 16, including near-black and zero samples.
- X-Trans VNG uses the shared linear interpolation, an ordered gradient table for each of the 36 CFA phases and 32-row lx-par bands with two linear halo rows on each side. The shipped reference calls `vng_interpolate` directly with filter code 9 and zero-initialized scratch and output. The Rust VNG API writes zero to lane 3.
- Recorded all X-Trans method IDs in the dossier. The 3074 dual method pairs Markesteijn 3-pass with linear-only VNG, followed by two passes of color smoothing on the low-detail image.
- Added the shipped FDC oracle for hybrid and pure chroma. The driver reconstructs the outlined worker's ISO weights, CFA setup and argument layout from the shipped parent and worker.

### Verified

- Markesteijn 3-pass matched **650,704 lanes across 44 fixtures** at zero tolerance. The reused suite covers every CFA phase, flat and gradient inputs, edges, saturated values, tile seams and the real X-T5 crop. The 58 initial reconstructed-lane differences at seams came from the two-lane derivative epilogue, confirmed by comparing intermediate derivatives and the existing GCC dump. The shipped worker outputs produced the same file digests with one and eight OpenMP threads.
- Debug and release offline tests passed after enabling lx-par. The 419×567 thread test compared all 950,292 lanes for one versus eight threads and a repeated eight-thread run. It exercises six full 88-row bands and a partial tail for 3-pass. The 1-pass tests still pass.
- VNG matched **650,704 lanes across the same 44 fixtures**. The initial 26,703 differences were in reconstructed interior lanes. The shipped gradient worker's reciprocal followed by multiplications removed every difference. Shipped output digests agree at one and eight OpenMP threads. Debug and release suites pass with lx-par enabled. The 419×567 case compares 950,292 lanes per run across one thread, eight threads and a repeated eight-thread run, including 17 complete bands and the partial tail.
- FDC reproduced all digests on a repeat at each fixed thread count. Comparing one with eight OpenMP workers, four fixtures differ in both modes. Hybrid differences by fixture are seam 44, multi 136, X-T5 38 and extreme 152 lanes. Pure differences are seam 104, multi 310, X-T5 165 and extreme 224. The differences start at row 96 (row 192 on the multi fixture), where the one-worker run reuses scratch from an earlier tile-row band and the eight-worker run starts with a fresh range. Clearing the aliased homogeneity-sum scratch at that band boundary in an isolated diagnostic made the pure X-T5 results identical across the two runs. The regular oracle keeps the shipped scratch reuse behavior.
- Final regeneration of the 3-pass and VNG outputs matched their pinned digests, and the release suite passed again. SHA-256 before and after agreed for the original RAF (`b2a067e7fda16338f15c2532caa12b238b2415dc1c75a96a6d24d3445cfd0ae3`), shipped object (`8ec2cda53b0c0d330875a8c6f56c15198cd03caf074a0e86626954afc76822b0`) and inspected darktable source files. All builds and generated files stayed in the X-Trans worktree. No command exceeded the time limit or hit an access-denied build path.

### Reproduce

Generate the Phase 1 inputs first if absent. From the worktree root:

```powershell
$env:CARGO_BUILD_JOBS = '8'
$env:LX_THREADS = '8'
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-demosaic-xtrans/cref/build_shipped.py
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-demosaic-xtrans/cref/phase2_fixtures.py markesteijn-3 --threads 8
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-demosaic-xtrans/cref/phase2_fixtures.py vng --threads 8
cargo test --offline --release --manifest-path ports/lx-op-demosaic-xtrans/Cargo.toml
```

To reproduce the shipped FDC variation, generate the two thread counts into separate ignored probe directories and compare the printed SHA-256 lines.

```powershell
$p = 'C:/msys64/ucrt64/bin/python.exe'
$fixtures = 'ports/lx-op-demosaic-xtrans/cref/phase2_fixtures.py'
foreach ($mode in @('fdc-hybrid', 'fdc-pure')) {
    $single = & $p $fixtures $mode --threads 1 --probe
    $parallel = & $p $fixtures $mode --threads 8 --probe
    Compare-Object $single $parallel
}
```

### Next

Choose one fixed FDC reference before the Rust parity gate. The shipped one- and eight-worker results cannot both be the target for a thread-invariant port. Then port FDC, both passthrough modes and Markesteijn 3-pass dual in that order. Full-frame CPU benchmarks and the external darktable-cli commands and XMPs follow the per-mode parity and threading gates.
