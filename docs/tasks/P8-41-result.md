# P8-41 — Copy / Sync chooser (round 2)

## Done

- **Photographer-facing row catalog (`lx-semantic`):** 21 selectable rows (Light scalars, Tone/Presence, white balance + three mixer channels + grading, sharpening, defringe, rendering character with all mapper params, masks, crop). One row bundles related stored settings (mixer channel, sharpening, defringe, rendering).
- **`each_row_setting_transfers_alone`:** divergent source/target fixtures; every catalog row copied alone; full-state equality vs expected isolation.
- **Dialog UI:** zero `HorizontalBox` row padding; taller text; group headers weighted; fixed left/right split at **Colour** (Light + Tone/Presence left; Colour + singles right); wider panel; list tracks keyboard focus via `content-y`.
- **Keyboard:** `focus-dialog()` focuses first row; main window rejects keys while open (dialog handles them); Space toggles; Return confirms when enabled (or from focused row); Escape cancels; Tab reaches further rows (integration test).
- **Focus preservation:** `VecModel` rows updated with `set_row_data` only; models persist across opens.
- **Tests:** `sync_dialog_keyboard`; screenshot harness (9 PNGs, child processes per size/mode).

## Verification (checked this run)

| Command | Result |
|---------|--------|
| `cargo check --offline -p lx-semantic -p lx-app` | OK |
| `cargo test --offline -p lx-semantic --lib` | **36 passed**, 0 failed |
| `cargo test --offline -p lx-app --test edit_sync -- --test-threads=1` | **6 passed**, 0 failed |
| `cargo test --offline -p lx-app --test menu_bar -- --test-threads=1` | **1 passed**, 0 failed |

Screenshots under `D:\Dev-temp\luminexis\P8-41\shots` (opened and reviewed):

| File | Bytes |
|------|------:|
| `1280x720-100-copy-empty.png` | 169218 |
| `1280x720-100-copy-all.png` | 175683 |
| `1280x720-150-copy-empty.png` | 294597 |
| `1280x720-150-copy-all.png` | 305310 |
| `1920x1080-100-copy-empty.png` | 267165 |
| `1920x1080-100-copy-all.png` | 273566 |
| `1920x1080-150-copy-empty.png` | 469741 |
| `1920x1080-150-copy-all.png` | 480343 |
| `1920x1080-100-mixed-group-focused.png` | 267732 |

## Speed

No new bench series. Existing batch sync / Auto Sync timings unchanged in character.

## Disk

`D:\Dev-temp\luminexis\P8-41\target` ≈ **14.7 GB**.

## Remaining

- Round 2 was finished by the integrator: scrolling per column, Tab kept inside the dialog, focus on every opening, 640 px width, and an isolation test that reads each stored setting directly.

## Proposed STATUS row

| ID | Area | Note |
|----|------|------|
| P8-41 | Copy / Sync chooser | Compact Lightroom-style checklist (~24 rows), keyboard-complete, per-row copy isolation tested. |

## Proposed README text

Copy Settings, Sync Settings and Auto Sync open a checklist grouped like the Develop panels (Light, Tone / Presence, Colour, plus sharpening, defringe, rendering, masks and crop). Nothing is selected by default; use **Check All**, **Check None**, or tick individual lines. Paste Previous still uses the usual batch without opening the dialog.