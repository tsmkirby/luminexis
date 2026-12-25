# P8-42 — Auto white balance

## Choice of reference

Three candidates were compared:

| Reference | What it does | Why it was or was not chosen |
|---|---|---|
| GreyCard `auto_neutral` (`spikes/s5_greycard/.../color.rs:580-737`) | Grey-edge estimate in camera space, as-shot prior, returns `None` when too few usable pixels | **Chosen.** It estimates from the photo, is independent of window size, and already refuses nearly black or clipped frames. |
| darktable `_auto_detect_WB` (`channelmixerrgb.c:1001-1165`, surfaces and edges) | Grey-edge chromaticity on the current ROI, stride 4 | Built only when `AI_ACTIVATED` is on (off in the shipped 5.6.2 oracle). The ROI and stride make the answer depend on window size, which this task forbids. |
| darktable temperature `"from image area"` (`temperature.c:1816-1822`) | User colour-picker average of a selected rectangle | Needs a picked area. The eyedropper is a later job. |

The GreyCard estimator was ported exactly. A wrapper then falls back to As Shot when the estimate is missing or the implied gains sit more than 3× from as-shot, or the chromaticity is outside a plausible daylight/tungsten box. The status line then reads `Auto white balance fell back to As Shot`.

On a scene with one dominant colour the grey-edge mean follows that colour; the gain-ratio guard falls back rather than painting an extreme cast. On a nearly black or clipped frame fewer than 300 usable samples remain, `auto_neutral` returns `None`, and Auto stays As Shot.

## Round 2 — handling

The estimator is unchanged. The controller, worker, storage and first-decode paths now keep Auto with the photo that owns it.

- Auto requests and answers carry the photo edit key and path. The worker estimates only the loaded photo. A mismatch is dropped; it is never stored as a fallback on the photo that happens to be open.
- The controller crop cell is gone. An estimate is made when the user chooses Auto, always afresh from the current crop, or when Auto arrives without an outcome of its own (copy, sync, preset). Cropping, undo, redo, reopening, virtual states and Temp/Tint keep the stored outcome.
- The edit stores `auto_wb`: not estimated, estimated xy, or fell back to As Shot. Fallback is remembered, so reopening does not estimate again.
- Choosing Auto writes one history entry that already contains the estimate. Paste of Auto is one history entry; the estimate is written into that same step without a new undo entry. While an estimate is pending, a later edit, undo, photo change or compare view does not commit a half-finished Auto. Export is refused until Auto has finished.
- Sync or paste onto an unopened filmstrip photo leaves Auto without an outcome. The first decode that renders that edit (open, export, edited thumbnail, slideshow) fills it with one shared function and stores it without adding an undo step. Print still refuses an edited photo until the native saved-edit print pipeline exists, so there is no print decode to fill.
- Auto Sync and paste keep each target's own outcome. A target that has never estimated Auto stays not-estimated until its own first render.
- Mosaic black is looked up per 2×2 site, the same `_BL` index rawprepare uses. X-Trans uses that site lookup. Foveon and other interleaved inputs use the colour channel; their four black values are equal.

## Done

- `SemanticState.auto_xy` is filled on demand, on the worker, from a 160×160 sample of the decoded mosaic inside the current crop.
- Choosing Auto estimates from the current crop, stores the illuminant and outcome with the edit, and writes custom xy through the existing Auto compose path. Temp/Tint still shift that illuminant.
- The estimate does not use Exposure, Contrast or other user edits.
- Reopening uses the stored outcome. Copy/sync keep the target photo's own outcome and request one when Auto arrives without it.
- No new controls and no layout change.

## Estimates (as-shot xy, our Auto xy, GreyCard `auto_neutral` on the same sample)

The port matched GreyCard bit-for-bit on every photo (`to_bits` equality of the camera-space light). The same camera-to-xy conversion is then applied, so the reference chromaticity is the same as ours. Photos hashed before and after; originals unchanged.

| Photo | As shot xy | Ours | Reference |
|---|---|---|---|
| Canon EOS R5 CR3 (Bayer) | (0.42772, 0.40955) | (0.42728, 0.40926) | (0.42728, 0.40926) |
| Nikon Z fc NEF (Bayer) | (0.37302, 0.38211) | (0.35928, 0.37804) | (0.35928, 0.37804) |
| Sony A7RM3 ARW (Bayer) | (0.42785, 0.41399) | (0.43444, 0.41528) | (0.43444, 0.41528) |
| Panasonic S5II RW2 (Bayer) | (0.36977, 0.37937) | (0.38355, 0.38699) | (0.38355, 0.38699) |
| Fuji X-T4 RAF (X-Trans) | (0.38920, 0.41662) | (0.38357, 0.40845) | (0.38357, 0.40845) |
| Fuji X-T5 RAF (X-Trans) | (0.35990, 0.36538) | (0.35055, 0.35847) | (0.35055, 0.35847) |

Headless Develop: Auto changed the frame hash on all six photos. Undo restored As Shot. Temp +10 with Auto kept the stored illuminant.

Shots (1600 px JPEG): `D:\Dev-temp\luminexis\P8-42\shots\` — `{canon-r5,nikon-zfc,sony-a7rm3,panasonic-s5ii,fuji-xt4,fuji-xt5}-{as-shot,auto}.jpg`.

## Verification

| Command | Result |
|---|---|
| `cargo test --offline -p lx-semantic --lib auto_wb -- --test-threads=1` | **5 passed** |
| `cargo test --offline -p lx-app --lib auto_wb -- --test-threads=1` | **2 passed** |
| `cargo test --offline -p lx-app --test p842_auto_wb -- --test-threads=1` | **1 passed** (6 photos + 45 MP timing) |
| `cargo test --offline -p lx-app --test p842_auto_wb_shots -- --test-threads=1` | **1 passed** |
| `cargo test --offline -p lx-app --test p842_auto_wb_round2 switching_photos_while_auto_is_pending_keeps_each_photo -- --exact --test-threads=1` | **1 passed** |
| `cargo test --offline -p lx-app --test p842_auto_wb_round2 opening_stored_auto_with_another_crop_leaves_history -- --exact --test-threads=1` | **1 passed** |
| `cargo test --offline -p lx-app --test p842_auto_wb_round2 undo_and_redo_across_a_crop_keep_auto -- --exact --test-threads=1` | **1 passed** |
| `cargo test --offline -p lx-app --test p842_auto_wb_round2 black_frame_falls_back_once_and_stays_after_reopen -- --exact --test-threads=1` | **1 passed** |
| `cargo test --offline -p lx-app --test p842_auto_wb_round2 choosing_auto_is_one_undo_step -- --exact --test-threads=1` | **1 passed** |
| `cargo test --offline -p lx-app --test p842_auto_wb_round2 paste_auto_onto_unopened_photo_export_matches_develop -- --exact --test-threads=1` | **1 passed** |
| `cargo test --offline -p lx-app --test p842_auto_wb_round2 auto_estimate_matches_at_two_window_sizes_on_both_engines -- --exact --test-threads=1` | **1 passed** (1280×720 and 1920×1080, Native CPU and Native Vulkan; xy bits identical) |

## Speed

Sampled estimate after the photo is open, debug build, one worker for decode in the oracle test:

| Photo | Estimate |
|---|---|
| Canon EOS R5 | 11.04 ms |
| Nikon Z fc | 11.54 ms |
| Sony A7RM3 | 12.10 ms |
| Panasonic S5II | 11.67 ms |
| Fuji X-T4 X-Trans | 32.54 ms |
| Fuji X-T5 X-Trans | 33.41 ms |
| Panasonic S1RM2 45 MP | **11.55 ms** |

The 45 MP figure is under the 50 ms budget. The lattice is fixed, so window size, zoom, thread count and CPU/GPU do not enter the estimate.

## Unproven

- Auto Sync of Auto onto several selected photos was wired so each target keeps or later fills its own outcome; it was not run as a dedicated UI test. Paste onto one unopened photo was.
- Print of an Auto edit was not rendered: print still refuses an edited photo and asks for a rendered edit.
- Export started while Auto was still estimating is refused; that refusal was not exercised as its own test.
- Fallback on a real nearly-black or single-colour photograph was not shot; the black JPEG and the unit tests cover those cases.
- Virtual copies of an Auto edit were not separately opened.

## Tester must check

1. Open a photo, choose Auto: the picture changes, no other slider moves, status stays quiet unless fallback.
2. Undo returns to As Shot. Redo restores the same Auto picture.
3. With Auto selected, move Temp or Tint: only white balance shifts. Crop after Auto keeps the same illuminant.
4. Crop, then choose Auto: the new estimate follows the cropped area.
5. Close and reopen: the same Auto picture returns, and history does not grow.
6. Copy Auto to another photo, including one that is not open: the target estimates its own illuminant. Export of that unopened photo matches Develop after opening.
7. Switch photos while Auto is still estimating: the second photo is unchanged.
8. A night frame or a frame filled with one colour falls back to As Shot and says so on the status line. Reopening does not try again.

## Disk

`D:\Dev-temp\luminexis\P8-42\target` ≈ **17.44 GB**. Shots are under `D:\Dev-temp\luminexis\P8-42\shots`.

## Proposed STATUS row

| ID | Area | Note |
|----|------|------|
| P8-42 | Auto white balance | Choosing Auto estimates the illuminant from the photo on the worker, stores the outcome with the edit, and falls back to As Shot when the frame cannot name a reliable light. Copy, sync, export and reopen keep each photo's own estimate. |

## Proposed README text

White balance **Auto** estimates the light from the photograph and applies it. The estimate is stored with the edit, so reopening, copying and exporting keep the same picture. Cropping afterwards does not change that stored light; choose Auto again to estimate from the new crop. If the frame is nearly black, clipped, or a single extreme colour, Auto stays at As Shot and the status line says so.
