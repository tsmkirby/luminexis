# P8-17 result: darktable's white-balance presets in the preset menu

**Closed.** The preset menu now lists darktable's own rows for the loaded camera — "As Shot", "Camera reference"
(D65), and every group from `wb_presets.json` with each fine-tune value darktable offers — before our existing
illuminant section. Selecting one applies the `wb_presets.json` channel multipliers through the temperature module
exactly as darktable does, and the render is bit-identical to darktable-cli on three cameras.

Worktree `C:\Dev\LUMINEXIS-wbpresets`, branch `p817-wb-presets`. Cargo used
`CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P8-17\target`, `--offline`, `CARGO_BUILD_JOBS=4`, `LX_THREADS=6`.
Rendering was offscreen (Headless). The shared `runtime/darktable/dtbridge.dll` was not rebuilt or restaged. No
Windows-only code or dependency was added.

## What darktable does (the specification)

Read from `spikes/s4_dt_build/src` (`src/iop/temperature.c`, `src/common/wb_presets.c`):

- **The menu.** `_generate_preset_combo` (temperature.c:745-810) walks the flat `dt_wb_presets` array in file order,
  keeps every row for the camera, and starts a new combo entry whenever the name changes. Five fixed rows precede
  it (`temperature.c:1662-1679`): as shot, from image area, user modified, camera reference, as shot to reference.
  A group whose first row carries tuning 0 is not fine-tunable; otherwise the zero row inside the run is the
  slider default and the last row holds the largest tuning (`temperature.c:779-798`). The list is capped at 50.
- **The coefficients.** `_preset_tune_callback` (temperature.c:1835-1913) copies `wbp->channels` verbatim into the
  temperature params and nothing else; `commit_params` then publishes those four gains to `chroma.wb_coeffs`
  (temperature.c:706-728). `channelmixerrgb` derives its adaptation from the published gains
  (`channelmixerrgb.c:615-646`).
- **Camera reference.** `_calculate_bogus_daylight_wb` (temperature.c:1382-1409) is
  `dt_colorspaces_conversion_matrices_rgb` on the camera matrix, which is already ported as
  `lx_camdata::daylight_multipliers`; `reload_defaults` normalises it by green (temperature.c:1579-1584).
- **Name matching.** `wb_presets.c:246` lower-cases every name with `g_utf8_strdown` and compares those strings, so
  matching is case-insensitive against the data file.

## What changed

**`lx-camdata`** (additive):
- `Preset` keeps the data file's spelling in a new `label` field and lower-cases `name` for matching, which is what
  darktable compares.
- `camera_presets()` / `WhiteBalanceDatabase::camera_menu()` reproduce `_generate_preset_combo`: one entry per name
  change, in file order, with darktable's min/default/max tuning positions and its "is this fine-tunable" rule.
- `wb_menu::menu()` resolves every fine-tune value through the existing `WhiteBalanceDatabase::resolve`, which is
  the same exact-then-interpolate search as `_preset_tune_callback`.

**`lx-semantic`**:
- `WbPreset` gains `CameraReference { gains }` and `Camera(CameraWb)`. `CameraWb` carries the name, the label, the
  tuning, darktable's combo position and the four gains, so a saved edit reproduces its own render without the
  camera data. `PRESETS` keeps our illuminant section; `MASK_PRESETS` keeps the twelve camera-independent rows the
  drawn-mask panel indexes (its order is part of the stored layer format).
- `WbMenu` / `WbChoice` / `WbTuning` hold the ordered menu and each row's tunings. `WbChoice::tuned` steps a
  fine-tune value within its row, `WbMenu::step`/`position` drive the `‹`/`›` buttons and the list.
- `compose_wb` writes the temperature module's four gains and its combo position for camera presets and camera
  reference, and `required_modules()` enables `temperature` for them. With Temp/Tint non-zero the preset's own
  white point is shifted through `channelmixerrgb` and the preset's gains stay intact.
- `TemperatureParams` records the loaded temperature params. `compose_restoring` restores them, so As Shot and undo
  return the load bit-exactly.
- `parse_command_for` resolves a camera preset by name before the illuminant aliases, so "daylight" on a Nikon
  means the camera's "Direct Sunlight", as in darktable's menu.
- `stored_edit` persists the menu, the daylight gains and the temperature baseline; older edits decode with the
  camera-independent default menu and still compose.

**`lx-pipe`**:
- `wb_menu` builds the menu for a decoded source: `camera_reference()` (the daylight gains, green normalised) plus
  the camera's rows, and resolves each tuning's white point through
  `lx_op_channelmixerrgb::find_temperature_from_raw_coeffs` with the `D65coeffs / wb_coeffs` ratio that
  `_get_white_balance_coeff` uses.

**`lx-app`**:
- `Document::wb_menu()` is built once at load and travels with `Msg::Loaded`, so the menu is per-image and a
  restored edit gets the freshly decoded rows.
- `show_all` publishes the menu's labels and the selected row; `preset_select` indexes the menu and `preset_step`
  moves through a fine-tune range before moving to the next row.
- Command parsing uses the menu, and `same_edit` includes the temperature baseline so a preset change is a real
  edit.

## Verification

```powershell
$env:CARGO_TARGET_DIR = 'D:\Dev-temp\luminexis\P8-17\target'
$env:CARGO_BUILD_JOBS = '4'
$env:LX_THREADS = '6'
cargo test --offline -p lx-camdata
cargo test --offline -p lx-semantic
cargo test --offline -p lx-pipe --lib
cargo test --offline -p lx-pipe --test wb_presets -- --nocapture --test-threads=1
cargo test --offline -p lx-app --test wb_presets_ui -- --nocapture --test-threads=1
cargo test --offline -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
```

### Parity against darktable-cli (the shipped 5.6.2 in `spikes/s4_dt_build/install`)

`lx-pipe/tests/wb_presets.rs` applies the preset through `SemanticState::compose()` into a history, renders the
native Fit, and compares against a darktable-cli render of the same RAW with an XMP carrying exactly those four
gains and the combo position — which is what `_preset_tune_callback` commits. darktable-cli ran with a private
config and cache, `--library :memory:`, `write_sidecar_files=never`, `opencl=FALSE`, `--disable-opencl`.

| Camera | Preset | Native Fit | Max abs | Max code 16-bit |
| --- | --- | --- | --- | --- |
| Nikon D750 | Direct Sunlight (Daylight) | 1200×802 | **0.0** | 0 |
| Canon EOS R6 | Daylight | 1200×801 | **0.0** | 0 |
| Sony ILCE-7RM3 | Daylight | 1200×800 | **0.0** | 0 |
| Nikon D750 | Camera reference | 1200×802 | **0.0** | 0 |
| Canon EOS R6 | Camera reference | 1200×801 | **0.0** | 0 |
| Sony ILCE-7RM3 | Camera reference | 1200×800 | **0.0** | 0 |
| Nikon D750 | Direct Sunlight −12 | 1200×802 | 7.75e-7 | 1 |
| Nikon D750 | Direct Sunlight −5 | 1200×802 | 6.85e-7 | 1 |
| Nikon D750 | Direct Sunlight +5 | 1200×802 | **0.0** | 0 |
| Nikon D750 | Direct Sunlight +12 | 1200×802 | 8.34e-7 | 1 |

The four fine-tune rows are interpolated or copied from the data file and differ by one 16-bit code at worst,
which is inside the owner's perceptual rule (`docs/PRIORITIES.md`). Camera presets and camera reference are
bit-exact.

The same test also checks, without an oracle:
- the menu's rows, labels, tunings and gains equal `wb_presets.json` for all three cameras;
- `temperature.red/green/blue/various/preset` hold exactly the menu's gains and combo position, and `temperature`
  is enabled;
- the GPU route reproduces the native CPU render of a camera preset: max abs 1.25e-6, max 1 code (within 1e-5).

### Offscreen UI (`lx-app/tests/wb_presets_ui.rs`)

One test, offscreen Headless at the real canvas size, for a Nikon D750, a Canon EOS R6 and a Sony ILCE-7RM3. For
each camera it asserts: the menu starts As Shot then Camera reference; the camera's own row is present at the
expected label; the row count equals the menu length; selecting the row through the UI path sets the state, the
row text, the current index and the changed flag, and changes the frame; undo returns the load hash exactly and
redo restores the preset hash; the saved edit round-trips the preset, the menu, the temperature baseline and the
composed writes; Export renders the preset (differs from As Shot by max abs 1.06e-1 / 8.27e-2 / 3.01e-1); and
As Shot restores the load hash exactly.

Parity with darktable in the UI test: darktable-cli's `--width/--height` is an export box that floors the scale, so
at the app's canvas it lands on a slightly different Fit grid (one row or column). Both frames are therefore
box-averaged onto a shared 64×64 grid before comparing, which removes the resampler and leaves the white balance.

| Camera | Canvas | Preset | ΔE2000 max | Max code 16-bit |
| --- | --- | --- | --- | --- |
| Nikon D750 | 1169×782 | Direct Sunlight | **0.0038** | 70 |
| Canon EOS R6 | 1171×782 | Daylight | **0.0037** | 24 |
| Sony ILCE-7RM3 | 1173×781 | Daylight | **0.0037** | 165 |

All are far inside the ΔE2000 < 0.5 rule.

### Suites

| Suite | Result |
| --- | --- |
| `lx-camdata` (lib + `decisions`) | 4 + 7 passed |
| `lx-semantic` (lib, `bridge`, `engine_controls`, `presence`, `semantic`) | 28 + 2 + 3 + 3 + 12 passed |
| `lx-pipe` lib | 30 passed, 2 ignored |
| `lx-pipe` `wb_presets` | 7 passed (includes the 7 oracle rows and the GPU route above) |
| `lx-app` `wb_presets_ui` | 1 passed |
| `lx-app` lib | 63 passed, 6 ignored (plus `edit_storage_timings_and_full_state`, which passes alone: enqueue p95 13.4 µs, reopen p95 14.6 ms against a 20 ms gate) |
| `lx-app` integration binaries | all pass. Totals per binary: advice_startup 1, ai_denoise 1, basic 1, color_workspace 2, colour_touch 3 (1 ignored), crop_geometry 1, defringe_panel 1, edit_history 3, edit_sync 1, export_workflow 1, first_test_build 1, fit_drag_cache 1, gpu_hybrid 2, gpu_rotated 1, headless_shutdown 1, import_window 1, library 1, loupe 1, loupe_gpu 1, mask_groups 1, masks_ai 1, masks_fit_gpu 1, masks_native_controls 1, masks_panel 1, menu_bar 1, mixer_auto_release 1, no_darktable_import 1, p811_trial 4, panels 1, photo 1, pointer 1, presence 3, print_workspace 2, rendering 1, robustness 6, screenshot 1, sharpening_panel 1, slideshow_workspace 1, solved_advice 1 (ignored), strength 1, strips 1, v2_shell 1 (8 ignored), wb_presets_ui 1, workspace_tabs 1, xtrans_fit 1 (ignored), zoom 1 |
| `lx-pipe` integration binaries | all pass except four targets whose oracle captures are not in the repository: `highlights_modes_twin`, `presence_twin`, `rawspeed_inputs`, `rotatepixels_twin`. Those four fail identically on the parent commit `4958c34` (verified in a throwaway worktree), because they need generated artifacts (`ports/lx-op-highlights/cref/*.in.f32`, `ports/lx-op-rotatepixels` captures under `target/p704`, `ports/lx-rawspeed/target/p532/dll_dump_stream.exe`, presence fixtures). Passing targets: `bayer_twin` 8, `color_mask_blend_twin` 1, `cr3_p807` 4, `defringe_twin` 1, `denoiseprofile_twin` 2, `filmic_twin` 3 (1 ignored), `four_bayer` 1, `geometry_twin` 13 (2 ignored), `gpu_route_parity` 1, `gpu_twin` 18 (1 ignored), `grade_graph` 3 (ignored), `grade_twin` 1 (2 ignored), `lens_bridge` 2, `lens_twin` 3 (2 ignored), `live` 3 (2 ignored), `local_contrast_twin` 2, `native_mask_layers` 2, `presence_twin` — see above, `rotatepixels_twin` 1, `shadhi_twin` 7, `sharpening_twin` 5 (1 ignored), `soft_proof_preview` 2 (1 ignored), `stock_cache` 1, `toneequal_twin` 2 (1 ignored), `wb_presets` 7, `xtrans_twin` 7 |

Two notes on the app run:
- `edit_storage_timings_and_full_state` asserts a host-timing gate (UI enqueue p95 < 1 ms, reopen p95 < 20 ms). It
  tripped during the 84-minute loaded run alongside another agent's `cargo check`; run on its own it passes at
  13.4 µs and 14.6 ms. It touches nothing in this task.
- `robustness::panic_writes_a_local_crash_report` re-enters a child that panics on purpose. That child exits
  non-zero after writing the report; the parent then passes, which is why the child's line reads FAILED.

No numerical tolerance was loosened and no test was deleted or skipped. The four `lx-pipe` targets above are
unrelated to this task and fail on the parent commit for want of generated oracle captures.

### Originals

Every test hashes the corpus photo before and after. Verified after the last run:

| File | SHA-256 |
| --- | --- |
| `Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF` | `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` |
| `bench/work/corpus/canon.cr3` | `4775DF76433B1E5844BC7A42B95D93EFC8438C0A4CD9681E120E23FE3E3007E8` |
| `Sony_-_ILCE-7RM3_-_12bit_12bit_uncompressed_(3_2).ARW` | `482DA3FBD3599AE83C3C060D70AB61ADFBD0A0D72BAC018CC5624B7F6FF5ECCA` |

No sidecar was written beside any original.

## Speed

Selecting a preset writes five `temperature` params and re-renders; no new kernel was added. The camera menu is
built once per load from the bundled database (one hash-map lookup plus a scan of that camera's rows — 16 rows for
the D750, 304 preset entries), and costs nothing per frame.

Measured on this run (debug test build, RTX 4090, `LX_THREADS=6`):

| Workload | Time |
| --- | --- |
| Native Export, D750 6032×4032, GPU | 539 ms first, 374 ms second |
| Native Export, Canon R6 5496×3670, GPU | 699 ms first, 359 ms second |
| Native Export, Sony 7980×5320, GPU | 950 ms first, 766 ms second |
| Develop Fit frame after a preset change, D750 1169×782 | 16.6 s total in a **debug** build (includes engine init) |
| Develop Fit frame after a preset change, Sony 1173×781 | 26.9 s total in a **debug** build |

The Fit figures are debug-build end-to-end numbers that include first-frame engine work; they are not a release
measurement and this task added no work to the frame path.

## Remaining items

1. **"As shot to reference" and "from image area" rows.** darktable's combo has five fixed rows; ours has As Shot,
   Camera reference and the illuminants. The other two are not offered: "from image area" needs the colour-picker
   flow (`temperature.c:1816-1823`), and "as shot to reference" is what our scene-referred default already is
   (`temperature.c:1177`). No blocker; it is a product decision whether to expose them.
2. **The fine-tune value as its own slider.** darktable puts it on a separate slider (`temperature.c:1352`); we
   show it in the row label ("Daylight +3") and step it with `‹`/`›`. A dedicated slider is a UI addition, not a
   correctness gap.
3. **Temp/Tint on a camera preset.** darktable has no such combination (its Temp/Tint sliders overwrite the
   coefficients as "user modified"). We shift the preset's own white point through `channelmixerrgb` and leave its
   gains intact; this is our extension and is documented in `compose_wb`.
4. **The darktable-cli Fit box.** Its `--width/--height` floors the scale, so it cannot reproduce the app's exact
   canvas. The pipe gate compares at a Fit both sides compute identically and is bit-exact; the UI gate compares on
   a shared downsampled grid. A future oracle could use `dtbridge`'s `RenderSize::Fit` instead, which matches
   exactly.

## Disk

Bulky outputs stayed under `D:\Dev-temp\luminexis\P8-17`. The oracle job folders are removed by each test after it
reads the TIFF. The probe example and its six small TIFFs were deleted, as was the throwaway baseline worktree used
to prove the four `lx-pipe` targets fail on the parent commit.

The debug target dir grew large because this suite links 46 separate integration-test binaries for `lx-app`, each
with its own ~1 GB artifact set (46 GB under `target/debug/build/lx-app` alone). `target/debug/incremental`,
`target/debug/examples`, the throwaway baseline worktree and its target dir were deleted after the runs.

Final sizes: `D:\Dev-temp\luminexis\P8-17\target` **69,418,322,255 bytes (64.65 GiB)**; the whole task directory
**64.65 GiB**. That exceeds the ~20 GB guidance: the cause is the `lx-app` test-binary count, not oracle dumps
(there are none left). No `target/` folder exists on drive C in this worktree.

## Proposed STATUS row

| P8-17 | White-balance presets | Done | The WB menu lists darktable's own rows for the loaded camera — As Shot, Camera reference, then the camera's `wb_presets.json` groups with every fine-tune value darktable offers — ahead of the illuminant section. Selecting one writes the temperature module's four gains and combo position, so the render is bit-exact against darktable-cli for Daylight and Camera reference on a Nikon, Canon and Sony, and within one 16-bit code for fine-tune values. Persistence, undo, copy/paste and Export carry the preset. `lx-app` UI test matches darktable at ΔE2000 0.0038. [P8-17](tasks/P8-17-result.md) |

## Proposed README text

The white-balance menu offers the same presets darktable does for your camera: As Shot, Camera reference, and the
manufacturer's own list — Daylight or Direct Sunlight, Cloudy, Shade, Tungsten, the fluorescent variants, Flash,
and any Kelvin steps the camera records. Presets the camera records with fine-tuning can be stepped one value at a
time with the arrows beside the menu, and the current value is shown in the row. Auto and the standard illuminants
follow in their own section. The preset you choose is saved with the photo, undoes and redoes with the rest of the
edit, copies to other photos with the Colour group, and is used by Export.
