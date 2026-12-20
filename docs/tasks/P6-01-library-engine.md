# P6-01: the Library, L1: the `lx-library` engine (owner request, 2026-12-19)

The Library is built here, not ported. Design: README §4 "The Library: a place, not a grid";
`prototypes/library-space.html`; `docs/library-ideation-terra.txt`. L1 is the engine and data model, fully
tested headless. L2 is the Slint UI (Time River, decks, culling, grid), in a later task.

Work in the worktree `C:\Dev\LUMINEXIS-library` (branch `library`).

## Hard rules

- **Originals are immutable.**
  - Open them read-only.
  - Never move, rename, write or touch them, and write no sidecars beside them.
  - Tests that read real files hash them before and after.
  - Import references files in place by default.
- **All state lives in the app's own store:** a per-user data directory, overridable with an env/config path for tests.
- No network.
- Offline crates only: `cargo --offline`, using what is in the local registry cache (for example `rusqlite`, `blake3`,
  `walkdir`, `notify`, `zune-jpeg`, `image`). Check that a crate and its dependencies are cached before relying on it.
- No GUI windows.
- No git.

## Scope (new crate `luminexis/crates/lx-library`)

1. **Catalogue store** (SQLite via `rusqlite` if the bundled build is cached; otherwise say what is missing):
   - Folders/roots, files and a photo record. A photo record holds:
     - content hash (BLAKE3 of the file, or of a stable prefix plus size, to detect moves);
     - path, size and mtime;
     - camera, lens, capture time with sub-second precision and timezone handling, exposure EXIF, dimensions and
       orientation.
   - Ratings 0–5, a pick/reject flag, colour labels and tags.
   - Edit-version pointers into the existing edit store (`lx-app` `edit.rs` / `revision.rs`): link to it, do not
     redesign it.
   - Schema versioning and migrations.
   - Crash-safe writes (transactions, WAL).
2. **Import/scan:**
   - Walk a folder and recognise RAW (the formats the darktable bridge reads), JPEG and TIFF.
   - Read metadata. Prefer the darktable bridge/exiv2 already linked; say what you used.
   - Incremental rescan: detect added, removed, modified and moved files by hash.
   - Optional live watch (`notify`).
   - Progress and cancellation.
3. **Thumbnails:**
   - Extract the embedded preview JPEG when present; otherwise render through the existing pipeline at small size.
   - Two sizes, about 256 px and about 1024 px long edge, cached in the app store, content-addressed and
     orientation-aware.
   - Parallel, with a bounded queue, and lazy (visible-first API).
4. **Sessions and bursts** (for the Time River and burst decks):
   - Group by capture time into days, then sessions (gap threshold), then bursts/brackets (sub-second gaps, same
     camera, exposure-bracket patterns).
   - Deterministic, documented thresholds, tested on synthetic timelines.
5. **Culling model** (keyboard-first, UI-agnostic):
   - A command API for rate, flag, reject, label, next/previous, and next-unrated within the current filter.
   - Undo/redo.
   - The decision-funnel filter: by rating, flag, label, camera/lens, date range and burst-collapsed.
   - Stable sort orders.
6. **Colour signature hook:** compute and store each photo's OKLab colour signature from its thumbnail, using
   `lx-chroma`'s existing analysis where it fits, for the later Colour Constellation. Similarity embeddings are out of
   scope (local AI is a later, opt-in task).
7. **Scale:**
   - A synthetic 50,000-photo catalogue test.
   - Import of metadata-only records, filter queries and session grouping must stay interactive. Report timings and
     propose budgets: for example, a filter query under 50 ms and next-unrated under 5 ms at 50k.

## Acceptance

- Unit and integration tests for every part above, run headless with `cargo --offline`.
- A small real-file test uses copies of a few corpus files under a temp dir. The corpus is read-only under
  `C:\Dev\LUMINEXIS\bench\work\corpus` and `spikes/s3_oracle/fixtures`. Hash originals before and after.
- Write `docs/tasks/P6-01-result.md` as you go: design choices, schema, thresholds, timings and what L2 needs from
  this API.
- Existing workspace tests still pass.
