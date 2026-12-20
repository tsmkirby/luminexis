# P4-77 phase 1 progress

## Done / verified
- Read PORTING.md, sharpen implementation and oracle and existing shadhi dossier.
- Read CPU shadhi process, Gaussian coefficient and recursive blur, bilateral grid, splat, blur and slice source. Source defaults to bilateral (enum 1), despite task wording; Gaussian is enum 0.
- Originals preflight SHA256:
  - shadhi.c 3F6066302BA4C714304EB369D8A9B67CB6B55952CE846E706153658B964CD163
  - gaussian.c FC189DA0900A561448C507633204E9E149ABCFEEA6280A5EA3F9EB0E9E795C0E
  - bilateral.c 7D27A02FB72C518FDFEB82A9DD9B9591811FD30ABBB44413FB8CC6F998F48781
  - introspection_shadhi.c.obj 77B8ABE963A365DA6F473F9972B247B74691534062360354B77FFCB5661281EE
  - gaussian.c.obj 7F374ADED9610333E4F0D02589F253B869D0BCD9173CC618907423C88135484D
  - bilateral.c.obj 23C2A0B37EF05F4DA3C376AB6305D15FFDE2B29BEF47CFB93EA65029D39949F6
  - libshadhi.dll C093AB8C1BD856B8E9A87FDFDDEA857111B9130693BCBCAE5EFF42BE31671806
  - bench/work/corpus/leica.dng 26BE5E06DFB53A2938DAB3CA8F06024533A9C0DD0C652938F39EB48BC325F95E

## Done
- Added CPU crate, all v5 parameter fields and v1-v5 history decoder, both blur paths and CPU mixer.
- Built shipped-object oracle in crate target/cref; generated fail-fast stubs for unreachable functions. Exact rebuilt .text hashes match all three originals; lowering details recorded in dossier.
- Initial 140 synthetic comparisons brought from 112 differing cases to zero. Expanded gate to 436 cases (408 synthetic, 28 real photo crop cases), with strict all-four-lane bit comparison. No tolerance changes.
- Headless CPU bridge captured full 5976x3984 Lab image from a worktree-local copy of bench/work/corpus/leica.dng. Full Lab SHA256 A8E4CB299FFE0B6B9A9A00256DAE64B1EBB9B14597BCB4EFBF0D36BCEDDA458F. The generated reference data and executable stay in ignored target paths. Existing pre-sharpen Leica fixture SHA256 A8873887BE3605679FA19DA726FB9414D8903B6B1638C65F689FF9A9070CE662.
- lx-par Gaussian columns/rows, mixer and bilateral slice parallelized; serial single-slice bilateral grid retained for fixed arithmetic order.

## Verified
- cargo test --offline --release --manifest-path ports/lx-op-shadhi/Cargo.toml, CARGO_BUILD_JOBS=6 LX_THREADS=6: history, shipped-object oracle (436 cases), thread_invariance all pass. Oracle MXCSR 0x9fc0. Thread-invariance compares 1 vs 6 on 521x197 for both algorithms and three orders.
- Full Leica CPU kernel timing, one warm-up then five measured calls, release, 6 threads, actual full Lab frame, radius 100, default remaining controls, scale=iscale=1:
  - Gaussian: median 681.69 ms; min 613.45 ms. Samples 613.45,622.94,681.69,703.16,756.48 ms.
  - Bilateral: median 530.74 ms; min 459.91 ms. Samples 459.91,493.48,530.74,540.07,597.61 ms.
- Source and shipped object hashes rechecked after work; all seven source/object/DLL hashes and original Leica DNG SHA256 match preflight. Existing photo fixture hash also unchanged. No git commands, no GPU, no GUI, no build-path access denial, no command exceeded 10 minutes.

## External darktable CPU timing (pending)

Generate XMPs with the following command from the worktree root; already generated locally:

```powershell
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-shadhi/cref/benchmark_xmp.py
```

Exact full-size export commands for execution outside the sandbox. Both use the copied input
and separate outputs, disable OpenCL, disable sidecar writes and enable per-module timing.
Run each six times (first warm-up), taking the median of the five shadhi CPU module times in
the -d perf log. Darktable uses six OpenMP threads for this timing, while the port pins the
bilateral reduction to one reference slice.

```powershell
$env:OMP_NUM_THREADS = '6'
& C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/bin/darktable-cli.exe C:/Dev/LUMINEXIS-shadhi/ports/lx-op-shadhi/target/cref/full/leica.dng C:/Dev/LUMINEXIS-shadhi/ports/lx-op-shadhi/target/cref/full/gaussian.xmp C:/Dev/LUMINEXIS-shadhi/ports/lx-op-shadhi/target/cref/full/gaussian.tif --hq true --apply-custom-presets false --core --threads 6 --configdir C:/Dev/LUMINEXIS-shadhi/ports/lx-op-shadhi/target/cref/full/config --cachedir C:/Dev/LUMINEXIS-shadhi/ports/lx-op-shadhi/target/cref/full/cache --library :memory: --conf write_sidecar_files=never --conf opencl=FALSE --conf plugins/imageio/format/tiff/bpp=32 --conf plugins/imageio/format/tiff/compress=0 -d perf --disable-opencl
& C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/bin/darktable-cli.exe C:/Dev/LUMINEXIS-shadhi/ports/lx-op-shadhi/target/cref/full/leica.dng C:/Dev/LUMINEXIS-shadhi/ports/lx-op-shadhi/target/cref/full/bilateral.xmp C:/Dev/LUMINEXIS-shadhi/ports/lx-op-shadhi/target/cref/full/bilateral.tif --hq true --apply-custom-presets false --core --threads 6 --configdir C:/Dev/LUMINEXIS-shadhi/ports/lx-op-shadhi/target/cref/full/config --cachedir C:/Dev/LUMINEXIS-shadhi/ports/lx-op-shadhi/target/cref/full/cache --library :memory: --conf write_sidecar_files=never --conf opencl=FALSE --conf plugins/imageio/format/tiff/bpp=32 --conf plugins/imageio/format/tiff/compress=0 -d perf --disable-opencl
```

## Next / outstanding
- Extend isolated shipped probes for extremely narrow bilateral grids, nonfinite/denormal input,
  tiny order-two sigma, invalid scale and all slider boundary cases. Current narrow bilateral
  fallback is safe but its bits are not verified. Review fixed single-slice reference choice
  against six-thread shipped bilateral (whose results vary by reduction grouping).
- Extend migration rejection probes for unknown versions in the shipped callback.
- Obtain external darktable timing and compute comparison. No pre-threading timing was
  measured. Full phase acceptance awaits remaining corner-case gates and review.


## Final checkpoint
- Extended radius/scale/order coverage to 612 shipped-process cases (including radius below
  0.1, radius 500, preview scale 0.125, scale 2 and default handling of order 3). Five
  new cases exposed subnormal lane-3 recurrence residuals (7 lanes each, max 2e-44).
  Scoped FTZ/DAZ in each x86 worker and caller, restoring the previous MXCSR on exit,
  removed all residuals. Release oracle, history and thread-invariance tests pass.
  Non-x86 subnormal parity remains unverified.
- Shipped legacy_params gate now compares status, new size/version and full 48-byte
  result for 16 migrations (v1-v4 x positive, negative and both signed-zero radii).
  All exact. Rust v5 reads and invalid length/version checks also pass.
- Repeated full-RAW benchmark after FTZ/DAZ change, same input/settings, 6 workers:
  Gaussian median 480.91 ms, min 414.70 ms, samples 414.70/425.61/480.91/588.70/801.42.
  Bilateral median 397.94 ms, min 376.24 ms, samples 376.24/381.18/397.94/408.75/523.52.
  Timing spread is substantial; retain both runs in this record.
- External CLI timing and the exceptional/narrow bilateral cases remain outstanding.
