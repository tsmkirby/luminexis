# P6-09 · System menu bar

## Result

LUMINEXIS has File, Edit, Library, Develop, Photo, Settings, Tools, View, Window and Help menus. Slint's `MenuBar` supplies the native menu where the winit backend supports it. The in-window Slint presentation uses the app's existing typography, colours and spacing, and is also used by the offscreen harness.

- Both presentations use the same registry for labels, mnemonics, shortcut displays, availability and dispatch. Alt opens the menu in the in-window presentation. Left and Right switch menus, Up and Down move within a menu, Enter or a mnemonic activates an available item, and Esc closes the menu.
- Ctrl+K works from Library, Develop and Export. Type a menu item's label to run the same command, or start typing to see matching menu labels. The adjustment grammar remains available from Develop.
- Library offers filters, layouts, culling undo and redo, ratings, flags, removal, and the existing Recycle Bin confirmation. Develop offers edit undo and redo, before/after split, the rendering comparison, overlays, Loupe, zoom, and panel layout. The Navigator width commands write the existing settings. Its map appears automatically when zoomed.
- View and Window can switch workspaces, with the existing workspace tabs in their usual positions. Export opens the application’s existing export workspace or queues with previous settings through Quick Export.

## Verification

Run from `luminexis/` with `CARGO_BUILD_JOBS=4`. Set `LX_DATA` and `LX_MENU_REVIEW` to absolute paths under the worktree's `bench/work/`. Set `LX_MENU_REVIEW` to `C:/Dev/LUMINEXIS-menubar/bench/work/menubar-review` to reproduce the review captures.

| Command | Result |
| --- | --- |
| `cargo test --offline -p lx-app --test menu_bar -- --nocapture` | 1 passed. 50 entries, 100 Library/Develop row checks, plus keyboard and production dispatch checks for workspace switching, Ctrl+K, ratings, undo, Recycle Bin confirmation and before/after. |
| `cargo test --offline -p lx-app --test library` | 3 passed. The existing opt-in 50k presentation benchmark was listed as ignored by the suite. |
| `cargo test --offline -p lx-app --test v2_shell` | 1 passed. The suite listed 8 existing opt-in corpus or presentation runs as ignored. |
| `cargo test --offline -p lx-app --test colour_touch` | 1 passed. |
| `cargo test --offline -p lx-app --test export_workflow --test panels` | 2 passed, including export shortcut dispatch and the panel drag, restart and reset phases. |

All 180 generated JPEG source hashes matched after the menu test. Both copies of the Nikon D750 corpus source used by the regression suites retained SHA-256 `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665`. The tests used the existing shared bridge through the app preview path.

### Offscreen review images

The [review directory](../../bench/work/menubar-review/) contains 20 distinct 1920 × 1080 PNGs with an open menu and a synthetic photo or catalogue.

- **Library** — [File](../../bench/work/menubar-review/library-file.png), [Edit](../../bench/work/menubar-review/library-edit.png), [Library](../../bench/work/menubar-review/library-library.png), [Develop](../../bench/work/menubar-review/library-develop.png), [Photo](../../bench/work/menubar-review/library-photo.png), [Settings](../../bench/work/menubar-review/library-settings.png), [Tools](../../bench/work/menubar-review/library-tools.png), [View](../../bench/work/menubar-review/library-view.png), [Window](../../bench/work/menubar-review/library-window.png), [Help](../../bench/work/menubar-review/library-help.png)
- **Develop** — [File](../../bench/work/menubar-review/develop-file.png), [Edit](../../bench/work/menubar-review/develop-edit.png), [Library](../../bench/work/menubar-review/develop-library.png), [Develop](../../bench/work/menubar-review/develop-develop.png), [Photo](../../bench/work/menubar-review/develop-photo.png), [Settings](../../bench/work/menubar-review/develop-settings.png), [Tools](../../bench/work/menubar-review/develop-tools.png), [View](../../bench/work/menubar-review/develop-view.png), [Window](../../bench/work/menubar-review/develop-window.png), [Help](../../bench/work/menubar-review/develop-help.png)

## Speed

Time from synthetic pointer input to completion of a full 1920 × 1080 Slint software repaint in a debug test build. PNG encoding is outside the measurement. This change adds UI routing, so darktable pixel parity, thread invariance and OpenCL comparisons do not apply.

| Workspace | Samples | Median | Max |
| --- | ---: | ---: | ---: |
| Develop | 10 | 62.43 ms | 77.97 ms |
| Library | 10 | 71.30 ms | 105.75 ms |

## Remaining and owner proposals

- **Native Windows presentation and accessibility smoke test.** Offscreen tests exercise the Slint-rendered menu. A Windows GUI session is required to observe the native menu, OS Alt routing and screen-reader behaviour. This task required offscreen execution.
- **Copy Edits and Paste Edits.** The app has saved edit history but no edit clipboard or cross-photo paste command.
- **About LUMINEXIS and Keyboard Shortcuts.** The app has no About dialog or app-wide shortcut reference command. Help currently opens the existing command bar.
- **Show or Hide Navigator.** The Navigator currently follows the zoom state automatically. A standalone visibility toggle requires an app command and a decision about persistence.
- **Color, Print, Map and Slideshow workspace entries.** The Color tab is a placeholder. The remaining workspace entry points are pending their workflows in the design.

## Proposed STATUS row

| System menu bar | Ten menus expose existing workspace, catalogue, Develop and export commands. Ctrl+K accepts menu labels. | Native Slint menu where supported, with an in-window Slint presentation. | Offscreen verification covers all 50 entries in both Library and Develop. [Verification and screenshots](tasks/P6-09-result.md) |

## Proposed README text

- **System menu and command bar.** Find catalogue, editing and export commands in the menu bar. Unavailable actions stay visible and dimmed, and existing shortcuts appear alongside their commands. Press Alt to use the menus from the keyboard or Ctrl+K to run a command by name.
