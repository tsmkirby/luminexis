# P6-03 Library implementation

## Stage 1 — filter index

The index reads present rows from SQLite, stores numeric columns and categorical membership bitsets, and supports typed terms and incremental decision updates. Stage-specific tests and subsequent performance measurements follow.

## Stage 1 measurement

Focused 50,000-photo debug test passed. Camera toggle 0.659 ms / counts included 0.769 ms; rating range 0.889 / 1.360 ms; ISO range 1.020 / 1.557 ms; free text 3.837 / 6.879 ms; edited 0.452 / 0.556 ms. These are index-only times (no Slint publication). Numeric/date density bins were subsequently implemented in Stage 6.

## Stage 2

Saved filter and ten-entry deduplicated recent filter records persist in the catalogue. Focused persistence test passed. UI integration was subsequently completed in Stage 6.

## Stage 3

The selection engine test passed; the lx-app model test passed across all four views, with Shift range, Ctrl toggle, select all and batch rating. Slint modifiers and selection count compile. Full offscreen regression followed in Stage 4 and Stage 6.

## Stage 4

Remove/undo and permanent deletion passed using disposable copies; RAW+JPEG and duplicate candidates, row removal and restored tags/edit links were verified. The Windows IFileOperation recycle path compiled. On this restricted session the global Recycle Bin item count did not increase and the drive-specific query returned HRESULT 0x80070005 (Access is denied). The test now also verifies fail-closed behavior before any shell delete when the drive bin cannot be queried; its inaccessible-bin branch passed, while the actual successful recycle branch remains unverified here. The full focused app offscreen Library test passed, including opening Delete confirmation from the keyboard and Enter cancelling by default, and the existing import and GPU checks.

## Stage 5

XMP import test passed, including XML namespace handling, rating 4, purple label, escaped keywords, source and sidecar hashes, unchanged file count and preservation of catalogue decisions on rescan. Sidecars are read by the Rust XML parser; Exiv2 embedded XMP read is also available through the metadata-reader interface.

## Stage 6 integration

The LibraryModel now uses the in-memory index for order and facet counts; the decision funnel is an independent AND group. The Slint strip exposes typed search, chips with count and NOT toggles, direct facet controls, Alt shortcuts, sort, named saves and recent presets. The filter state persists, and the river uses matching order only. The 50k model navigation test passed (693 ms initial load, 228 us scrub/layout mean). The first full focused offscreen integration passed including Alt+3, two active chips, filtered counts, select all, and opening/cancelling the recycle dialog. Both new offscreen images were generated and visually inspected. The complete lx-library suite passed 16 tests (including the fail-closed inaccessible-bin branch). Subsequent count and UI polish plus final app suite are in progress.

## Performance follow-up and final focused verification

The initial Slint filter callbacks (camera 18.395 ms, rating 7.542 ms, text 31.241 ms) were slower than the order-only timings. The index now caches up to 32 chip membership masks, invalidating decision masks on a decision change. Catalogue decision totals and colour-pending counts use bitset popcounts instead of full photo-map scans. Numeric and date facets use exact values or complete, bounded density bins. A high-cardinality range regression test verifies that bins cover every value and their counts agree with the corresponding typed terms.

50k debug measurement after the change (milliseconds, order / order with live counts):

- Rating >= 3: 1.000 / 1.556.
- Camera: 1.271 / 1.758.
- ISO >= 3200: 0.791 / 1.270.
- Free text: 3.235 / 3.719.
- Actual Slint accepted-search callback, including live counts and view publication request: camera 3.487, rating 1.622, free text 4.792. All measured filter actions meet the stated budgets. These do not include full software screenshot rendering or asynchronous GPU texture presentation.

Final focused offscreen artifacts (1920 x 1080), visually inspected:

- [Unified filter strip](../readme/library-filters.png)
- [Recycle confirmation, duplicate inclusion and Cancel focus](../readme/library-delete-dialog.png)

Final lx-library suite: 17 passed, zero failed. Final focused lx-app Library suite: 3 passed, zero failed, one pre-existing ignored. Before the performance-only revision, the complete lx-app suite exited 0 (45 passed, 0 failed, 8 pre-existing ignored). Exact final-source full app suite is running. Logs: target/p603-perf-verify-dcfe3fc1c45e4e91980a9003bc02c41a/{library.log,app-library.log} and target/p603-app-suite-3d97431ed86f41efa29622a3a08b32c5/run.log.

The offscreen test also verifies saved filter reopen, unknown field rejection, Alt+rating, Ctrl+A, Ctrl+Delete, Shift+Delete acknowledgement, confirmation cancellation, remove from catalogue with in-session undo, related-file choice, and original/copy hashes through import and Develop. Selection decision changes support grouped undo/redo. Removing waits for an in-flight thumbnail batch to finish before purging its catalogue/cache records.

Remaining acceptance limitation: the restricted Windows session denies access to query the local Recycle Bin (0x80070005). The test exercises the refusal branch, retaining the file and catalogue record; the positive bin-count assertion remains enabled when the OS bin is accessible. No real original was deleted. Full successful recycle behavior needs verification in a session with an accessible Recycle Bin. The selected-burst Develop roll retains its existing full-burst behavior exercised by the existing regression. The broader section 3 proposal's colour lasso, explicit aspect chip, independently disabled chips, starter preset bundle and interactive range endpoint nudge are outside the implemented six-stage core; numeric/date range terms, count density bars and Shift-drag on the River timeline are available.

## Final regression result

The final exact-source complete lx-app regression exited 0 (45 passed, zero failed, 8 pre-existing ignored). The lx-library complete run exited 0 (17 passed, zero failed), and the subsequent strengthened disposable pair/cache test passed, verifying a distinct-hash JPEG companion, exact duplicate, shared-thumbnail retention, orphaned-thumbnail deletion, undo of tags/edit links, and deletion of catalogue rows. Full app log: target/p603-final-verification-f628af4da19c4591b4d1b1f2fbc067a8/run.log.

Acceptance of actual Recycle Bin placement remains blocked by the OS access denial described above. The edited facet reflects persisted edit links in the existing catalogue edits table; the existing Develop history is in-memory and there is no separate persisted Develop edit payload store in this checkout. The tests cover linked edit rows and their removal/undo. No GUI windows opened, original/copy hashes passed, Cargo was offline with one target directory, CARGO_BUILD_JOBS=8, LX_THREADS=8 and LX_QUIET_CRASH=1. No Git commands were run. All requested source/artifact work was inside C:\Dev\LUMINEXIS-lib2, with disposable test scratch; the junctions were used only as existing read-only dependencies.
