# P5-33 result — GreyCard defringe

## Implemented

- `ports/lx-gc-defringe` ports GreyCard 0.14.1's Rec.2020/Oklab CPU operator,
  including its clamped Gaussian, ordered double-precision mean, deviation hue,
  purple and green window falloff, and weighted chroma replacement. The packed
  RGBA entry point retains alpha. [Source dossier](../ports/defringe.md) ·
  [Third-party credit](../THIRD_PARTY.md)
- Develop's Optics card provides purple and green amounts, hue centers and
  widths, plus a dropper. Center and width are in degrees on GreyCard's hue
  circle. Amounts default to zero. Edits use the existing catalogue and
  revision history and render at Fit, full-resolution zoom and export.
- Masks enables Defringe by default. Each layer uses its combined coverage
  in the native `MaskRender` transport. Negative amounts remove fringing
  with the two windows. Positive amounts restore pre-defringe color within
  the mask where a correction was applied. Existing masks keep their
  opacity, inversion and component composition.
- The GPU twin runs the weighted neighborhood on the GPU with exact CPU
  detection and inverse color conversion. The measured GPU route remains a
  headless `lx-pipe` entry point. Develop uses the CPU route.

## Verification

- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-gc-defringe`
  passed 19 unit tests. `tools/p533/check.py` built the separate GreyCard
  oracle from the main checkout's pinned
  `C:/Dev/LUMINEXIS/spikes/s5_greycard/src`. It compared RGB bit patterns
  at one and eight workers for nine fixtures and six corpus crops, for
  **30 distinct image/worker comparisons**. Both reference outputs matched
  across worker counts. All six RAW SHA-256 digests matched before and after.
  The rerun repeated the nine synthetic fixtures and added the three
  backlit scenes. [First run](/D:/Dev-temp/luminexis/P5-33/target/oracle.log) ·
  [Backlit run](/D:/Dev-temp/luminexis/P5-33/target/oracle-backlit.log)
- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --test defringe_twin -- --nocapture`
  passed four offscreen image cases on Vulkan and the compiled test passed
  the same four on DX12, both on RTX 4090. Maximum absolute
  channel error **4.7683716e-7** against **1e-5**, with exact alpha.
  [Vulkan log](/D:/Dev-temp/luminexis/P5-33/target/gpu.log) ·
  [DX12 log](/D:/Dev-temp/luminexis/P5-33/target/gpu-dx12.log)
- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app --no-fail-fast -- --test-threads=1`
  passed the new offscreen integration test for global amount and hue width,
  local removal and protection, undo/redo, catalogue persistence, and pixel
  changes in PNG export. The same test submitted 20 Fit drag callbacks
  and checked a single history node on release. The focused rerun after the
  final label layout passed the same checks.
  [Focused app test log](/D:/Dev-temp/luminexis/P5-33/target/panel-layout.log)
- The initial all-app command stopped at the 590-second command deadline.
  The catalogue reopen timing gate failed at 94.63 ms against its unchanged
  20 ms limit. The same binary passed that test standalone at 9.97 ms.
  The remaining integration binaries passed individually, including
  `masks_native_controls` at 209.75 seconds. Across the split runs and the
  timing retry, all **90 enabled app tests passed**, with 17 pre-existing
  ignores. App doc tests also completed (zero cases). All 153 corpus
  SHA-256 values matched before and after both passes. The final Optics
  and Masks label layout was verified with the focused test and screenshots.
  [Initial suite](/D:/Dev-temp/luminexis/P5-33/target/suite.log) ·
  [Continuation](/D:/Dev-temp/luminexis/P5-33/target/suite-remaining.log) ·
  [Timing retry](/D:/Dev-temp/luminexis/P5-33/target/storage-rerun.log)
- Review pairs are unscaled 448×300 crops, before on the left. Each crop
  was processed independently, so its frame-relative threshold is based on
  the crop. The Nikon Z 6II shows branches against sky (crop 2120, 30). The
  Sony FX2 shows a backlit fern (2820, 440). The Sony ZV-E10 II shows an
  ornament in front of a bright panel (1620, 2100).
  [Review files](/D:/Dev-temp/luminexis/P5-33/review)
- `cargo run --offline --manifest-path luminexis/Cargo.toml -p lx-app --example defringe_review -- <RAW> <review> 0.39 0.14`
  also captured Develop's actual 100% viewport before and after the edit on
  Nikon Z 6II. The second pair uses the Nikon D850 with center `0.69 0.18`.
  The example uses an offscreen GPU texture and checks the source hash
  around rendering. The Sony FX2 engine crops are valid, but the existing
  app runtime could not open that Sony RAW (`Unsupported photometric interpretation: 6`).
  [Nikon Z 6II offscreen log](/D:/Dev-temp/luminexis/P5-33/target/review-z62.log) ·
  [Nikon D850 offscreen log](/D:/Dev-temp/luminexis/P5-33/target/review-d850.log)

## Speed

| Workload | Path | Time | Measurement |
|---|---|---:|---|
| 1280×800 synthetic, 1 worker | GreyCard CPU / port CPU | 33.28 / 38.06 ms | Release, one sample each, first oracle run |
| 1280×800 synthetic, 8 workers | GreyCard CPU / port CPU | 9.55 / 10.88 ms | Release, one sample each, first oracle run |
| 1600×1000 synthetic | Port CPU / hybrid GPU | 92.27 / 82.38 ms | Debug, five warm samples, medians including upload/readback |
| 1600×1000 synthetic | Optimized port CPU / hybrid GPU | 111.11 / 181.33 ms | Vulkan, five warm samples under concurrent build and test load |
| Nikon Z 6II, export bounded by 1600×1000 | darktable legacy CPU | 21 ms | Shipped 5.6.2 CLI, module time, eight threads |
| Same export with OpenCL enabled | darktable legacy CPU | 30 ms | CLI used RTX 4090 for other stages and CPU for defringe |
| 1024×640 Fit, global amount with one local Defringe layer | Offscreen app | 470.01 / 653.39 / 839.77 ms | p50 / p95 / maximum across 20 callbacks through software paint, final debug build |

The legacy darktable stage and the GreyCard port use different algorithms,
inputs and control settings in these measurements. See [CPU trace](/D:/Dev-temp/luminexis/P5-33/target/dt-cpu.log)
and [OpenCL trace](/D:/Dev-temp/luminexis/P5-33/target/dt-opencl.log). The
shipped legacy defringe source has no `process_cl` entry point.

## Artifact storage

The redirected `D:\Dev-temp\luminexis\P5-33\target` totals
**12.25 GiB** (13,156,246,685 bytes), including reusable Cargo artifacts and
the verification logs. The ten review PNGs total 13.23 MiB. The oracle
runner removed its pixel dumps, and loose previews and most scratch files
and folders were removed. Windows PowerShell `Remove-Item` reported access
denied on `D:\Dev-temp\luminexis\P5-33\target\tmp\Intel`. Automatic
approval review rejected recursive cleanup and forced deletion of the
remaining read-only cached RAW copies under `review-data`, `suite-data`
and `suite-remaining-data`. No GUI windows were opened and the shared
bridge DLL was reused as staged.

## Remaining items

- **Speed gate.** The GPU twin currently uploads the CPU's prepared chroma
  and makes a synchronous readback. The measured route has no demonstrated
  end-to-end advantage against the best shipped darktable stage. Moving
  detection onto the GPU requires preserving strict threshold decisions and
  the Oklab hue boundaries. Full-frame GPU support also needs banding for
  frames larger than the device storage binding limit.
- **Fit responsiveness.** The combined global and local drag currently
  recomputes chroma deviation and the ordered neighborhood passes. The
  measured p95 is above interactive targets. Reusing the fixed detection
  data between amount changes and avoiding synchronous CPU/GPU copies
  are the remaining work on that path.
- **Native history wrapper.** Layer coverage uses the native per-instance
  raster transport, but the stages are registered at the packed checkpoint.
  The `History::add_masked_instance` registry only knows the shipped
  darktable defringe parameters. A separate native operation ID and
  registration model are needed to represent the GreyCard instance as a
  native history row.

## Proposed STATUS row

| P5-33 Defringe | GreyCard CPU port with bit-exact oracle, GPU neighborhood twin, Optics controls and combined-mask Defringe. Throughput and native history registration remain open. | [P5-33 result](tasks/P5-33-result.md) |

## Proposed README text

Develop's Optics card removes purple and green fringes with separate amount
and hue-window controls. Sample a fringe to move the nearest hue window.
In Masks, negative Defringe removes fringes and positive Defringe protects
colors from earlier corrections inside that layer's coverage.
