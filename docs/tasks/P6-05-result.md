# P6-05 Saved edit history

## Design and implementation

Develop currently keeps a branch-preserving tree and a per-photo in-memory cache. The catalogue already tracks legacy edit links, source identity and removal undo. Saved history will use a separate per-photo tree and selected step, with a FIFO writer outside the Slint and render threads. The Library will read the selected saved state for edited thumbnails.

## Focused verification

The first offscreen restart run passed in three fresh Headless processes. It exercised one step per drag, saved branches, cross-session undo and redo, scrub preview, the Edited facet, and a Library thumbnail change. The SQLite tests also passed the v3 migration, v5 read-only open, truncated WAL, corrupt snapshot, and remove/undo/delete checks. The offscreen capture showed the selected saved step and its sibling branch.

Initial debug timing on 500 mixed edits measured 9.6 us p95 for the UI enqueue, 840.8 us p95 to acknowledge the background transaction, and 18.996 ms p95 to verify, decode, and rebuild the history. Follow-up work removed unnecessary decoding allocations and now renders the selected edit as the first Develop frame. Before is rendered on demand when the photo opens on an edited step.

The first full release pass exposed two v3 assumptions in the migration tests. The v1 test now expects the v4 schema, and the v2 metadata fixture drops the v4 tables before simulating a downgrade. Their existing metadata and migration assertions remain. The Library integration test also expects a Nikon filename, so the full rerun uses a disposable D750 copy under the original long filename.

The release timing test saved 500 mixed semantic states to the WAL catalogue. The UI-thread handoff measured 8.6 us p95. Background serialization, transaction, and status lookup measured 0.730 ms p95. Acknowledgement including channel delivery measured 0.782 ms p95. Reading and validating all 501 snapshots, including Opened, and rebuilding the branch graph measured 5.05 ms p95 over 12 reads through an existing connection. The reopen measurement isolates history work from RAW rendering.

## Done

- Catalogue schema v4 stores complete semantic edit snapshots as named, versioned data, with step labels, UTC timestamps, branch links, and a selected cursor. The shared native baseline can be referenced from the root. Checksums cover each immutable step and the current head. Newer SQLite schemas open read-only and report their version.
- Develop saves on a FIFO background writer using WAL with full synchronization. A drag commits once on release. Reopening renders the saved selection first and restores the Edit River, including redo choices and sibling branches. Before renders on demand.
- The Edited facet and Library thumbnails follow the selected saved edit. Selecting Opened clears the new history's Edited flag. Remove and undo carry the history with the photo record, and deleting the record cascades to its history. Versioned snapshots and step identities can support future named references and additional cursors.
- Both offline release suites passed with 79 passing tests and 12 existing ignores. The new tests cover restart, branch restoration, scrubbing, lazy Before, thumbnail and facet updates, WAL truncation, damaged snapshots and cursor, migration, and removal. SHA-256 matched before and after for all four corpus files and the staged D750. The restart test also compared the original and working copy and checked that no sidecar appeared.
- The 1920 × 1080 offscreen capture is [history-restored.png](../readme/history-restored.png). The full transcript is in `luminexis/target/p605-verified-suite.log`. No Git commands or GUI windows were used, and no command reached the ten-minute limit.

## Measured

- With 500 saved edits and the Opened step, p95 was **8.6 µs** for the UI enqueue, **0.730 ms** for the background write, and **5.05 ms** for loading and rebuilding the history. These measurements isolate persistence from photo rendering. The tested restore was inside the 20 ms budget.

## Open

- Windows denied access to the Recycle Bin with HRESULT 0x80070005. The tests verified that this leaves the source and history intact and that successful permanent deletion of a disposable copy removes its history.
- WAL recovery retains every completed transaction. A forced kill during a backlog can also discard steps still waiting in the asynchronous queue. The truncated-WAL test covers the interrupted transaction.
