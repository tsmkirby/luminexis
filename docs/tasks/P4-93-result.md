# P4-93 Bayer demosaic

**Partial delivery.** Native GPU Bayer previews now choose the reduced sampler at or below 0.5×. A detail-mask request forces full demosaic and full-quality previews suppress dual blending. When the full route is selected, the graph resamples camera RGB immediately after demosaic. Lens, orientation and crop operate on the scaled frame. The native API takes an explicit preview scale and interpolator, so callers can distinguish a preview pipe from an export with late scaling. At reduced resolution, photosite color uses the half-size sampler, following darktable's OpenCL method selection.

PPG shares the green reconstruction across each GPU workgroup and its halo. RCD dual builds the Scharr mask from the full high-detail frame in a single Bayer dispatch and submits the linear, smoothing and blend passes together per 256-row band. The X-Trans dual path uses its existing 64-row bands. The Bayer tests include a signed mosaic that crosses the new band boundary.

The AMaZE and LMMSE oracle now calls the shipped C++ AMaZE object and shipped C LMMSE worker. It captures primary AMaZE, AMaZE dual, mask display and all five LMMSE refinement values across all Bayer phases. The CPU and GPU ports of these methods remain pending. The oracle, lowering and scratch-layout notes are in the [Bayer dossier](../ports/demosaic-bayer.md).

## Verification

Commands below ran from the worktree root. Cargo ran offline with four build jobs and GPU tests ran offscreen.

| Gate | Command | Result |
|---|---|---|
| Shipped CPU oracle for existing modes | `C:/msys64/ucrt64/bin/python.exe ports/lx-op-demosaic-rcd/cref/bayer_preview.py` | 72 outputs and 1,851,968 lanes matched between 1 and 8 OpenMP workers |
| Shipped CPU oracle for AMaZE and LMMSE | Same command with `--advanced` | 64 of 128 outputs and 1,594,880 lanes matched at 1 and 8 workers. All 64 multi-tile captures differed and the command exited 1 with a difference count for each case |
| Shipped arithmetic dumps | `C:/msys64/ucrt64/bin/python.exe ports/lx-op-demosaic-rcd/cref/bayer_lowering.py` | GCC 16.2.0 rebuilt 31,808 bytes of AMaZE machine code and 233,600 bytes of demosaic machine code byte-for-byte. The 240-byte and 16,896-byte read-only constant sections also matched |
| RCD and existing Bayer CPU | `cargo test --offline --release --manifest-path ports/lx-op-demosaic-rcd/Cargo.toml -- --nocapture` with `LX_THREADS=1` and again with `LX_THREADS=8`, with `LX_BAYER_ORACLE_BITS` set to the absolute `ports/lx-op-demosaic-rcd/target/bayer-preview` directory | 22 tests passed at each setting. Each run compared 88 Bayer dispatches and 1,873,552 lanes. All 33 shipped RCD captures, two passthrough captures and 8,294,400 reconstructed lanes passed the existing bit-exact gates |
| Bayer GPU | `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test bayer_twin -- --nocapture` | Five passed, including native preview replay and 2,212,852 compared f32 lanes. The preview replay also compared a 21×26 display frame byte-for-byte |
| Geometry and full-size RCD GPU | `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test geometry_twin -- --include-ignored --nocapture --test-threads=1` | 14 passed. RCD matched Rust bitwise on 53 fixture cases and on the 5976×3984 Leica and 9568×6376 Sony mosaics |
| X-Trans CPU | `cargo test --offline --release --manifest-path ports/lx-op-demosaic-xtrans/Cargo.toml -- --nocapture` | 14 passed. The thread test compared 950,292 lanes per mode at 1 and 8 workers in ten modes |
| X-Trans GPU | `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test xtrans_twin -- --include-ignored --nocapture` | Six passed, including all six modes on the 40 MP X-T5. Five modes matched bitwise and the dual maximum error was 8.9e-8 |

PPG at median thresholds 0 and 0.25 remained bit-identical to Rust on the synthetic GPU cases, as did VNG4 and both full-size passthroughs. RCD dual's maximum error was 3.5762787e-7 overall and 1.7881393e-7 across the 256-row bands. Threshold-zero and the mask fixture remained bit-identical. The standalone preview samplers remained within 9.536743e-7 of Rust.

The oracle pins the shipped AMaZE object SHA-256 `65c963ec9b6ef8eca3eb83ad4008de296f347c5ce6632e784e1b6bc1e2cd5bae`, demosaic object SHA-256 `8ec2cda53b0c0d330875a8c6f56c15198cd03caf074a0e86626954afc76822b0`, and `libdarktable.dll` SHA-256 `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`. The oracle links these objects only in the test harness. The 199 RCD fixture files, 483 X-Trans fixture files and X-T5 RAW matched their SHA-256 hashes before and after their suites. The synthetic DNG and the Leica and Sony converter inputs also matched their pre-run hashes.

The advanced oracle also exports both shipped LMMSE gamma tables, 65,536 f32 entries each. Their SHA-256 digests are `cd9c6314c1eb0e5d62153748183d33dd847b5a05cb8f300d43ecc883f3f794a1` (forward) and `9658608ab83469d75f49b89c3ebd73376f0c97e20a26ab3c3398fd00e86542b1` (inverse).

The first geometry test invocation lacked pre-run hashes for its worktree fixture files. The recorded full rerun captured pre- and post-run SHA-256 for 2,953 geometry files, including the two generated corpus mosaics, and all hashes matched.

## Speed

i9-13900K and RTX 4090. Full-size input was 2048 × 1536, with reduced preview at 768 × 576 and scale 0.375. Rust, WGSL and the shipped CPU wrapper used the same synthetic signed mosaic. Each native and shipped CPU timing is a median of 11 runs after three warm-ups, with eight CPU workers. The WGSL column uses the first resident-only measurement. The full-size OpenCL values are the fastest stock CLI event sums across the two three-run batches, using a synthetic Bayer DNG of the same size. The stock CLI rounds individual events to 0.1 ms. Preview OpenCL timing uses the installed kernels directly and is carried forward from Part 1.

| Mode | Rust CPU ms | Darktable CPU ms | WGSL device ms | Darktable OpenCL device ms |
|---|---:|---:|---:|---:|
| PPG, median off | 32.756 | 22.947 | 0.101 | 0.2 |
| VNG4 | 87.049 | 171.908 | 2.110 | 1.1 |
| RCD dual, threshold 0.2 | 128.932 | 99.977 | 1.429 | 1.5 |
| Monochrome passthrough | 2.353 | 1.967 | 0.029 | 0.1 |
| Photosite color passthrough | 2.097 | 2.364 | 0.029 | 0.1 |
| Half-size preview | 3.356 | 1.669 | 0.010 | 0.032 |
| Monochrome preview | 3.788 | 1.329 | 0.014 | 0.025 |
| AMaZE | Pending | 82.295 | Pending | — |
| AMaZE dual, threshold 0.2 with white balance | Pending | 173.440 | Pending | — |
| AMaZE dual mask | Pending | 102.299 | Pending | — |
| LMMSE 0 | Pending | 25.890 | Pending | — |
| LMMSE 1 | Pending | 35.030 | Pending | — |
| LMMSE 2 | Pending | 55.052 | Pending | — |
| LMMSE 3 | Pending | 70.418 | Pending | — |
| LMMSE 4 | Pending | 95.938 | Pending | — |

- Native timing used `cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example gpu_bench_bayer` with `LX_THREADS=8`. The original native-graph benchmark measured 0.310 ms for PPG and 1.876 ms for RCD dual in Part 1. It measured 0.103 ms and 1.461 ms after these changes, with a repeat at 0.103 ms and 1.780 ms. The resident-only benchmark measured PPG medians of 0.101 and 0.102 ms, and RCD dual medians of 1.429 and 1.560 ms. The two resident sample ranges for RCD dual were 1.390–1.463 and 1.470–1.862 ms. PPG cleared the stock comparison on both runs. RCD dual straddled the fastest reported stock sum.
- VNG4 measured 0.669 ms in the native-graph run and 2.110–2.362 ms across the two resident-only medians. The resident timing uses a different execution context and the VNG4 kernel was unchanged.
- The shipped CPU timing command adds `--bench --advanced` to the oracle. The CLI timing command is `C:/msys64/ucrt64/bin/python.exe ports/lx-op-demosaic-rcd/cref/bayer_opencl_bench.py --repeats 3`. The RCD dual sum includes PPG border, RCD, linear VNG, smoothing, detail mask, Gaussian and final blend events. The latest three RCD dual sums were 50.1, 1.5 and 1.6 ms.
- The WGSL preview samplers use the CPU arithmetic. Native mode selection follows OpenCL, whose edge windows and treatment of signed samples differ. The bounds in the GPU pixel tests are against the CPU sampler.
- No command reached the ten-minute hang threshold.

## Remaining work

- **AMaZE and AMaZE dual CPU.** A thread-invariant Rust result cannot match both shipped schedules on the 289×257 cases. Choose the canonical schedule for divergent pixels and define border input handling for dimensions 16 through 32. The shipped top-corner loads reach source coordinate 32. The tile scratch and arithmetic lowering are documented and still need a Rust implementation and full pixel gate. AMaZE dual can use the existing blend once the primary is available.
- **LMMSE CPU.** The disagreement starts in refinement mode 0 and persists in all five modes, for both signed and normalized nonnegative input. Choose a canonical shipped schedule or adjust the parity scope before gating a thread-invariant port. The gamma, tile and refinement math still need translation and a Rust equality gate.
- **AMaZE and LMMSE GPU.** These require the CPU pixel reference for the 1e-5 pixel gate. The shipped CPU times above provide speed references because darktable lacks their OpenCL primaries.
- **Broader preview integration.** The native Bayer graph selects its route when the caller supplies its preview scale. App preview still uses the existing render path. Thumbnail mip-quality selection, X-Trans reduced previews and the CPU scaled-output route above the Bayer cutoff remain separate work. The native Bayer detail-mask flag selects full demosaic. Downstream detail-mask emission needs a graph consumer and its own parity gate.
- **RCD dual speed gate.** The new scheduling brought the lower resident median below the 1.5 ms stock sum. The repeat median was 1.560 ms and the best OpenCL result is rounded per event. A higher-resolution resident OpenCL comparison and a further reduction in dual processing time are needed to establish repeatable parity at the fastest stock speed.
- **Other Bayer features from Part 1.** Four-color Bayer needs the camera matrix and processed-maximum update. Global green equilibration needs a canonical f64 reduction, and capture sharpening needs a full-pipe oracle.
