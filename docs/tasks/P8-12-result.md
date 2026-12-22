# P8-12 result

**Closed.** Library, Develop, Color, Export, Print and Slideshow now share one `WorkspaceTabs` bar. Each workspace tab sits at the same x and width, with the same logo, type, colours and header background. Only the active tab highlight moves.

Worktree `C:\Dev\LUMINEXIS-tabbar`, branch `p812-tab-bar`. Cargo used `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P8-12\target`, `--offline`, `CARGO_BUILD_JOBS=3`, and `LX_THREADS=6`. Rendering was offscreen. The shared `dtbridge.dll` was not rebuilt.

## Cause

Develop drew `Tab` widgets after the LUMINEXIS logo. Library drew a separate `LibraryButton` row with key labels, different padding and a different header fill (`#15181d`). Color, Export, Print and Map used `Pill`s, with missing tabs and different header heights. Slideshow had no workspace tabs.

## Fix

- Added `WorkspaceTabs` in `ui/widgets.slint`: logo, then Library, Develop, Color, Export, Map (only when `MapState.available`), Print, Slideshow.
- Used that component in every workspace header, including Map and the Slideshow setup screen. Slideshow playback stays full-screen.
- Unified header height to 48 px and background to `Tokens.bg-bar`.
- Kept the existing click callbacks: Library toggle, `LibraryState.develop()`, Color/Export/Print/Slideshow open, and the Color/Export/Print/Map close paths.
- Tabs are keyboard-focusable (Return/Space) and expose `accessible-role: button`. The F2 hint is a tooltip on Library.
- Added `tests/workspace_tabs.rs`, which records each tab's x/width in the six workspaces and writes header crops to `D:\Dev-temp\luminexis\P8-12\review\`.

No Windows-only code or dependency was added.

## Verification

```powershell
$env:CARGO_TARGET_DIR = 'D:\Dev-temp\luminexis\P8-12\target'
$env:CARGO_BUILD_JOBS = '3'
$env:LX_THREADS = '6'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
# 134 passed, 0 failed, 18 ignored
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test workspace_tabs -- --nocapture --test-threads=1
# 1 passed
```

`panic_writes_a_local_crash_report` re-enters a child that panics on purpose. That child exits non-zero after writing the report; the parent then passes. The suite total counts the parent.

Offscreen tab geometry at 1920×1080, identical in Develop, Library, Color, Export, Print and Slideshow:

| Tab | x | width |
| --- | ---: | ---: |
| Library | 140 | 66 |
| Develop | 218 | 74 |
| Color | 304 | 57 |
| Export | 373 | 65 |
| Print | 450 | 53 |
| Slideshow | 515 | 85 |

Header screenshots: `D:\Dev-temp\luminexis\P8-12\review\{develop,library,color,export,print,slideshow}.png`.

`color_workspace_analysis_reference_and_shoot` still opens Color by clicking the Develop Color tab. `library` still enters Library by clicking the Develop Library tab. `first_test_build` still finds the Color label and does not find Map in the default build.

## Speed

This task is UI layout only. No pipeline speed measurement applies.

| Path | Result |
| --- | --- |
| Native / GPU / darktable Fit | not measured |

## Remaining

None for this bounded UI bug.

Target directory after deleting the debug tree and test scratch: **6.64 GB**.

## Proposed STATUS row

| P8-12 | Workspace tab bar | Done. Library, Develop, Color, Export, Print and Slideshow share one tab row; tab positions match in every workspace. |

## Proposed README text

The workspace tabs (Library, Develop, Color, Export, Print, Slideshow, and Map when it is available) stay in the same place in every workspace. Switching workspace only moves the highlight.
