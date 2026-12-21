# P7-05 Native pipeline, part 3

**Partial.** The offscreen native CPU route returns exact packed stock
and reset Fit and full frames for the four Bayer smoke inputs. The
production Develop and Export routes use the bridge. Packed parity at
the full demosaic and exposure boundaries, the edited renders, Export,
Mixer Auto editor wiring, and performance qualification remain open.

## What is done

- Resolved the fourth lane in the shipped RCD path. Its interior writes
  +0. On a direct full render the outer three-pixel PPG ring leaves lane 4
  as it found it in the destination allocation. A finite sentinel survived
  at all **235,620** full stock border pixels, with **zero** survivors
  elsewhere. In all **20** unseeded full smoke captures, nonzero fourth
  words were confined to that ring. The **four** executed stock Fit
  demosaic calls returned zero fourth words.
- Exposure reads and writes that lane. Changing the sentinel changed
  packed exposure on **4/4** full stock frames. Packed colorin and every
  later stock module output matched the unseeded trace. The native
  buffer starts initialized. All comparisons retain the packed gate,
  with RGB and the exact downstream recovery reported separately.
- Fixed the Canon and Leica Fit RGB residual in the shared CPU resampler
  using the shipped reciprocal and tap-count instruction sequence.
  RCD at the unscaled Fit extent already matched **4/4**.
- Committed exposure, camera matrix colorin, Lab-to-working conversion,
  camera adaptation, Sigmoid, unity finalscale on full, working-to-Lab
  conversion and relative-colorimetric linear Rec.2020 colorout from the
  supported Bayer history. Canon CR3 import now reads Auto Lighting
  Optimizer in CMT3. The smoke file's +0.50 EV highlight compensation
  restored its expected exposure and colorin output.
- The offscreen app probe can return supported native frames and report
  native errors for active stages outside the current route. It uses
  the same semantic replay on both backends.
- The shipped stock order captured for these inputs is rawprepare,
  temperature, highlights, demosaic, exposure, colorin, channelmixerrgb,
  sigmoid, finalscale on full, then colorout. The edited reference also
  executes toneequal, colorequal, colorbalancergb, shadhi and AgX.
  Lens, nonidentity flip, crop and gamma did not execute in this smoke trace.

The source trace and instruction-level reasoning are in
[the native pipeline dossier](../ports/native-pipeline.md#bayer-demosaic-resampling-and-exposure).

## Verification

- The isolated lane trace reproduced all **40/40** saved one-worker
  returned frame BLAKE3 digests and dimensions. The canonical corpus from
  part 2 contains **20 Fit and 20 full** sample files and stock digests for
  **95** decodable inputs plus **11** paired no-buffer outcomes.
- Native workers 1 and 8 produced byte-identical diagnostic TSVs, with
  **112** records each. Compared with the canonical one-worker darktable
  traces, each run matched all **8/8** at rawprepare, temperature,
  highlights, colorin, Lab-to-working conversion, channelmixerrgb,
  sigmoid, working-to-Lab conversion, colorout and the saved returned
  frame. Full finalscale matched **4/4**. Demosaic and exposure each
  matched packed **4/8**, all Fit. The supplementary RGB digests at both
  stages matched **8/8**. The two packed stage gates leave the complete
  stage check at exit code 1.
- Finalscale's existing **29** tests passed, including the full-resolution
  timing test and thread-invariance suite. The expanded pixel gate passed
  **7/7**, including a regression for Canon Fit column 1003 whose
  previous tap extent differed. Colorin passed **13/13** tests. The
  offscreen pipe unit suite passed **29/29**, including its explicit GPU
  checks. Both existing Mixer Auto release tests passed.
- The app probe matched the strict one-worker CPU reference on all
  **16/16** cold and repeated stock frames at each native worker count,
  including the full returned buffer and dimensions. All **20/20**
  history snapshots matched as well. The raw one-versus-eight bridge
  comparison differed on 12/16 frame records because it uses the
  unmodified parallel highlights reduction.
- The edited probe matched **16/40** saved frames at each worker count,
  comprising **8/8** stock and **8/8** reset. Both runs produced the same
  **24** errors, `unsupported pre-colorin stage toneequal`, for tone,
  mixer and AgX. The native-only probes ran with an absent runtime path.
- The reference, stage, timing and edit captures verified **24**
  matching before-and-after source SHA-256 snapshot pairs. The staged
  oracle matches the S4 library SHA-256
  `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`.
  The shared bridge SHA-256 is
  `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`.
  No command reached the ten-minute cutoff.

### Reproduction

Use fresh capture names when rerunning a directory-producing command.

```powershell
$py = 'C:/msys64/ucrt64/bin/python.exe'
$env:CARGO_BUILD_JOBS = '4'
$env:QT_QPA_PLATFORM = 'offscreen'
$o = 'target/p705/oracle'
$b = 'target/p705/build'
$smoke = 'bench/work/corpus'
$opts = @('lx-op-demosaic-rcd','lx-op-finalscale','lx-op-colorin','lx-op-colorout',
          'lx-op-exposure','lx-op-channelmixerrgb','lx-op-sigmoid','sha2') |
  ForEach-Object { '--config'; "profile.dev.package.$_.opt-level=3" }
cargo build --offline --locked --manifest-path luminexis/Cargo.toml --target-dir $b @opts -p lx-app
cargo build --offline --locked --manifest-path luminexis/Cargo.toml --target-dir $b @opts -p lx-pipe --example native_raw_prefix
& $py -B tools/p705_oracle.py --runtime-name runtime-part3 build
& $py -B tools/p705_oracle.py --runtime-name runtime-part3 capture part3-lanes 1 $smoke --trace --detail --split-demosaic --jobs 2
& $py -B tools/p705_oracle.py --runtime-name runtime-part3 capture part3-seed 1 $smoke --trace --detail --seed-demosaic --stock --jobs 2
& $py -B tools/p705_oracle.py --runtime-name runtime-part3 capture part3-exposure 1 $smoke --trace --detail --stock --jobs 2
& $py -B tools/p705_oracle.py native-prefix part3-output-1 1 $smoke
& $py -B tools/p705_oracle.py native-prefix part3-output-8 8 $smoke
& $py -B tools/p705_oracle.py check-prefix "$o/part3-lanes" "$o/part3-output-1" --saved-frames "$o/smoke-1"
& $py -B tools/p705_oracle.py check-prefix "$o/part3-lanes" "$o/part3-output-8" --saved-frames "$o/smoke-1"
& $py -B tools/p705_oracle.py check-prefix "$o/part3-exposure" "$o/part3-output-8" --saved-frames "$o/smoke-1"
& C:/msys64/ucrt64/bin/objdump.exe -d --start-address=0x1fd675bd0 --stop-address=0x1fd675ccb C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/bin/libdarktable.dll
& $py -B tools/p705_probe.py "$b/debug/lx-app.exe" "$o/runtime-part3" "$o/part3-warm" $smoke --warm-frames
& $py -B tools/p705_oracle.py --runtime-name runtime-part3 capture part3-warm-opencl-8 8 $smoke --warm --opencl
cargo test --offline --locked --manifest-path ports/lx-op-finalscale/Cargo.toml --target-dir $b
cargo test --offline --locked --manifest-path ports/lx-op-finalscale/Cargo.toml --target-dir $b --test gate3
cargo test --offline --locked --manifest-path ports/lx-op-colorin/Cargo.toml --target-dir $b
cargo test --offline --locked --manifest-path luminexis/Cargo.toml --target-dir $b -p lx-pipe --lib -- --include-ignored --test-threads=1
cargo test --offline --locked --manifest-path luminexis/Cargo.toml --target-dir $b -p lx-app --lib mixer_auto::tests -- --test-threads=1
```

The edited native captures use the same app probe and compare to the
saved one-thread BLAKE3 records by source, edit and size.

```powershell
@'
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import sys
sys.path.insert(0, "tools")
from p705_probe import capture
photos = sorted(Path("bench/work/corpus").resolve().iterdir())
root = Path("target/p705/oracle").resolve()
app = Path("target/p705/build/debug/lx-app.exe").resolve()
with ThreadPoolExecutor(max_workers=2) as pool:
    jobs = [pool.submit(capture, app, root / "part3-edits", root / "unused-native-runtime",
                        photos, "native", workers, "all") for workers in (1, 8)]
    for job in jobs:
        job.result()
'@ | & $py -B -
```

## Speed

Medians in milliseconds across four stock photos. The timer starts after
source load and excludes frame hashing and file writes. Each repeat uses
the same source, history and size. The bridge keeps its Fit cache and
reconstructs the full pipe. The native diagnostic recomputes both sizes.
The Rust binary uses the selectively optimized development profile in the
reproduction commands. The OpenCL run recorded 84/84 successful device
events on the RTX 4090 for each photo. Native eight-worker first renders
took 3.07× the OpenCL Fit time and 8.17× the OpenCL full time.

| Path | Workers | First Fit, 1600 × 1600 | First full | Repeated Fit | Repeated full |
| --- | ---: | ---: | ---: | ---: | ---: |
| Darktable CPU | 1 | 1,516.469 | 4,780.456 | 19.178 | 4,729.849 |
| Darktable CPU | 8 | 502.985 | 1,319.721 | 17.683 | 1,270.299 |
| Darktable OpenCL | 8 | 482.771 | 674.986 | 16.028 | 655.262 |
| Native CPU | 1 | 5,529.723 | 10,523.177 | 5,655.031 | 10,678.246 |
| Native CPU | 8 | 1,480.851 | 5,517.642 | 1,458.562 | 5,371.723 |

## Remaining items and blockers

- **Packed full-stage parity.** The shipped output ring has no initialized
  value to reproduce. Agreement is needed on how to qualify the packed
  boundary while exposure still consumes all four words and colorin is the
  first proven downstream normalization point. A comparison limited to
  RGB would lose the observed exposure difference.
- **Semantic edits and full corpus.** The stock route rejects enabled
  toneequal before colorin. Its native kernel still needs a committed
  pipeline radius and the input from the exposure boundary. The graph
  also lacks dispatch for colorequal, colorbalancergb, shadhi and alternate
  tone mappers. General ROI and profile propagation must cover lens,
  rotation, crop, masks, X-Trans, non-Bayer input, embedded ICCs and
  GainMaps. The broader corpus needs native render and no-buffer outcome
  coverage.
- **Export.** No encoded pairs were compared and both production bridge
  calls remain. Native RAW import already retains the part 2 export-local
  Pentax/Fujifilm override. The exporter needs export-local exposure,
  size and upscale handling, finalscale before colorout and the encoder
  handoff for the existing 630-pair gate.
- **Mixer Auto.** The editor release still needs a worker-owned native
  session that exposes the committed pre-colorequal buffer, preserves
  manual overrides and rejects stale document revisions.
- **Speed and promotion.** The full gate requires paired cold and warm
  timings, a qualified native GPU route and parity under the edit and
  geometry matrix. The stock diagnostic has no graph cache.

## Proposed STATUS row

| P7-05 | Native pipeline, preview and full render | Partial | The native CPU probe matches all 16 stock and reset Bayer Fit and full frames at one and eight workers. Darktable leaves the full demosaic border's fourth lane unwritten and exposure reads it. Develop and Export use the bridge while stage, edit, export and speed gates remain open. |

## Proposed README text

The offscreen `lx-app --pipeline-probe` command can render stock Bayer
photos through the native CPU path in linear Rec.2020. Set
`LX_PIPELINE=native` and `LX_PIPELINE_PROBE_FRAMES=stock` to capture Fit
and full frames. Develop and Export use the darktable bridge.
