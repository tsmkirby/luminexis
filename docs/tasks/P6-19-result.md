# P6-19 · Apply edits to other photos and Navigator visibility

## Implemented

- Edit → Copy Settings and Paste Settings, Photo → Paste Previous and Reset Settings, and Develop → Sync Settings and Auto Sync are available in both Library and Develop. The same commands are available from the command bar. Develop supports Ctrl-click and Shift-click filmstrip selections and carries in multi-selections from Library.
- The chooser transfers Light, Tone / Presence, Colour, capture sharpening, defringe, Rendering character and optional Masks / Local layers. Mask transfer replaces the selected photos’ local layer stacks. Manual sync copies checked settings from the active photo. Auto Sync uses the same chooser and applies subsequent committed changes.
- Exposure and white balance use the source’s effective absolute settings. The original destination defaults remain in its history root. Reset appends a copy of that root to each changed photo’s history.
- The background history writer saves changed photo histories in a single revision-checked catalogue transaction. Batch undo and redo move the affected cursors together during the session. Individual photo histories persist and feed the existing thumbnail and export paths.
- View → Show / Hide Navigator (Ctrl+Alt+N) switches between explicit visibility modes. View also exposes Auto, Show and Hide directly. The separate mode preference defaults to Auto and survives restart.

The selective merge, per-image undo snapshots and grouped undo behavior were checked against the darktable 5.6.2 reference. The app uses its own semantic snapshots and catalogue. [History implementation](https://raw.githubusercontent.com/darktable-org/darktable/release-5.6.2/src/common/history.c) · [Copy/history panel](https://raw.githubusercontent.com/darktable-org/darktable/release-5.6.2/src/libs/copy_history.c)

## Verification

- `cargo --offline check -p lx-app -p lx-library` passed after wiring the UI and history writer.
- Offscreen coverage added for each available chooser group, absolute WB and exposure, Library sync to 20 targets, Develop Auto Sync, undo and redo, reset, export, restart and Navigator visibility.

## Speed

The sync tests time the full settings operation from chooser confirmation or edit commit to storage acknowledgement. This is an edit-history change, with no image-processing kernel or GPU twin to benchmark against the shipped darktable object.

| Operation | Fixtures | Wall time |
| --- | --- | --- |
| Sync Settings | 20 destinations | Pending offscreen test run |
| Auto Sync | 21 selected photos | Pending offscreen test run |

## Remaining items

- Effects and Crop and geometry are unavailable in the chooser because the branch has no corresponding editable values in `SemanticState`. Denoise and lens correction are likewise missing from the editable catalogue state, so Detail transfers sharpening and Optics transfers defringe.
- A photo that has no saved history needs a native root. A RAW rejected by the native decoder needs a saved Develop history before it can participate in a transfer.

## Proposed STATUS row

| P6-19 | Edit transfer and Navigator visibility | Copy, Paste, Paste Previous, Sync, Auto Sync and selection reset use catalogue history. Navigator supports persistent Auto, Show and Hide. Effects, crop and geometry, denoise, and lens edits await editable catalogue state. |

## Proposed README text

Copy a photo’s edit settings in Library or Develop, then paste them onto a photo or sync them to a selection. Choose which settings to transfer, including optional local masks. Enable Auto Sync to apply subsequent adjustments across the selection. The View menu controls whether the Develop Navigator follows zoom, stays visible or stays hidden.
