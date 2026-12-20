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
