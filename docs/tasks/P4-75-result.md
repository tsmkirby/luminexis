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

## Phase 3

- FDC uses the single-thread shipped worker as its reference. The fixture generator only permits other FDC thread counts in probe directories. With one vs. eight OpenMP threads, hybrid differs by 44/136/38/152 lanes and pure by 104/310/165/224 on seam/multi/X-T5/extreme, respectively. Each fixed count repeats exactly. The first differences are at row 96, or row 192 on multi. The final chroma median reads across the interior boundary where homogeneity-sum scratch aliases previous tile data. The Rust implementation must preserve single-worker tile order at this dependency.
- Both Rust FDC variants passed the single-thread shipped comparison over 650,704 lanes per variant (44 fixtures) and the one/eight-worker test over 950,292 lanes per variant. Shipped GIMPLE and a tile scratch comparison identified the solitary-green selection arithmetic, the green-block operation order, the independent 13-tap reduction on each convolution row, and the inverse matrix's shared real-valued expressions.
- Monochrome and photosite passthrough use the shipped OpenMP workers for the oracle. Both Rust paths matched all 650,704 lanes. Their shipped oracle output digests agree at one and eight threads.
- Dual mode 3074 uses Markesteijn 3-pass as high detail and linear-only VNG with two 3×3 red/blue color-difference median passes as low detail. The high image supplies the Scharr mask from square-root intensity after optionally undoing upstream WB. The mask uses a sigmoid with contrast `0.005 * slider^1.1`, then a 9×9 Gaussian at sigma 2. The blend evaluates `low + mask * (high - low)`. The diagnostic mask route writes it to lane 3 and leaves high-detail RGB in place. The oracle runs the shipped demosaic workers and shipped DLL functions for Scharr, sigmoid and Gaussian, with a version-pinned worker context. Both default-threshold blend and mask with WB gains `[2.2, 1.0, 1.6]` matched all 650,704 lanes.
- `DT_DEV_PIXELPIPE_DISPLAY_PASSTHRU` selects the separate CFA box-average kernel in `rcd.c:86–116`. The X-Trans version is exposed as `MaskPreviewBox3` and matches the shipped worker across all 44 fixtures. The worker uses `rcpps` and one Newton step on integer neighborhood counts. The Rust table contains the nine refined Intel reciprocals derived from the existing RCD table and the shipped box-worker instruction order.
- `DemosaicMode::ALL` lists the full-resolution CPU routes. `demosaic` takes a CFA phased to the supplied mosaic and writes interleaved camera RGB in a four-lane buffer. Initialize lane 3 to zero before a call. The dual mask option returns the mask in that lane. The enum exposes both FDC variants so the pipeline can apply the ISO crossover. True monochrome sRAW is an RGBA copy in darktable. Reduced-scale preview, ROI/strip selection, and optional pipeline post-processing remain pipeline concerns.

### Reproduce Phase 3

From the worktree root, generate the Phase 1 inputs and the Phase 2 VNG/3-pass references as above if absent. Then run:

```powershell
$env:CARGO_BUILD_JOBS = '8'
$env:LX_THREADS = '8'
$p = 'C:/msys64/ucrt64/bin/python.exe'
$port = 'ports/lx-op-demosaic-xtrans'
& $p "$port/cref/build_shipped.py"
foreach ($mode in @('fdc-hybrid', 'fdc-pure', 'monochrome', 'photosite', 'box3', 'dual', 'dual-mask')) {
    & $p "$port/cref/phase2_fixtures.py" $mode --threads 1
}
cargo test --offline --manifest-path "$port/Cargo.toml"
cargo test --offline --release --manifest-path "$port/Cargo.toml"
& $p "$port/cref/full_frame.py"
& $p "$port/cref/bench.py"
& $p "$port/cref/darktable_bench.py"
```

The decoded 7872×5196 full-sensor mosaic uses CFA `110112112110201021112110110112021201`, black level 1020 and white level 16383. `target/bench/xt5.f32` has SHA-256 `1f67f705e8cfcfa9993577c183d653c40339e4d40948438484e85c88b08f9982`. The benchmark times five kernel calls per mode and thread count in a fresh process. Input decoding, file I/O and the caller's initial output clear are outside the timer. Each kernel's allocations and thread dispatch are included. The comparison is against the isolated shipped darktable CPU workers with identical input and CFA. FDC's shipped timings use one worker to preserve the chosen reference bits.

`target/bench/darktable` contains eight XMPs and `run.ps1`, which gives the CPU and OpenCL darktable-cli commands for the selectable methods. For example, outside the sandbox, run `& "$port/target/bench/darktable/run.ps1" -Mode dual,fdc-hybrid -Backend CPU,OpenCL -Threads 1,6,16,32 -Repeat 5`. The runner uses a fresh configuration and cache under its export directory, disables sidecar writes, and saves per-export `perf` and `opencl` logs. The FDC XMPs share method ID 1028; the runner sets the crossover by mode and forces one worker. Darktable marks FDC CPU-only, so the OpenCL-enabled command can only time its CPU fallback. Dual-mask and box-preview display are transient pixelpipe states controlled by the GUI, so they are benchmarked by the isolated workers. No darktable-cli exports were run in the sandbox.

### Full-frame CPU timing

Milliseconds per kernel call, median of five. Each sequence is in thread order 1, 6, 16, 32.

- **VNG** Rust `5147.509, 973.837, 399.977, 273.945`. Shipped `2846, 1096, 940, 1268`.
- **Monochrome passthrough** Rust `101.328, 32.974, 26.609, 25.239`. Shipped `52, 30, 26, 24`.
- **Photosite color passthrough** Rust `94.846, 33.581, 27.769, 25.223`. Shipped `89, 33, 26, 24`.
- **Box mask preview** Rust `728.777, 138.444, 55.672, 36.285`. Shipped `1073, 193, 76, 49`.
- **FDC hybrid** Rust `8659.168, 4785.796, 4662.498, 4562.644`. Shipped single-thread `22000`.
- **FDC pure** Rust `7502.814, 4650.500, 4652.266, 4514.925`. Shipped single-thread `20970`.
- **Markesteijn 1-pass** Rust `3894.543, 792.544, 325.185, 244.500`. Shipped `1886, 464, 258, 171`.
- **Markesteijn 3-pass** Rust `10793.358, 1974.865, 858.600, 639.601`. Shipped `4928, 1333, 615, 413`.
- **Markesteijn dual blend** Rust `15007.159, 2916.461, 1364.214, 1035.114`. Shipped `8467, 2634, 1469, 1184`.
- **Dual mask display** Rust `12787.312, 2507.640, 1092.934, 809.098`. Shipped `8230, 1771, 857, 685`.

The FDC timings include the serial scratch preparation and parallel AVX convolution. Markesteijn reuses tile buffers, builds homogeneity across contiguous derivative rows and uses rolling integer sums for its 5×5 window. The final linear border pass visits only the edge strips. VNG, the dual low-detail image and box preview reuse interpolation taps cached by CFA phase. Dual smoothing uses fixed comparators for its 3×3 median. The unchanged monochrome kernel ranged from 47.093 to 101.328 ms across the two single-thread Rust runs. Use the sample logs under `target/bench` when comparing across runs.

Both FDC variants and box mask preview beat their shipped references at one thread. VNG and the dual blend beat the shipped references at 16 and 32 threads. Markesteijn 1-pass, Markesteijn 3-pass and dual mask display remain slower than the shipped worker at the measured thread counts.

### Final verification

- The full X-T5 frame matches the shipped single-thread FDC worker in all **163,611,648 output lanes per variant**. This comparison used a fresh 32-worker Rust process and compared the output bit patterns directly. The fixture suite also checks the one/eight-worker comparison and repeated eight-worker run for every CPU route, including both diagnostic mask paths.
- Final debug and release offline tests passed. Regenerating the full-frame mosaic produced the same digest. The eight XMP parameter blobs decode to their source method IDs, and the generated PowerShell runner parses successfully.
- The original RAF, shipped object and DLL SHA-256 values agreed before and after. The inspected demosaic and mask sources tracked at the start of the port also retained their hashes. No build path was denied, no command hung, and all generated binaries and exports stayed under ignored worktree paths.
