# P8-01 — Trial build integration

The trial branch now carries Develop crop, 90-degree rotate and flip, hidden Map, and the Counterform brand. Native remains the default renderer, with the Fit cache, mask groups and Presence from main. Release `lx-app` and `lx-pipe` suites passed.

Worktree `C:\Dev\LUMINEXIS-trial`, branch `p801-trial`. `p801-trial` already matched main at `ae4a068`, so the requested main merge was a no-op.

## In this build

- Develop crop with handles and aspect lock, rotate 90 left/right, and flip horizontal/vertical, from `p623-crop-geometry` commit `8931538` (parts 1–3). Crop handles work on the uncropped preview; leaving the tool shows the cropped Fit. Saved edits store fractional crop, orientation and lock. Native CPU stock applies crop after flip. Catalogue reopen and PNG export keep the geometry.
- Native Fit mapped cache now keys on geometry. Default capture sharpening had reused the uncropped Fit source after a crop, so the preview stayed 1169×782. After the key change, the D750 crop Fit is 1281×782.
- Map tab, Library Map button and Map menu entries stay behind the default-off Cargo feature `map-workspace`. Map destinations, including a stale active flag, open Library. Nothing in the default build can reach map-mode.
- Window icon from `luminexis/crates/lx-app/assets/brand`. Windows `.exe` icon and version resource via `winresource` 0.1.34, gated by `cfg(windows)`. Help > About LUMINEXIS shows the splash card, version `0.1.0-test.1` and GPL-3.0.

Main behaviour kept: Native default renderer, Fit cache, mask groups, Presence, Paste Previous / Reset Settings, and the current Bayer CFA path.

## Left out

- `p623-crop-geometry` commit `633e871` (part 4 ashift WIP).
- Ashift rendering, straighten, perspective and Upright. Part 3 left the standalone `ports/lx-op-ashift` parameter/simplex crate, dossiers and oracle tools unwired, with no UI.
- Map workspace itself. The darktable Map-view port is a later task.
- GPU crop and non-identity flip. Those stages still CPU-fallback (`unsupported native GPU stage crop`; non-identity flip rejected).
- Library batch rotate/flip and settings-transfer of crop geometry.
- Cropped Loupe, masks created after geometry, and corpus-wide cropped thumbnails/export beyond the D750 crop test.

## Verification

Commands ran from `C:\Dev\LUMINEXIS-trial` with `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P8-01\target`, `CARGO_BUILD_JOBS=3`, `LX_THREADS=6`, `P534_ORACLE_DIR=D:\Dev-temp\luminexis\P5-34\target\oracle`, `LX_TEST_SCRATCH` and `LX_DATA` under that target, and `TMP`/`TEMP`/`TMPDIR` at `D:\Dev-temp\luminexis\P8-01\tmp`. Cargo was offline and locked. Tests used one harness thread. Rendering was offscreen.

```powershell
$env:CARGO_TARGET_DIR = 'D:\Dev-temp\luminexis\P8-01\target'
$env:CARGO_BUILD_JOBS = '3'
$env:LX_THREADS = '6'
$env:P534_ORACLE_DIR = 'D:\Dev-temp\luminexis\P5-34\target\oracle'
$env:LX_ROTATEPIXELS_CAPTURES = 'D:\Dev-temp\luminexis\P8-01\p704'
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-app --no-fail-fast -- --test-threads=1
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-pipe --no-fail-fast -- --test-threads=1
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-semantic --lib -- --test-threads=1
```

| Suite | Passed | Failed | Existing ignores |
| --- | ---: | ---: | ---: |
| lx-app | 121 | 0 | 17 |
| lx-pipe | 118 | 0 | 22 |
| lx-semantic lib | 18 | 0 | 0 |

`crop_geometry` passed, including handles, grid, aspect lock, Fit crop, undo/redo, rotate, flip, Bayer colour, catalogue reopen and portrait PNG export. `first_test_build` passed 3/3: Map unreachable, About brand/version/licence, window icon scales. `menu_bar` and `rendering` passed. `geometry_twin` passed 13, with 2 existing ignores. `mapped_checkpoint_is_keyed_by_upstream_edits` now fails if geometry is omitted from the mapped key.

The first `lx-pipe` suite failed 7 tests because this worktree lacked generated suite inputs: highlights `*.active.in.f32` dumps, RawSpeed stream probes under `ports/lx-rawspeed/target/p532`, and rotatepixels captures. Those files were copied from existing sibling worktree captures. Probe SHA-256 values: `dll_dump_stream.exe` `3c2415400699a84a725e32b2c01af07253a64597c16b7767561dc7f6d652b474`, `libraw_dll_dump_stream.exe` `0a23cc12fd83fe050bcb60c9f092afad5492f30e0460eec0ebeeb91b7f3ca6abe`. The rerun passed. Highlights inpaint active probes peaked at `5.9604645e-8` (1 ULP), inside the perceptual gate. Rotatepixels WGSL peaked at `5.9604645e-7`. Native RAW loader: 77 exact, 10 both rejected, 0 differences across 87 inputs.

Windows `lx-app.exe` VersionInfo: ProductName LUMINEXIS, FileDescription LUMINEXIS photo editor, LegalCopyright GPL-3.0, ProductVersion/FileVersion `0.1.0-test.1`. PE `.rsrc` has RT_ICON type 3 with 7 IDs and RT_GROUP_ICON type 14.

D750 SHA-256 `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665` matched before and after. Shared `dtbridge.dll` SHA-256 remained `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d` and was not rebuilt.

## Speed

D750 Native offscreen, release, `LX_THREADS=6`. Darktable comparison was not remeasured in this trial.

| Measurement | LUMINEXIS | Conditions |
| --- | ---: | --- |
| Crop pointer down, move and offscreen repaint | 3.59 ms | Focused `crop_geometry` run |
| First cropped Fit after leaving Crop | 396.6 ms | 1281×782 Native Fit, D750 |
| Locked crop Fit move and offscreen repaint | 5.63 ms median, 6.98 ms max | Eight moves |
| Uncropped Native Fit after load | 626 ms first render | Same focused run, 1169×782 |

## Remaining items

- **Ashift, straighten and perspective.** Blocker: part 4 WIP was excluded; the part 3 crate is not wired into Develop.
- **GPU crop and non-identity flip.** Blocker: the Native Vulkan graph still rejects those stages, so cropped/oriented Fit uses the CPU stock path.
- **Capture-sharpening scale after crop.** Blocker: `Document.extent` still reports the prepared sensor size, so Fit sharpening radius after crop uses the uncropped long edge. The crop test checks Fit size and Bayer colour, not sharpening radius.
- **Library rotate/flip and crop transfer.** Blocker: those commands still need the saved-photo batch path from the sibling settings work.
- **macOS icon and Map packaging.** Blocker: this run is Windows-only. macOS should supply the bundle icon from the approved artwork; `winresource` is a Windows build dependency.
- **Live desktop taskbar icon.** Blocker: automated work stayed offscreen; PE resources and the Slint window-icon test were the Windows checks.

## Disk

After deleting `target\test-tmp`, `target\lx-app-data`, `tmp` and the copied rotatepixels captures, `D:\Dev-temp\luminexis\P8-01\target` is **8.91 GiB** (9,570,904,158 bytes).

## Proposed STATUS row

| P8-01 | Trial build integration | Trial | Develop crop, 90-degree rotate and flip are on the Native default renderer. Map stays hidden. Counterform window/exe icons and Help > About are in the Windows build. Release lx-app 121/0/17, lx-pipe 118/0/22. Ashift, GPU crop and Library orientation remain open. |

## Proposed README text

The trial build opens Develop crop with **R**. Drag the handles, lock an aspect ratio, or use Rotate and Flip from the Photo menu. **O** cycles the crop grid. Map stays hidden. **Help > About LUMINEXIS** shows the Counterform splash, version and GPL-3.0 licence.
