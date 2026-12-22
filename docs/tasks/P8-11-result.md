# P8-11 result

**Closed for the four owner-reported trial bugs.** With a photo selected in the Library, the Develop tab, F2, and the Workspace menu now open that photo in Develop. Double-clicking a Library tile opens it. A failed load no longer leaves Develop stuck on “still loading”. A 1×1 first-start canvas no longer reports “Fit bounds leave no pixels”, and the photo renders once the canvas is sized.

Worktree `C:\Dev\LUMINEXIS-trialfix`, branch `p811-trial-fixes`. Cargo used `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P8-11\target`, `--offline`, `CARGO_BUILD_JOBS=4`, and `LX_THREADS=6`. Rendering was offscreen. The shared `dtbridge.dll` was not rebuilt. No Windows-only code or dependency was added.

## Root causes

1. **Develop tab / F2 / menu only switched workspace.** `LibraryState.develop`, F2, and `Workspace(1)` called `toggle_library()`, which flips `library-mode` and does not load the selection. Enter, the Library Develop button, and double-click already used `on_open_photo`.
2. **Double-click never reached Develop.** Two Library behaviours broke it:
   - The first click’s `select-modified` rebuilt the tile model with a new `VecModel`, which recreated every tile `TouchArea`. Slint then never delivered `double-clicked`.
   - `select_modified` also called `frame_selection()`, which recentres Time River / Grid on the clicked photo, so the second click landed on a moved tile.
   All Library layouts (Time River, Color Constellation, Decision Lanes, Grid, burst decks) share the same tile repeater, so they all had the same gap.
3. **A failed load could leave `shell.loading()` set.** `LoadFailed` already called `cancel_photo_load`. `RenderFailed` and `Failed` during a pending load, and a closed worker channel on `Req::Load`, did not. `on_open_photo` then returned early with “Develop is still loading a photo”.
4. **1×1 Fit.** Main already maps a canvas smaller than 32 px to the default Fit (`worker.rs` `fit_bounds`). This task adds the offscreen 1×1 start test and keeps that path green.

## Fix

- `controller/library.rs`: one method, `open_selected_photo`, used by the Develop tab, the Library Develop button, Enter, double-click, the Workspace menu, and F2. If the selected photo is already loaded, it only switches. Several selected photos open the primary/focused one and keep the selection as the filmstrip roll, same as the previous open path.
- Pointer selection updates the existing tile model in place and does not recentre the view, so the tile stays under the cursor. A second unmodified click on the same tile within 500 ms opens Develop even if Slint’s `double-clicked` is missed.
- Every load failure clears the loading state. Re-opening the photo that is already loading just switches to Develop.
- `Headless::new_at` is public so the 1×1 start can be driven offscreen.
- `tests/p811_trial.rs`: Develop tab opens the selection; synthesised tile double-click opens; a missing file fails then a later open works; 1×1 start has no Fit bounds error and renders after resize.

## Verification

```powershell
$env:CARGO_TARGET_DIR = 'D:\Dev-temp\luminexis\P8-11\target'
$env:CARGO_BUILD_JOBS = '4'
$env:LX_THREADS = '6'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test p811_trial -- --test-threads=1
# 4 passed
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
# 137 passed, 0 failed, 18 ignored
```

`panic_writes_a_local_crash_report` re-enters a child that panics on purpose. That child exits non-zero after writing the report; the parent then passes. The suite total counts the parent.

P8-11 tests, offscreen Headless:

| Test | Result |
| --- | --- |
| Develop tab opens the selected Library photo | loaded, left Library |
| Tile double-click (two pointer press/release pairs) | opened Develop |
| Missing-file load, then open the corpus NEF | later open succeeded |
| Start at 1×1, then resize to 1920×1080 | no Fit bounds error; frame larger than 32 px |

Original SHA-256, unchanged after every run that read it:

| File | SHA-256 |
| --- | --- |
| `Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF` | `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665` |

Each P8-11 test also compared `lx_library::hash_file` before and after.

## Speed

This task did not change the Develop pipeline. No speed table.

## Perceptual parity

No pixel comparison. The work is Library/Develop navigation and load-state recovery.

## Remaining items

None for the four reported bugs.

## Disk

Generated outputs stayed under `D:\Dev-temp\luminexis\P8-11`. Test scratch under `target/test-tmp` and the workspace GCC temp folder were deleted. Final sizes: `D:\Dev-temp\luminexis\P8-11\target` **6,635,573,394 bytes (6.18 GB)**; task directory **6,635,580,201 bytes (6.18 GB)**.

## Proposed STATUS row

| P8-11 | Trial Library → Develop | With a photo selected, the Develop tab, F2, and the Workspace menu open that photo. Double-clicking a Library tile opens it. A failed load no longer blocks the next open. A 1×1 first-start canvas Fits and then renders at the real size. `lx-app` 137 passed. [P8-11](tasks/P8-11-result.md) |

## Proposed README text

In the Library, select a photo and click Develop, press F2, or double-click the tile to open it for editing. If that photo is already open, Develop simply comes to the front.
