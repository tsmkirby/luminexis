# P6-09 ? System menu bar

## Result

LUMINEXIS has File, Edit, Library, Develop, Photo, Settings, Tools, View, Window and Help menus. The native and in-window presentations share the command registry, availability rules and dispatch. Ctrl+K accepts menu labels in Library, Develop and Export.

The in-window menu opens on release of a standalone Alt tap. Window-level input tracking cancels the tap on a key chord, pointer button, touch or focus loss, including input handled by a focused slider. Arrow keys navigate the open menu, Enter activates the highlighted command, and mnemonics select their matching commands. Escape closes the menu. Colour touch and sliders retain the current Alt modifier behavior.

The in-window bar takes 32 px of vertical space. The 1920 ? 1080 Nikon D750 Fit regression now checks **1169 ? 782** in the basic, GPU bridge fallback and photo interaction tests.

## Verification

Run from `luminexis/` with `CARGO_BUILD_JOBS=4`. The runs used the software offscreen harness and existing offscreen GPU tests, the staged darktable runtime, and separate `LX_DATA` and `LX_LIBRARY_STORE` paths under `bench/work/p609-part2/`.

- Merged baseline, `cargo test --offline --release --no-fail-fast -p lx-app -- --test-threads=1`. 67 passed, 4 failed and 17 were already marked ignored. Each of `basic`, `gpu_hybrid` and `photo` got 1169 ? 782 at Fit where it expected 1217 ? 814. In `pointer`, the first drag and Alt-fine drag passed, then Right Arrow produced zero change instead of 0.05 EV after Alt release transferred focus to the menu. The tests already use absolute slider and photo positions, which account for the menu offset. [Baseline output](../../bench/work/p609-part2/baseline.out)
- Updated `cargo test --offline --release --no-fail-fast -p lx-app -- --test-threads=1`. 71 passed, zero failures and 17 tests already marked ignored. This includes the four original failures, the standalone Alt release, a key chord, the Alt-click and fine colour drag, and pressing Alt during an active slider drag. The colour-touch test proceeds without dismissing a menu. [App output](../../bench/work/p609-part2/verified-app.out)
- `cargo test --offline --release --no-fail-fast -p lx-library -- --test-threads=1`. 21 passed, with zero failures or ignored tests. [Library output](../../bench/work/p609-part2/final-library.out)
- `cargo test --offline --release --no-fail-fast -p lx-app --test menu_bar -- --test-threads=1 --nocapture` with `LX_MENU_REVIEW=C:/Dev/LUMINEXIS-menubar/bench/work/menubar-review`. 1 passed. The test exercised 50 menu entries across 100 workspace and dispatch checks and refreshed 20 distinct PNGs. [Review output](../../bench/work/p609-part2/review.out)

The cold release build hit the wrapper's 10-minute cap while compiler processes were active. `taskkill.exe` returned access denied for the Cargo process tree. Cargo continued, finished the build in 11m 38s, and ran the complete baseline. An initial post-edit run reused stale binaries after a copy preserved source timestamps. The updated run rebuilt the app tests with refreshed source timestamps.

SHA-256 matched for all 13 baseline input paths and all 22 checked input paths in each updated full suite, including the worktree?s Nikon corpus alias. The menu test also checked the hashes of all 180 generated JPEG sources. The staged and shared `dtbridge.dll` both retained SHA-256 `64027131A7195C32577FBD98E676FA54F66A4C0ED915A15A40016F47354C5B4D`.

### Offscreen review images

The [review directory](../../bench/work/menubar-review/) contains 20 distinct 1920 × 1080 PNGs with an open menu and a synthetic photo or catalogue.

- **Library** — [File](../../bench/work/menubar-review/library-file.png), [Edit](../../bench/work/menubar-review/library-edit.png), [Library](../../bench/work/menubar-review/library-library.png), [Develop](../../bench/work/menubar-review/library-develop.png), [Photo](../../bench/work/menubar-review/library-photo.png), [Settings](../../bench/work/menubar-review/library-settings.png), [Tools](../../bench/work/menubar-review/library-tools.png), [View](../../bench/work/menubar-review/library-view.png), [Window](../../bench/work/menubar-review/library-window.png), [Help](../../bench/work/menubar-review/library-help.png)
- **Develop** — [File](../../bench/work/menubar-review/develop-file.png), [Edit](../../bench/work/menubar-review/develop-edit.png), [Library](../../bench/work/menubar-review/develop-library.png), [Develop](../../bench/work/menubar-review/develop-develop.png), [Photo](../../bench/work/menubar-review/develop-photo.png), [Settings](../../bench/work/menubar-review/develop-settings.png), [Tools](../../bench/work/menubar-review/develop-tools.png), [View](../../bench/work/menubar-review/develop-view.png), [Window](../../bench/work/menubar-review/develop-window.png), [Help](../../bench/work/menubar-review/develop-help.png)

## Speed

The test measures the interval from synthetic pointer input to completion of a 1920 ? 1080 Slint software repaint in the release build. PNG encoding takes place after the measurement. The changes are in UI input and layout. Darktable pixel parity, worker invariance and OpenCL timing apply to image processing ports.

| Workspace | Samples | Median | Max |
| --- | ---: | ---: | ---: |
| Develop | 10 | 4.30 ms | 10.75 ms |
| Library | 10 | 3.48 ms | 6.06 ms |

## Remaining

- **Native Windows presentation and accessibility smoke test.** A Windows GUI session is required to exercise the native menu, OS Alt routing and screen-reader behaviour. Verification for this task ran offscreen.
- **Copy Edits and Paste Edits.** The app has saved edit history but no edit clipboard or cross-photo paste command.
- **About LUMINEXIS and Keyboard Shortcuts.** The app has no About dialog or app-wide shortcut reference command. Help currently opens the existing command bar.
- **Show or Hide Navigator.** The Navigator currently follows the zoom state automatically. A standalone visibility toggle requires an app command and a decision about persistence.
- **Color, Print, Map and Slideshow workspace entries.** The Color tab is a placeholder. The remaining workspace entry points are pending their workflows in the design.

## Proposed STATUS row

| System menu bar | Ten menus expose existing workspace, catalogue, Develop and export commands. Ctrl+K accepts menu labels. | Native Slint menu where supported, with an in-window presentation that opens on standalone Alt release. | Offscreen verification covers all 50 entries in Library and Develop. [Verification and screenshots](tasks/P6-09-result.md) |

## Proposed README text

- **System menu and command bar.** Find catalogue, editing and export commands in the menu bar. Unavailable actions stay visible and dimmed, and existing shortcuts appear alongside their commands. Press and release Alt on its own to open the menu from the keyboard. Use Ctrl+K to run a command by name.
