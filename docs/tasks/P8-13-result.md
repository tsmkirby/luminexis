# P8-13 result: Tone strip drag

**Closed.** Clicking and dragging a Tone strip band now changes that band, updates the photo, and undoes as one edit. The same pointer path works on the Colour strip, including at 2× DPI.

Worktree `C:\Dev\LUMINEXIS-strips`, branch `p813-strips`. Cargo used `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P8-13\target`, `--offline`, `CARGO_BUILD_JOBS=3`, and `LX_THREADS=6`. Rendering was offscreen. The shared `dtbridge.dll` was not rebuilt.

## Cause

The Tone strip bands were a Slint repeater over the live `tone-values` model. The first drag movement updates Exposure (or Blacks, Shadows, Highlights, Whites). `show_all` then writes a new `tone-values` model, Slint rebuilds every band `TouchArea`, and the pointer grab is lost.

A real up/down drag leaves the 50 px strip almost immediately. After the rebuild:

- further movement no longer reaches the original band;
- releasing outside the strip never commits;
- a second movement that stays on the strip is also ignored, because the replacement `TouchArea` is not pressed.

The Headless reproduction loaded the D750 NEF at 1920×1080 and sent real `PointerPressed` / `PointerMoved` / `PointerReleased` events. Before the fix, an 8 px move changed Exposure from 0 to 0.24, a further 4 px move that stayed on the strip left it at 0.24, and a release outside the strip left history at 1. Undo did nothing because the live preview had never been committed.

The other checks in the task were not the cause:

- The strip is enabled when `has-image` is true and no mask layer is selected. After a successful load both were true, and the five tone bands and six edges were present.
- The canvas pan / zoom / touch `TouchArea` sits on the photo stage, above the deck. It does not cover the strips.
- Tone drag has no press-and-hold threshold. Colour drag still locks direction after 5 px.
- Hit geometry is in logical pixels. The same drag passed at 2× DPI after the grab stayed alive.
- Native histogram plots were ready (`instruments-ready`). Empty histogram data was not why the bands failed: the bands existed, and a short drag that never left the strip could still apply the first movement.

The Colour strip already iterated a constant eight-value model, so its grab survived a drag that left the strip. It now uses the same stable label repeater as Tone.

## Fix

- `Ribbon` builds bands from the stable `labels` list and reads the live value by index. Updating `tone-values` no longer recreates the hit targets.
- The tone readout stays in the tree and is shown only when the band is non-zero, so the first non-zero value does not insert a new child beside the `TouchArea`.
- Each band keeps an explicit height equal to the plot, so the hit area is the full strip band.
- Drag tracking uses a ribbon-level `drag-live` flag. Escape still reverts. A `TouchArea` cancel commits the live edit instead of dropping it.
- `wire_shell` seeds five zero tone values and empty readouts so the bands exist before the first frame.

## Verification

```powershell
$env:CARGO_TARGET_DIR = 'D:\Dev-temp\luminexis\P8-13\target'
$env:CARGO_BUILD_JOBS = '3'
$env:LX_THREADS = '6'
$env:TMP = $env:TEMP = $env:TMPDIR = 'D:\Dev-temp\luminexis\P8-13\tmp'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test strips -- --nocapture --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
```

| Suite | Result |
| --- | --- |
| `strips` | 1 passed. Tone Exposure and Colour Blue luminance drags leave the strip, change the control and the frame hash, commit one history entry, and undo restores both. Repeated at 2× scale with a 3840×2160 physical window. Re-run after the suite: 1 passed in 15.36 s. |
| `lx-app` lib + bins + integration tests | **122 passed, 0 failed, 18 ignored.** Exit code 0. Includes `strips`, `zoom`, `colour_touch`, `photo`, and `pointer`. |

`panic_writes_a_local_crash_report` re-enters a child process that panics on purpose. That child exits non-zero after writing the report; the parent then passes.

The D750 corpus NEF SHA-256 after the runs is `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665`, matching the earlier recorded hash. No sidecar was written beside it. No numerical tolerance was changed. No test was deleted or skipped.

## Speed

This task is a pointer-path fix. No new render kernel was added. The strip test, including load, two 1× drags, two undos, a 2× resize, and two more drags, finished in 15.36 s on the RTX 4090.

| Workload | Time |
| --- | --- |
| Tone strip first drag movement, interactive Fit 1169×782 | 104.5 ms input-to-image |
| Colour strip first drag movement, interactive Fit 1169×782 | 875.2 ms input-to-image |
| Tone strip first drag movement at 2×, interactive 2339×1564 | 429.4 ms input-to-image |
| Colour strip first drag movement at 2×, interactive 2339×1564 | 4832.4 ms input-to-image |

## Remaining items

None for this bug. The trial portable folder was not rebuilt; the next package will pick up this change from the branch.

## Disk

Bulky outputs stayed under `D:\Dev-temp\luminexis\P8-13`. Isolated-test scratch under `target\test-tmp` was deleted after the suite. There is no `target/` folder on drive C in this worktree. Final `CARGO_TARGET_DIR` size is **6.17 GiB** (6,629,769,716 bytes).

## Proposed STATUS row

| P8-13 | Tone and colour strip drag | Done | Dragging a Tone strip band keeps the pointer grab, including after the pointer leaves the 50 px strip. Colour strip drag uses the same stable hit targets. Headless pointer tests cover both strips at 1× and 2× DPI. `lx-app` 122 passed, 18 ignored. |

## Proposed README text

Drag a band on the Tone strip under the photo to change Blacks, Shadows, Exposure, Highlights or Whites. The drag keeps working after the pointer leaves the strip, and Undo restores the previous tone. The Colour strip uses the same drag: up or down for luminance, sideways for hue.
