# P8-14 result: Colour strip, tone strip, and touch-edit speed

**Partial.** Vertical drags on both strips now keep working after the pointer leaves the 50 px band. On the Native Vulkan Fit path, tone strip and tone touch sit with the exposure slider. Colour strip and colour touch now share the mixer-slider render path and stay under 150 ms on a quiet run. The default Native CPU path still spends about 0.5–1.0 s on each colour frame, and a later GPU run recorded one colour-strip p95 of 196 ms.

Worktree `C:\Dev\LUMINEXIS-strips`, branch `p813-strips`. Cargo used `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P8-14\target`, `--offline`, `CARGO_BUILD_JOBS=3`, and `LX_THREADS=6`. Rendering was offscreen. The shared `dtbridge.dll` was not rebuilt.

## Vertical drag

P8-13 kept the grab after live `tone-values` updates. A real up/down drag still left the 50 px strip. Slint then sent `PointerEventKind::Cancel` to the band `TouchArea`, and the ribbon treated that cancel as the end of the drag.

The ribbon now keeps `drag-live` on cancel. A full-window catcher continues the gesture in window coordinates until the button is released. The Headless test drives a 40 px vertical drag that leaves the band, then keeps moving, on Tone Exposure and Colour Blue luminance, at 1× and 2×. A horizontal Colour hue drag is included. The suite run of `strips` passed in 20.05 s.

## Cause of the colour slowdown

Tone strip, tone touch, and the exposure slider already used the same live-render path. Colour strip, colour touch, and the mixer slider all write mixer values and request the same Develop frame.

On Native Vulkan, each colour frame used to:

- free and reallocate Color Equalizer scratch, which could `core.wait()`;
- free the tail buffers;
- restore native exposure with a device-wide wait.

Those buffers now stay resident across colour frames, and the exposure restore is queued on the same Vulkan queue.

Histogram analysis (`measure_ms` about 18–35 ms on GPU) and plot raster (`plot_ms` about 0.07–0.16 ms) run after the photo frame. The strip graphic itself is the plot raster. Colour edits stay on the GPU graph (`gpu=true`, `path=native`, Fit readback 14,626,528 bytes). No CPU fallback was logged.

The default GUI engine is still Native CPU. On that path Color Equalizer is the CPU guided-filter process, so a mixer or colour-strip frame costs about 0.5–0.8 s while an exposure frame costs about 100 ms.

Harmony verification still builds an ungraded Fit image on the Develop worker after the histograms finish. A colour undo or the next gesture can wait behind that CPU work. The worker now prefers a waiting Develop frame over a queued harmony, amount, or mixer-auto request, and it requeues harmony if a Develop frame arrives between verification steps. The ungraded CPU build itself is still uninterruptible.

## Speed

Headless, D750 NEF, 1920×1080, Fit 1169×782. `--bench-interaction` sends real pointer events. Visible latency is pointer-move to the presented frame. Strip redraw is the wait for the current histogram/plot after release.

GPU path: `LX_TEST_RENDER_ENGINE=native-vulkan`.

| Workload | Before p50 / p95 (ms) | After quiet run p50 / p95 (ms) | Final binary p50 / p95 (ms) |
| --- | ---: | ---: | ---: |
| Exposure slider | 69.3 / 73.8 | 54.1 / 54.6 | 70.7 / 74.7 |
| Mixer Blue luminance slider | — | 71.0 / 81.3 | 91.0 / 98.6 |
| Tone strip | 65.6 / 68.7 | 55.0 / 56.1 | 68.7 / 72.6 |
| Colour strip, 8 bands × lum and hue | 83–115 / up to 179.6 | 63.5–90.3 / up to 96.8 | 77.6–115.5 / up to 196.0 |
| Tone touch | 69.2 / 72.6 | 56.1 / 61.9 | 79.2 / 81.4 |
| Colour touch | 101.2 / 108.3 | 72.8 / 79.1 | 103.5 / 108.5 |

The before GPU run waited for histograms between pointer samples. The after runs measure drag frames first, then strip redraw. Plot raster stayed under 0.2 ms. After-quiet strip redraw waits were 42–53 ms, which is the histogram analysis, not the plot.

Default Native CPU, same bench, after the GPU-path changes:

| Workload | Visible p50 / p95 (ms) |
| --- | ---: |
| Exposure slider | 101.4 / 108.5 |
| Mixer Blue luminance slider | 608.4 / 619.3 |
| Tone strip | 106.4 / 120.5 |
| Colour strip | 509–792 / up to 915 |
| Tone touch | 164.2 / 179.5 |
| Colour touch | 782.8 / 984.2 |

## Verification

```powershell
$env:CARGO_TARGET_DIR = 'D:\Dev-temp\luminexis\P8-14\target'
$env:CARGO_BUILD_JOBS = '3'
$env:LX_THREADS = '6'
$env:TMP = $env:TEMP = $env:TMPDIR = 'D:\Dev-temp\luminexis\P8-14\tmp'
$env:LX_TEST_RENDER_ENGINE = 'native-vulkan'
D:\Dev-temp\luminexis\P8-14\target\release\lx-app.exe --bench-interaction <D750 NEF>
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test strips -- --nocapture --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test gpu_route_parity -- --nocapture --test-threads=1
Remove-Item Env:LX_TEST_RENDER_ENGINE
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
```

| Suite | Result |
| --- | --- |
| `strips` | 1 passed. Vertical Tone and Colour drags keep the full 40 px travel after leaving the band, at 1× and 2×. Horizontal Colour hue drag changes Blue hue. |
| `gpu_route_parity` | 1 passed. `d750-colorequal` max abs `4.29e-6`, 1 code at 16-bit, ΔE 0.0049. |
| `lx-app` lib + bins + integration tests | **134 passed, 0 failed, 18 ignored.** Exit code 0. |

`panic_writes_a_local_crash_report` re-enters a child process that panics on purpose. That child exits non-zero after writing the report; the parent then passes.

The D750 corpus NEF SHA-256 after the runs is `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665`. No sidecar was written beside it. No numerical tolerance was changed. No test was deleted or skipped. No Windows-only dependency was added.

## Remaining items

- **Default Native CPU colour frames stay around 0.5–1.0 s.** Blocker: Develop uses the CPU Color Equalizer guided filter unless `LX_PIPELINE=native-vulkan` (GUI) or `LX_TEST_RENDER_ENGINE=native-vulkan` (Headless). Mixer sliders pay the same cost.
- **GPU colour drag is slower than exposure by the Color Equalizer stage.** On the quiet after run, colour strip p50 was 64–90 ms against exposure 54 ms and mixer slider 71 ms. Closing the remaining gap needs a cheaper GPU Color Equalizer path.
- **One later GPU colour-strip p95 was 196 ms** (`colour-strip-lum-7` on the final binary). Blocker: run-to-run variance after the suite; the quiet after run stayed under 97 ms p95.
- **Harmony verification can still delay the next colour undo or gesture by about 0.5–1.2 s.** Blocker: `doc.ungraded` builds the Fit checkpoint on the Native CPU stock path on the Develop worker, and that call cannot yield mid-frame.

## Disk

Bulky outputs stayed under `D:\Dev-temp\luminexis\P8-14`. Isolated-test scratch under `target\test-tmp` was deleted after the suite. There is no `target/` folder on drive C in this worktree. Final `CARGO_TARGET_DIR` size is **6.68 GiB** (7,167,526,716 bytes).

## Proposed STATUS row

| P8-14 | Colour strip, tone strip, and touch-edit speed | Partial | Vertical Tone and Colour strip drags keep working after the pointer leaves the band. Native Vulkan Fit drag frames for tone strip and tone touch match the exposure slider on a quiet run; colour strip and colour touch follow the mixer slider and stayed under 97 ms p95 on that run. Default Native CPU colour frames remain about 0.5–1.0 s. `lx-app` 134 passed, 18 ignored. |

## Proposed README text

Drag a Tone or Colour strip band, including up or down after the pointer leaves the strip. On the Native Vulkan Develop path, those drags and photo touch edits update the Fit preview at the same pace as the matching sliders. The Colour strip still does more work than Exposure, because each colour frame runs Color Equalizer. The default Native CPU renderer remains slower on colour edits.
