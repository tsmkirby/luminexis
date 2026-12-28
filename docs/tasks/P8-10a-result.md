# P8-10a camera profiles

The native renderer applies a selected DCP after the base Color Calibration adaptation.
Color Input and earlier caches stay intact. With no selection there is no extra pixel pass.
History carries the immutable parsed tables and content hash. The CPU piece hash,
GPU Fit and full keys, and resident calibration key all include the selection.

The linear transform undoes the active adaptation, input matrix and daylight gains.
The chosen white sets the scene neutral and inverse-temperature weight. The forward
path uses calibration and ForwardMatrix. The fallback uses inverse ColorMatrix and
Bradford. Linear ProPhoto carries HueSatMap, exposure offset and LookTable in that order.
The DCP tone curve stays parsed. Highlights use the last value row without clipping.
The GPU uses a separate in-place dispatch and one table buffer per pipe, retained by hash.

Catalogue schema 6 stores imported revisions and backs up profile files. Saved edits,
undo, redo, Sync and Reset carry the selection. Each document caches resolution failures
and reports them once per selection. Whole camera names and regional aliases are checked.
The bench accepts LX_BENCH_EXPORT_EDIT=profile=<path to .dcp>. No UI or amount control.

## Checks

80 focused tests passed. Commands below use cargo test --offline. Repeats count once.

| Arguments | Passed |
| --- | ---: |
| -p lx-library --test profiles --test edit_history | 7 |
| -p lx-library --test engine migrates_v1_catalogue | 1 |
| -p lx-history --test model | 8 |
| -p lx-semantic --lib | 42 |
| -p lx-profiles --lib --test discover | 12 |
| -p lx-profiles --test bigtable dcp | 3 |
| -p lx-pipe --lib camera_look | 5 |
| -p lx-app --lib camera_profile | 2 |

Synthetic profiles only. Equivalent forward matrix max absolute change 2.39e-7.
Tungsten and daylight gray max 1.20e-7. Custom WB moved the weight by more than 0.9.
Independent f64 table reference max 9.54e-7. Hue seam 0, value seam 3.58e-7.
RTX 4090 Vulkan offscreen versus CPU max 1.32e-6 over two weights.
The equivalent matrix initially missed by 5.18e-5. Inverting the same normalized
primaries transform in both directions fixed it.

On a 768 x 512 in-memory Bayer crop, the 352 x 224 region matched the full render
exactly. CPU export strips matched the stage walk at full and half size. Fit restored
the exact pixels on CPU and GPU. CPU demosaiced once. GPU A/B/A also restored every bit.
Profile changes reached resized and masked GPU exports. D750 SHA-256 before and after
F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665.

## Speed

Release kernel only, 1,048,576 synthetic pixels, dual map plus look, nine samples.
Set LX_DCP_KERNEL_MS=1 and LX_THREADS for cargo test --offline --release -p lx-pipe
--lib lanes_and_strips -- --nocapture. All three output hashes matched.

| Workers | Median ms | Range ms |
| ---: | ---: | ---: |
| 1 | 28.40 | 27.30-29.21 |
| 8 | 4.46 | 3.68-7.27 |
| 32 | 3.46 | 2.85-4.88 |

## Performance checklist

- [x] Targeted parity at unchanged tolerances. Same kernel hash at 1, 8 and 32 workers.
- [x] lx-vmath eight lanes versus scalar, including NaN and negative zero. Max 0.
- [x] Isolated release kernel assembly had 0 calls to __mm256_ and 78 gather instructions.
- [x] No new image allocation per frame, tile or band. GPU reuses calibration output.
- [x] Parallel bands or existing strips. See 1 and 32 worker times above.
- [x] No selection skips the kernel and GPU dispatch.
- [x] Point operation in both strip walks. No halo.
- [x] Profile changes invalidate the calibration stage. Tested switching back.
- [ ] Fit, region, CPU strips and GPU export paths tested on Bayer. See coverage below.
- [x] f32 GPU twin prewarmed with calibration, pooled image, no extra readback.
- [ ] No equal-work darktable timing or peak memory comparison. See below.

## Remaining checks and limits

- The small crop fits one sensor band. Multi-band seams, X-Trans, Loupe, rotation
  and geometry combinations still need the integrator's full route suite. The headless
  bench option compiled but was not run with an installed profile.
- This is a DNG operation with no matching shipped darktable stage. No direct DLL
  oracle or equal-work OpenCL timing was available. GPU timing and peak memory
  need the outside-sandbox run. No measured change to the performance guide proposed.
- The attachment runs on the enabled base channelmixerrgb instance. Histories
  disabling that instance bypass the look. The worker excludes raster and four-colour inputs.
- Windows rustc 1.100.1 exited 0xc0000005 on whole-crate single-unit assembly twice
  and on the initial release test build. The release kernel test built with
  RUST_MIN_STACK=33554432. The assembly check used rustc -O on kernel.rs with the
  release dependencies. The full focused route tests used the debug test build.
- No new Windows dependency. Metal remains untested on this Windows host.
- The existing LCP failure is outside this change. lcp.rs and its tests are untouched.
- cargo clean --offline removed the builds but reported Access is denied at
  D:\Dev-temp\luminexis\P8-10a\target\tmp\Intel. Final target size 28,652 bytes.

## Proposed STATUS row

| P8-10a | DCP camera colour | Native CPU and GPU, catalogue and saved edits. 80 focused tests passed. Full route and timing gates pending. |

## Proposed README text

Saved edits can use a matching imported DCP camera profile. Camera colour follows
white balance, and the selected tone mapper still controls contrast. If the profile
is missing or belongs to another camera, the photo opens with its default colour.
