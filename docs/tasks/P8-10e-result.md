# P8-10e: Profile and Lens panels, second review

## Behaviour

- Profile and Light open on a fresh inspector. Saved panel order and disclosure states survive restart. The Profile picker occupies the inspector scroll area and leaves the photograph visible. The grouped list uses ListView, with foldable headings, search, favourite rows, a chosen indicator and a partial-support marker. The import overlay is centred at 720 logical pixels.
- Make, model, lens and format for the picker come from the decoded RAW metadata carried by the load message. Off, Automatic and Chosen derive from saved options and profile hash. No panel code writes the file's lens name. Manual selection carries a hash and reports an empty selection.
- Both lens lists use the worker's compatibility predicate. Candidates are ranked by body, sensor format distance and revision, with a deterministic hash tie-breaker. Automatic caches both success and no match per resolver and import generation. The UI's background list uses the same ranking and labels the resolved profile. Lens entries do not appear in the Profile picker.
- Look Amount uses its own default on a new selection and retains the old amount for a repeated selection. Fixed looks expose 100% with a disabled slider. Live Amount changes render without appending history, and release commits once. Look base matching uses the ready camera list in the background. Prepared looks are shared by content hash and library generation.
- Hover has separate state used by the render request. Committed state survives a preview. Closing the picker, applying a choice, photo load, undo, redo and workspace changes restore the normal render. Existing render revision coalescing discards obsolete frames.
- Scans check cancellation while walking and classifying files. Import checks cancellation between entries, commits completed entries and allows resuming the same report without duplicate copies.

## Verification

Windows offscreen software window and native renderer, Vulkan RTX 4090. All commands from `luminexis`, offline. Debug tests use `RUST_MIN_STACK=67108864` after the first panels run overflowed the render worker's default debug stack. The final profiles test and settings test passed with `RUST_MIN_STACK=134217728`. Two Slint build-script access violations and one test-process access violation occurred during the runs. A conservative stack setting and a rebuilt UI allowed the subsequent runs to pass. No command timed out. No visible windows were opened.

- `cargo check --offline -p lx-app --tests` passed.
- `cargo test --offline -p lx-app --test panels --test profiles_panel -- --nocapture` passed the three panel phases (edit, restart, reset) after correcting the fresh-default assertion. The first RAW profiles test used the D750, which has no file lens name, so automatic matching correctly returned no match. The fixture now selects a named-lens RAW (Z 6_2). The subsequent profile test passed with 6,000 synthetic catalogue entries and the requested 16 captures.
- `cargo test --offline -p lx-app --lib profile -- --nocapture`: 10 passed, including automatic success/failure caching and body/format ranking, profile edit history and grouped mask/lens changes. Mask/creative parity maximum observed 1.3113022e-6, below the perceptual threshold.
- `cargo test --offline -p lx-library --test profiles`: 4 passed including cancellation and restart without duplicates.
- `cargo test --offline -p lx-semantic --lib transfer`: 16 passed.
- `cargo test --offline -p lx-profiles --test discover`: 8 passed.
- `cargo test --offline -p lx-app --lib settings`: 4 passed after updating the migration expectation for Light. The final `profiles_panel` test passed again (1 test, 57.50 s), including 65% default, fixed 100%, reselect preserving 140%, and manual and automatic lens modes. `lx-app --lib transfer` matched zero tests; the semantic transfer suite above exercises 16.

D750 SHA-256 before and after: `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665`. Z 6_2 SHA-256 before and after: `1B67D15817DBD4143A1F1089E2F09E319A2A2327C124E2643284509DD7621030`. The tests also hash every candidate RAW around loading. The import test hashes its original synthetic inputs.

## Speed

| Measurement | Limit | Observed |
|---|---:|---:|
| Picker open, 6,000 catalogue entries, UI thread | 100 ms | 0.15 ms |
| Search, five edits, UI thread | 16 ms/key | 0.02–0.04 ms |
| Automatic resolver repeated attachments of same revision | zero additional resolves | unit test: 100 cached failure reads, 100 cached success reads |
| Panel reorder software presentation (20 frames) | — | median 66.25 ms, p95 67.98 ms |

The 6,000-entry catalogue is mostly lenses. Search timings measure the callback and filtered row-model replacement. They do not include rendering or a catalogue with 6,000 searchable looks. The automatic open counter is present in the resolver under test configuration. The attached cache test checks the resolve closure count by rejecting an unexpected second call. A full live-slider catalogue-open assertion still needs an end-to-end worker test.

## Screenshots

`LX_PANEL_SHOTS=<folder>` makes the panel test save eight subjects at 100 % and 150 %. The picker, chooser, both profile states and the chosen lens were looked at after the last change to the layout.

## Performance guide section 9

- [ ] Full 1- and 8-worker parity before/after: UI changes, no new pixel kernel. Targeted grouped-mask parity passed at default threads.
- [ ] lx-vmath lanes and scalar comparison: no new kernel.
- [ ] Assembly calls: no new kernel.
- [x] No image-sized allocations added per frame, tile or band. Background list and immutable profile data use content keys.
- [ ] 1/32 thread whole-picture timing: UI work, no new picture loops.
- [x] Neutral lens Off skips automatic resolution. Cached look and lens attachments reuse existing renderer paths.
- [ ] Strip walk and halo: no new point or spatial kernel.
- [x] Existing stage keys for look and lens retained; targeted undo and grouped-mask tests passed.
- [ ] Fit exercised in offscreen app. Exhaustive region, Loupe, resized export, bands, crop, rotation and sensor cross-product not repeated here.
- [x] Existing GPU path used, no new dispatch or readback.
- [ ] Equal-work darktable CPU/GPU and memory timing: catalogue/UI task, no new photographic operation.

## Changes at integration

- **Profile ignored in Fit.** Without a shared graphics device, the sharpened Fit reused a stored picture whose key (`MappedKey`) named neither camera profile, look nor lens. The key and the one of the global-mask picture now hold `profiles::Chosen`. Found by a test that compares the picture before, during and after a preview.
- Lens lookup read and parsed every lens profile for each photo. It now uses `profiles/lens-index.txt` in the library, by content hash; only new files are read. 3,652 installed profiles, read in place: 0.66 to 2.0 s once, about 10 ms afterwards, same matches.
- A look made for a camera profile now selects that profile, so its contrast curve can be unticked.
- Proper tick boxes and chevrons, history names, change count, `Not applied:` notice, chooser opens at the current lens.
- Preview test: leaving by moving away, closing, undo or changing workspace brings the exact picture back.

## Remaining limits

- Arrow keys do not move inside the manual lens chooser.
- The native file dialog was not exercised offscreen, and there is none on macOS yet.
- Not run with real Adobe files through the panel, only the lens index was.

