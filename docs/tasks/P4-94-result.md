# P4-94 profiled denoise

**Partial.** The native Rust CPU operator and two WGSL wavelet band kernels are implemented. The shipped CPU parity gate still fails. The complete GPU operator and Fit/full speed gate remain open.

## Delivered

- `ports/lx-op-denoiseprofile` implements manual and automatic non-local means, RGB and Y0U0V0 wavelets, both variance-stabilising transforms, headless variance passthrough, and ROI-dependent scale and tiling estimates.
- The crate includes the unchanged darktable 5.6.2 noise profile database, lookup by normalized maker/model and effective ISO, interpolation, highlight preservation, image defaults, and the stock chroma-only preset. The bundled JSON SHA-256 is `07DC1260E4DA48D7ADE96B8EA699978FA61193381158F0DB5F7825A493B1C9C1`.
- History decoding supports v1–12. The v9 decoder accepts the 296-byte historical layout and the 416-byte C migration intermediate. The shipped helper's reads and writes were tested with padded buffers. Adjacent bytes outside the logical serialization have no Rust representation.
- `lx-pipe` provides GPU band decomposition and synthesis for callers with variance-stabilized buffers. The design records separate Profiled denoise and AI denoise (GreyCard) options in Develop. The changes add no app bridge dependencies and include no UI work.

## Verification

The direct harness used `C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/lib/darktable/plugins/libdenoiseprofile.dll`, SHA-256 `FEAFCCE111BEB3F1D904ECC9FCD9BBB3BA7C72FB0B98FFAA00E9688B8C0EC0A8`. The worktree's copy of the spike omits the ignored source and binaries. All inputs were synthetic. No source photo or corpus file was read.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:Path = "C:/msys64/ucrt64/bin;$env:Path"
$python = 'C:/msys64/ucrt64/bin/python.exe'
$dt = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build'
$work = 'target/p494-oracle'
$port = 'ports/lx-op-denoiseprofile'
cargo test --offline --manifest-path "$port/Cargo.toml"
cargo build --offline --release --example oracle --manifest-path "$port/Cargo.toml"
& $python "$port/oracle/build.py" $dt $work
& $python "$port/oracle/compare.py" $dt $work "$port/target/release/examples/oracle.exe" --strict --opencl
& $python "$port/oracle/band.py" $dt $work
cargo run --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --example denoiseprofile_wavelet
cargo run --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --example denoiseprofile_wavelet -- "$work/band-input.f32" "$work/band-opencl.f32"
```

- Five Rust settings tests passed. Eleven shipped migration captures matched all 4,536 compared bytes. The suite exercises the v9 migration through the padded helper and tests the narrow layout independently. The v12 Rust test round-trips every serialized word in its fixture.
- Eleven CPU configurations produced identical Rust outputs at one and eight workers. Each output contained 50,052 lanes. Across 22 CPU comparisons, 229,609 of 1,101,144 lane bit patterns differed from the DLL in the recorded run. The largest finite absolute difference was `1.02818012e-6`. Both variance-mode passthrough captures matched all lanes. The strict command exited 1. Darktable's wavelet output itself differed by up to 9,338 lanes between its 1- and 8-worker runs on the same input. Counts at eight workers varied slightly across repeated darktable runs.
- The offscreen RTX 4090 Vulkan smoke test matched all 1,404 lanes against its analytic flat-weight reference. A separate 13 × 9 RGB step exercised non-unity weights and nonzero thresholds against the shipped OpenCL program on the RTX 4090. Coarse, detail and reconstructed planes matched 1,392 of 1,404 lanes exactly. Maximum absolute error was `2.9802322e-8`, below the `1e-5` band gate.
- The standalone `darktable-cltest` initialized OpenCL and reached its Windows console key prompt. The waiting process was terminated after the device check. The capture harness then ran the OpenCL comparisons offscreen.

## Speed

Warm module means in milliseconds, measured on the synthetic 129 × 97 step/noise frame with the new VST enabled. Each CPU entry averages five calls. OpenCL averages 20 synchronized calls on the RTX 4090 and excludes image transfer and initialization. Small CPU runs are sensitive to timer granularity and scheduling.

| Mode | Rust CPU 1 | darktable CPU 1 | Rust CPU 8 | darktable CPU 8 | darktable OpenCL |
|---|---:|---:|---:|---:|---:|
| NLM | 6.17 | 8.00 | 3.72 | 3.00 | 3.85 |
| NLM auto | 5.98 | 9.20 | 3.56 | 3.20 | 5.15 |
| Wavelets RGB | 5.30 | 5.40 | 1.42 | 1.40 | 0.90 |
| Wavelets Y0U0V0 | 5.78 | 5.60 | 1.50 | 1.80 | 2.25 |
| Wavelets auto Y0U0V0 | 9.06 | 8.00 | 1.69 | 1.80 | 2.20 |

## Remaining work

- **CPU bit parity** needs separate stage captures for VST, NLM rolling sums, wavelet coarse/detail, and thresholds to isolate the first divergent operation in each path. The shipped wavelet reduction varies with OpenMP worker count and scheduling. The Rust port uses a fixed serial accumulation order, so the serial DLL capture is the comparison target for these reductions.
- **Fixture matrix coverage** needs direct DLL taps for all 42 force samples, camera profile selection and auto estimates, exceptional VST inputs, preview/canvas geometry, and tile boundaries. The offscreen harness currently runs equal-size export ROIs at scale 1. GUI-state variance diagnostics and invalid curve-knot behavior remain unqualified.
- **Full GPU twin** needs the OpenCL-equivalent VST, NLM search and accumulation, wavelet variance reduction and reverse band scheduling, and an early RGB stage entry point. The band comparisons do not measure full-image GPU accuracy.
- **Fit/full speed and pipeline integration** need a native early RGB invocation and matching RAW-backed module taps from darktable, plus a complete GPU path for the best-backend comparison. The timing runs use one synthetic extent and establish no Fit/full speed claim.
