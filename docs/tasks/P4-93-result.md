# P4-93 Bayer demosaic

**Partial delivery.** Implemented regular Bayer VNG4, RCD dual and the CPU
half-size and monochrome reduced-resolution paths. Reused the existing CPU
PPG and both photosite passthroughs and added shipped-oracle coverage for
them. `lx-pipe` selects PPG, VNG4, monochrome passthrough, photosite color,
RCD and RCD dual in the native GPU demosaic stage. The PPG median threshold
and RCD dual threshold, upstream white balance and mask display have native
setters. Preview samplers also have standalone WGSL entry points. The
new pixel paths execute Rust and WGSL with darktable as the test oracle.

The darktable 5.6.2 method inventory has two Bayer dual combinations, RCD
plus linear VNG4 (2053) and AMaZE plus linear VNG4 (2049). The third
combination is Markesteijn 3-pass plus linear VNG for X-Trans (3074), covered
by the existing X-Trans port. Source and lowering notes are in the
[Bayer dossier](../ports/demosaic-bayer.md).

## Verification

| Gate | Command | Result |
|---|---|---|
| Shipped oracle | `C:/msys64/ucrt64/bin/python.exe ports/lx-op-demosaic-rcd/cref/bayer_preview.py --bench` | 72 outputs and 1,851,968 four-channel lanes matched bit patterns between 1 and 8 OpenMP workers |
| Rust CPU | `cargo test --offline --release --manifest-path ports/lx-op-demosaic-rcd/Cargo.toml --test bayer_preview -- --nocapture` with `LX_THREADS=1` and again with `LX_THREADS=8`, plus `LX_BAYER_ORACLE_BITS` set to the absolute `ports/lx-op-demosaic-rcd/target/bayer-preview` directory | Four tests each time, 88 dispatches and 1,873,552 lane bit patterns compared directly and checked against shipped digests in each run |
| Rust CPU regression | `cargo test --offline --release --manifest-path ports/lx-op-demosaic-rcd/Cargo.toml -- --nocapture` | 22 tests passed, including 60 committed blobs, 33 shipped pixel captures and two passthrough captures |
| Bayer GPU | `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test bayer_twin -- --nocapture` | Three passed, including native stage replay and 2,083,856 compared lanes |
| X-Trans CPU regression | `cargo test --offline --release --manifest-path ports/lx-op-demosaic-xtrans/Cargo.toml -- --nocapture` | 14 tests passed with the existing oracle captures copied into the worktree's ignored target |
| X-Trans GPU regression | `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test xtrans_twin -- --include-ignored --nocapture` | Six passed including the 40 MP X-T5 on all six tested modes |

Bayer GPU PPG at thresholds 0 and 0.25, VNG4, and both full-size
passthroughs were bit-identical to Rust on the synthetic inputs. RCD dual's
maximum error was `3.5762787e-7`, with threshold-zero and mask cases
bit-identical on these inputs. The reduced-resolution samplers were within
`9.536743e-7` of Rust. The X-T5 regressions had zero differences in five
modes and a maximum error of `8.9e-8` for dual.

The test-only wrapper calls the shipped object
`introspection_demosaic.c.obj` with SHA-256
`8ec2cda53b0c0d330875a8c6f56c15198cd03caf074a0e86626954afc76822b0`.
The supporting shipped `libdarktable.dll` SHA-256 is
`ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`.
The wrapper gives the PPG median and VNG ring the same image-copy semantics
as the library. The 199 RCD fixture files, 483 X-Trans fixture files and
the one X-T5 RAW file were checked with SHA-256 before and after their runs.
The copied X-Trans fixture source was also checked before and after copying.
All these hashes agreed. The DNGs used for OpenCL timing were synthetic,
with SHA-256 verified before and after export.

## Speed

i9-13900K and RTX 4090. Full-size input was 2048 × 1536 and preview output
was 768 × 576 at scale 0.375. CPU and WGSL numbers use the same signed
synthetic mosaic, median of 11 after three warm-ups. CPU used eight workers.
The two preview OpenCL rows also use the same signed mosaic, running the
installed kernels directly. Full-size OpenCL uses the same geometry and a
synthetic Bayer DNG through the stock CLI. OpenCL device event times for
full-size runs are printed at 0.1 ms resolution per kernel and summed by
mode. The full-size OpenCL cells give the median and fastest of three runs.

| Mode | Rust CPU ms | Darktable CPU ms | WGSL device ms | Darktable OpenCL device ms |
|---|---:|---:|---:|---:|
| PPG, median off | 20.540 | 19.913 | 0.310 | 0.3 median, 0.2 fastest |
| VNG4 | 64.546 | 148.612 | 0.714 | 2.8 median, 1.1 fastest |
| RCD dual, threshold 0.2 | 74.667 | 93.807 | 1.876 | 1.7 median, 1.5 fastest |
| Monochrome passthrough | 1.680 | 1.973 | 0.033 | 0.1 |
| Photosite color passthrough | 1.722 | 1.895 | 0.035 | 0.1 median, 0.1 fastest |
| Half-size preview | 1.941 | 1.578 | 0.011 | 0.033 median, 0.032 fastest |
| Monochrome preview | 2.798 | 1.237 | 0.015 | 0.026 median, 0.025 fastest |
| AMaZE, AMaZE dual and LMMSE | Pending | Pending | Pending | No darktable OpenCL primary |

- LUMINEXIS timing used `LX_THREADS=8` and
  `cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example gpu_bench_bayer`.
  The darktable CPU timing command is the shipped oracle command above.
- The full-size OpenCL run used `darktable-cli.exe <synthetic.dng> <mode.xmp> <output.tif> --hq true --apply-custom-presets false --core --threads 8 --configdir <config> --cachedir <cache> --library :memory: --conf write_sidecar_files=never --conf opencl=TRUE -d perf -d opencl`.
  `bayer_opencl_bench.py` generates equivalent Bayer DNGs and version-6 XMPs.
- Preview took the CPU-compatible sampling route in WGSL. Close-to-edge
  answers can differ from darktable OpenCL because its sampling windows,
  per-site clipping and passthrough method dispatch differ. The direct
  timing harness `bayer_preview_opencl.c` builds with
  `gcc -O2 -I<darktable-src>/src/external/OpenCL ports/lx-op-demosaic-rcd/cref/bayer_preview_opencl.c -lOpenCL -o target/p493-gcc/preview-opencl.exe`.
  Run it with the installed `share/darktable/kernels` path. GCC temporary
  directories were set to workspace-local `target` folders.

## Remaining work

- **AMaZE and AMaZE dual.** The shipped AMaZE tile worker's numeric lowering
  and scratch layout still need to be captured. AMaZE dual already has the
  Bayer low-detail and blend stages, and remains blocked on the AMaZE
  primary. Both require CPU and WGSL gates.
- **LMMSE.** The five refine values need an independent shipped-object
  comparison through its gamma LUTs and iterative refinement. The primary
  and its WGSL version remain unimplemented.
- **Full preview pipeline.** The reduced-resolution GPU sampler is callable
  and benchmarked. The native graph currently expects demosaic to retain
  mosaic dimensions for lens, geometry and late scale. It needs scaled
  downstream ROIs before it can automatically choose the reduced path.
  After full demosaic, the CPU dispatcher still needs the scaled-output
  `clip_and_zoom_roi` route for zooms above the Bayer cutoff.
- **Four-color Bayer and optional processing.** CYGM conversion needs the
  camera matrix and processed-maximum update. Global green equilibration
  still needs a canonical f64 reduction order and full-pipe capture
  sharpening needs its own oracle. These limit coverage of the full
  darktable demosaic module.
- **Speed gate.** PPG and RCD dual exceeded the fastest profiled OpenCL
  execution. PPG needs a resident repeat comparison at finer profiling
  resolution. RCD dual needs lower-cost mask and smoothing dispatches or
  fused passes, checked against the existing threshold and mask fixtures.
