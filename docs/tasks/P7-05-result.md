# P7-05 Native pipeline, part 2

**Partial.** The single-thread darktable reference and the 40-frame
thread-difference attribution are complete. The new CPU path reaches an
offscreen Bayer camera-RGB checkpoint. Develop and Export keep the bridge
as their production default while the end-to-end gates are open.

## Reference and attribution

- The four-photo matrix produced **20 Fit and 20 full** canonical float32
  RGBA frames under `target/p705/oracle/smoke-1`. The files total
  7,970,081,600 bytes. Each per-source manifest records dimensions, edit case,
  the returned frame's BLAKE3 and the saved bytes' SHA-256.
  A separate readback verified the byte length and SHA-256 of all 40 files.
- With `OMP_NUM_THREADS=1`, `OMP_THREAD_LIMIT=1`, `OMP_DYNAMIC=FALSE` and
  `--threads 1`, the shipped CPU pipe reproduced **40/40** hashes in a
  separate instrumented run. Explicit one-versus-eight workers differed on
  **36/40** frames at identical dimensions. The earlier 30/40 result used
  environment limits with darktable's internal count still at its default.
- In the eight-worker pipe, serial highlights restored 12 frames and serial
  shadows/highlights restored another 22. Serial Color Equalizer parameter
  commit restored the last two Leica Fit frames. The combined diagnostic
  reproduced **40/40** canonical final hashes. The per-photo, edit and size
  attribution, along with the relevant source paths, is in
  [the native pipeline dossier](../ports/native-pipeline.md#attribution-for-the-40-smoke-frames).
- The one-worker stock corpus run recorded **95 Fit and 95 full** digests,
  with **11 Fit and 11 full** no-buffer results. All **106** source hashes
  matched before and after their captures. The 40 smoke reference frames
  are stored as sample bytes. The larger stock run retains digests.
- The diagnostic linked the shipped S4 `libdarktable.dll` with SHA-256
  `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`.
  All shim outputs, temporary compiler files, configuration and caches
  stayed under `target/p705`. The shared bridge still hashes to
  `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`.

## Phase results

1. **Native Fit — 0/475 end-to-end frames qualified.** The new CPU source
   stages read effective history in pipe order and commit rawprepare,
   temperature and stock Bayer inpaint opposed. At Bayer RCD, Fit
   inverse-scales the requested ROI in float32 and resamples the demosaiced
   camera RGB with the export interpolator.
2. **Native full — 0/475 end-to-end frames qualified.** The same source
   stages feed the unit-scale Bayer RCD checkpoint. The 475 planned
   comparisons per size use 95 decodable photos and the five existing
   history cases. Geometry, profile, mapper and Mixer Auto extensions to
   that edit matrix remain open.
3. **Native Export — 0/630 encoded pairs compared and 0/2 bridge call sites
   replaced.** Native RAW import retains the export-local Pentax/Fujifilm
   maker-note override. It matched **4/4** against the isolated export
   helper using the same supplied import bias. Exposure commit and high-quality
   finalscale-before-colorout still need a native export route. The
   existing P6-07 targets remain 87/90 exact for each float TIFF size,
   88/90 for TIFF16 and PNG16, and 89/90 for TIFF8 and PNG8. The JPEG
   baseline is 0/90 exact with a maximum difference of 14 codes.
4. **Mixer Auto editor release — 0/1 event path wired.** The existing
   native pre-mixer checkpoint and release API still require a committed
   editor-owned native Fit session and revision routing. Both existing
   release API tests passed, including stale-ticket rejection.
5. **Speed — 0 completed native/bridge Fit or full pairs.** The bridge
   reference timings below include an offscreen OpenCL run on the RTX 4090.

### Native stage verification

The strict opposed path uses the shipped reduction bounds and accumulator
grouping, and calls the same Windows UCRT `cbrtf`. Existing users of the
fixed-band entry point retain their behavior. The Rust exact path initially
matched only the unclipped Canon at highlights. Replaying the Windows
cube root, skipping the last coarse mask row and column, and implementing
the shipped scalar `(sample + sum) - reference` restored the three
clipped photos at the full-size highlights stage.

At each Rust worker setting, the stock Bayer smoke checks matched all four
photos at rawprepare and temperature, and **8/8** at highlights across Fit
and full. At the demosaic output, both Nikon Fit frames matched all four
lanes (**2/4** Fit, **0/4** full). Comparing just the three RGB lanes gave
**2/4** Fit and **4/4** full. The Canon and Leica Fit RGB outputs still
differ with identical highlights input and dimensions. All four full
camera-RGB frames have a fourth-lane residual. These are stage checks
against the strict one-worker reference. All **32 native digest records**
were identical at one and eight workers. The prefix check exits 1 because
the demosaic comparisons retain their exact gates.

The offline regression runs passed 33 highlights tests, 54 RawSpeed unit
tests, 29 pipe unit tests including the two opt-in GPU checks, and two
Mixer Auto tests. No command reached the ten-minute limit.

### Commands

All commands run from the worktree. The oracle runner hashes each source
before and after reading, and gives each capture a private runtime data
directory. Its bridge timeout is 590 seconds per input.

```powershell
$py = 'C:/msys64/ucrt64/bin/python.exe'
$oracle = 'target/p705/oracle'
$smoke = 'bench/work/corpus'
$rawspeed = 'C:/Dev/LUMINEXIS_data/corpus/rawspeed'
$libraw = 'C:/Dev/LUMINEXIS_data/corpus/libraw'
$env:CARGO_BUILD_JOBS = '4'
cargo build --offline --locked --manifest-path luminexis/Cargo.toml --target-dir target/p705/build -p lx-app
& $py -B tools/p705_oracle.py build
& $py -B tools/p705_oracle.py capture smoke-1 1 $smoke --save --jobs 4
& $py -B tools/p705_oracle.py capture trace-1 1 $smoke --trace --jobs 2
& $py -B tools/p705_oracle.py capture trace-8 8 $smoke --trace --jobs 2
& $py -B tools/p705_oracle.py capture corpus-stock-1 1 $smoke $rawspeed $libraw --stock --jobs 3
& $py -B tools/p705_oracle.py --runtime-name runtime-isolation build
& $py -B tools/p705_oracle.py --runtime-name runtime-isolation capture serial-three-8 8 $smoke --serial-module highlights,shadhi,colorequal --jobs 3
& $py -B tools/p705_oracle.py --runtime-name runtime-isolation capture demosaic-detail-1 1 $smoke --detail --stock --jobs 2
& $py -B tools/p705_oracle.py --runtime-name runtime-isolation capture timing-cpu-1 1 $smoke --stock
& $py -B tools/p705_oracle.py --runtime-name runtime-isolation capture timing-cpu-8 8 $smoke --stock
& $py -B tools/p705_oracle.py --runtime-name runtime-isolation capture timing-opencl-8 8 $smoke --stock --opencl
cargo build --offline --locked --manifest-path luminexis/Cargo.toml --target-dir target/p705/build --config 'profile.dev.package.lx-op-demosaic-rcd.opt-level=3' -p lx-pipe --example native_raw_prefix
& $py -B tools/p705_oracle.py native-prefix native-final-1 1 $smoke
& $py -B tools/p705_oracle.py native-prefix native-final-8 8 $smoke
& $py -B tools/p705_oracle.py check-prefix "$oracle/trace-1" "$oracle/native-final-1"
& $py -B tools/p705_oracle.py check-prefix "$oracle/trace-1" "$oracle/native-final-8"
& $py -B tools/p705_oracle.py check-prefix "$oracle/demosaic-detail-1" "$oracle/native-final-1"
& $py -B tools/p705_oracle.py check-prefix "$oracle/demosaic-detail-1" "$oracle/native-final-8"
$biasInputs = @(Get-ChildItem "$rawspeed/pentax" -Filter '*K-5_II_s*'
               Get-ChildItem "$rawspeed/fujifilm" -Include '*X100T*','*FinePix_X100_*','*X-T4*' -File -Recurse)
& $py -B tools/p705_oracle.py --runtime-name runtime-isolation native-prefix bias-1 1 --bias-only @($biasInputs.FullName)
cargo test --offline --locked --manifest-path ports/lx-op-highlights/Cargo.toml --target-dir target/p705/highlights-tests
cargo test --offline --locked --manifest-path ports/lx-rawspeed/Cargo.toml --target-dir target/p705/rawspeed-tests --lib
cargo test --offline --locked --manifest-path luminexis/Cargo.toml --target-dir target/p705/build -p lx-pipe --lib -- --include-ignored --test-threads=1
cargo test --offline --locked --manifest-path luminexis/Cargo.toml --target-dir target/p705/build -p lx-app --lib mixer_auto::tests -- --test-threads=1
```

## Speed

Medians in milliseconds across the four stock photos. These are the first
Fit and full renders in an offscreen process after load. The timer covers
the app's bridge render call and float-buffer return. Output hashing, file
writing and process startup are outside it. The OpenCL logs record
56 successful device events per photo on the RTX 4090. The current
native checkpoint has no complete Develop frame to time. Warm-frame
and native GPU measurements remain open.

| Path | Workers | Fit, 1600 × 1600 bounds | Full |
| --- | ---: | ---: | ---: |
| Darktable CPU via bridge | 1 | 1,590.874 | 4,465.070 |
| Darktable CPU via bridge | 8 | 491.325 | 1,185.803 |
| Darktable OpenCL via diagnostic bridge | 8 | 530.079 | 662.924 |
| Native Develop | 1 / 8 | Pending | Pending |

## Remaining items and blockers

- **Fit and full Develop.** Finish the camera-RGB parity checks, then route
  the remaining enabled operations through native exposure, colorin,
  working-space conversion, CAT, tone and output profile commit. The
  first Fit checkpoint differences occur in RCD or its resampler at the
  Canon and Leica Fit mosaic extents. The full checkpoint needs the
  shipped fourth-lane behavior traced through demosaic and colorout. The
  current CPU checkpoint has origin-aligned Bayer geometry only. X-Trans,
  raster input, GainMaps, lens, rotation, crop, masks and arbitrary ROI
  propagation still need coverage.
- **Corpus and edited frames.** Run the native one/eight-worker gate on
  every decodable input once the end-to-end graph can return float frames.
  Complete the broader semantic-edit reference matrix, including the
  mapper, profile, geometry and Mixer Auto variants. Preserve matched
  no-buffer outcomes separately.
- **Export.** Pass the export-local bias to exposure commit, implement
  the graph's high-quality sizing and colorout ordering, replace both
  bridge calls and run the existing encoded comparison on that route.
- **Mixer Auto.** Wire the editor release to the committed native pre-mixer
  frame once the worker can own that session. Cover document switches,
  rapid edits and stale-ticket rejection in the editor path.
- **Speed and promotion.** Measure paired cold/warm Fit and full with the
  complete native graph, then compare against the fastest bridge CPU or
  OpenCL route for each workload. Keep the production bridge default until
  all parity, export, editor and timing gates pass.

## Proposed STATUS row

| P7-05 | Native pipeline, preview and full render | Partial | The shipped single-thread darktable oracle has 40 saved smoke frames and stock digests for 95 decodable inputs. Native processing reaches an offscreen Bayer camera-RGB checkpoint. Develop and Export use the bridge while full-frame gates remain open. |

## Proposed README text

An offscreen diagnostic exercises native RAW import, semantic history and
the Bayer processing stages through camera RGB. Develop and Export use the
darktable bridge while native frame parity and performance are verified.
