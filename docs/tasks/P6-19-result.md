# P6-19 · Apply edits to other photos and Navigator visibility

## Implemented

- Edit → Copy Settings and Paste Settings, Photo → Paste Previous and Reset Settings, and Develop → Sync Settings and Auto Sync are available in both Library and Develop. The same commands are available from the command bar. Develop supports Ctrl-click and Shift-click filmstrip selections and carries in multi-selections from Library.
- The chooser transfers Light, Tone / Presence, Colour, capture sharpening, defringe, Rendering character and optional Masks / Local layers. Mask transfer replaces the selected photos’ local layer stacks. Manual sync copies checked settings from the active photo. Auto Sync uses the same chooser and applies subsequent committed changes.
- Exposure and white balance use the source’s effective absolute settings. The original destination defaults remain in its history root. Reset appends a copy of that root to each changed photo’s history.
- The background history writer saves changed photo histories in a single revision-checked catalogue transaction. Batch undo and redo move the affected cursors together during the session. Individual photo histories persist and feed the existing thumbnail and export paths.
- View → Show / Hide Navigator (Ctrl+Alt+N) switches between explicit visibility modes. View also exposes Auto, Show and Hide directly. The separate mode preference defaults to Auto and survives restart.
- The merge keeps the main branch’s Native rendering and write-deny tests, Import workspace, GreyCard defringe, AI masks, and sharpening default of 40. The transfer writer uses the Native document’s defaults for newly edited targets. Edit history lookup recognizes mixed-separator paths on Windows so reopening a synced photo can find its existing catalogue record.

The selective merge, per-image undo snapshots and grouped undo behavior were checked against the darktable 5.6.2 reference. The app uses its own semantic snapshots and catalogue. [History implementation](https://raw.githubusercontent.com/darktable-org/darktable/release-5.6.2/src/common/history.c) · [Copy/history panel](https://raw.githubusercontent.com/darktable-org/darktable/release-5.6.2/src/libs/copy_history.c)

## Verification

- `cargo --offline test -p lx-app --test edit_sync -- --test-threads=1 --nocapture` passed 2 of 2 cases after the merge. The cases exercise every available chooser group, absolute WB and exposure, Paste Previous, Library sync to 20 targets, Develop Auto Sync, per-photo and batch undo/redo, reset, export, restart and Navigator visibility. Each generated original retained its pre-test BLAKE3 hash.
- A direct rerun of `copy_groups_from_develop_and_paste_with_shortcuts` with `LX_TEST_RENDER_ENGINE=bridge` passed on the shipped runtime. The isolated focused run uses Native for both cases.
- The synced PNG’s decoded RGB BLAKE3 was `d6c0657fcaab45fd276a0db108f11fb169da0111e66380e6b6303fee31913ad7`. The decoded pixels differed after Reset Settings. Undo restored the synced exposure on all 21 catalogue photos, and a fresh app process reopened the synced exposure and the Hide Navigator preference.
- Offscreen screenshots are in `D:\Dev-temp\luminexis\P6-19\review`. The captures are `copy-settings.png`, `sync-settings.png`, `navigator-show-fit.png` and `navigator-hide-zoom.png`. The last capture shows the Navigator hidden at 200% while the software harness is waiting for the detail surface.
- Both `masks_native_controls` cases passed with the original write-deny guards, including `drawn_layer_adjustments_render_and_reopen`.
- `cargo --offline test -p lx-library -p lx-semantic -p lx-app --no-fail-fast -- --test-threads=1` exited successfully on Windows. `lx-app` passed 96 with 17 existing ignored cases, `lx-library` passed 31, and `lx-semantic` passed 34. The run used three build jobs and six render workers.
- SHA-256 manifests taken before and after the full run agreed on all 188 paths in the RAW corpus and the benchmark fixture directory.
- Build artifacts and scratch used `D:\Dev-temp\luminexis\P6-19\target`. Removing 35 stale test symbol files reclaimed 3.4 GiB. The final target size was 20,125,437,880 bytes (18.74 GiB).

## Speed

The sync tests time the full settings operation from chooser confirmation or edit commit to storage acknowledgement. This is an edit-history change, with no image-processing kernel or GPU twin to benchmark against the shipped darktable object.

| Operation | Fixtures | Wall time |
| --- | --- | --- |
| Sync Settings | 20 destinations | 171.9 ms |
| Auto Sync | 21 selected photos | 19.5 ms |

## Remaining items

- Effects and Crop and geometry are unavailable in the chooser because the branch has no corresponding editable values in `SemanticState`. Denoise and lens correction are likewise missing from the editable catalogue state, so Detail transfers sharpening and Optics transfers defringe.
- A photo that has no saved history needs a native root. A RAW rejected by the native decoder needs a saved Develop history before it can participate in a transfer.
- The shell policy rejected PowerShell cleanup of the task’s `resume-app`, `resume-bridge-smoke`, `resume-scratch`, `suite-app` and `test-tmp` directories under the D: target root, including the individual-file cleanup attempt. These scratch paths remain.

## Portability

The transfer logic uses catalogue and semantic APIs shared across platforms. Windows path normalization is gated with `cfg(windows)`, and macOS uses the exact and canonical path lookups. The Navigator preference uses the existing cross-platform settings path.

## Proposed STATUS row

| P6-19 | Edit transfer and Navigator visibility | Copy, Paste, Paste Previous, Sync, Auto Sync and selection reset use catalogue history. Navigator supports persistent Auto, Show and Hide. Effects, crop and geometry, denoise, and lens edits await editable catalogue state. |

## Proposed README text

Copy a photo’s edit settings in Library or Develop, then paste them onto a photo or sync them to a selection. Choose which settings to transfer, including optional local masks. Enable Auto Sync to apply subsequent adjustments across the selection. The View menu controls whether the Develop Navigator follows zoom, stays visible or stays hidden.
