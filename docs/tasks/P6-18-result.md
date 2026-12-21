# P6-18 — Import window

**File → Import…**, the Library toolbar and **Ctrl+K → Import** open the same modal import workspace. Drop files or folders anywhere in the app, or use the file and multi-folder pickers. Folder recursion is optional. Mounted removable drives and volumes with DCIM are offered as sources. DCIM scans include its camera folders.

The preview provides capture-time and name sorting, per-photo ticks, All and None, and a selection count and byte-size summary. An unchanged catalogue identity uses the canonical path, size, modified time and content hash. The window hides these entries by default. RAW and JPEG companions in the same folder with the same stem and EXIF capture timestamp occupy one tile. The RAW/JPEG switch chooses the displayed member. Both new members are included when the tile is selected.

**Add in place** references the selected photos. **Copy to destination** expands both templates against the selected photos and shows an example. The simple variables are `{year}`, `{month}`, `{day}`, `{hour}`, `{minute}`, `{second}`, `{name}`, `{sequence}`, `{camera}` and `{ext}`. The corresponding darktable-style capture date/time, filename, extension, model and sequence forms are accepted, including `$(EXIF.YEAR)`, `$(FILE.NAME)`, `$(FILE.EXTENSION)` and `$(SEQUENCE[4,1])`. Date variables use capture wall time, with file modification time in UTC as the fallback when capture metadata is absent.

Copy reads source bytes, verifies the staged primary and optional backup with BLAKE3, and publishes them with no-clobber semantics. Existing same-content files of the same type within either destination satisfy that copy. A different file at a template-generated path produces a per-file issue. The catalogue refers to the verified primary path. Both modes write no sidecars. Cancellation during add-in-place rolls back catalogue updates. During Copy, completed verified files are catalogued and incomplete staged files are cleaned up. Closing the main window during an import requests cancellation and exits after the worker settles.

## Reference and implementation

The requested darktable source is in the sibling reference checkout at `C:/Dev/LUMINEXIS/spikes/s4_dt_build/src/src/`. The relevant behavior is in `libs/import.c` (preview extraction at 422–485, recursive enumeration and duplicate marking at 778–868, and selection controls at 2164–2180), `common/import_session.c` (folder and filename templates at 117–150, and collision handling at 245–309) and `common/variables.c` (EXIF date fields at 410–466 and filename, extension and sequence expansion at 679–725). The catalogue identity, content deduplication and verified backup follow the P6-18 requirements. Darktable's GTK controls, film rolls and collision renumbering are outside this implementation.

The import screen uses the app's Slint rendering path. It stages only the current preview page, prefers embedded previews and falls back to raster decode for JPEG/TIFF. Exiv2 writes a selected embedded JPEG or TIFF into private catalogue scratch without copying the entire RAW. A Nikon D750 probe produced a valid 113,808-byte embedded JPEG using the configured Exiv2 executable. Catalogue indexing, source enumeration, metadata and copy run on workers. The app composites the window with its existing Slint/wgpu backend, and the review harness uses Slint's offscreen renderer. No darktable bridge dependency or processing module was added. The change has no pixel algorithm, so darktable pixel-oracle parity and OpenCL throughput figures do not apply.

## Verification

Run from `luminexis/` with `CARGO_BUILD_JOBS=4`, `CARGO_TARGET_DIR=D:/Dev-temp/luminexis/P6-18/target`, `CARGO_INCREMENTAL=0`, `CARGO_PROFILE_TEST_DEBUG=0`, `CARGO_PROFILE_DEV_DEBUG=0` and `CARGO_PROFILE_TEST_OPT_LEVEL=1`. Tests use the existing worktree runtime. Set `LX_TEST_SCRATCH` to the task's `target/test-tmp`, `LX_DATA` to `target/full-data` and `LX_IMPORT_REVIEW` to the task's `review/`. Cargo commands use task-local `TMP`, `TEMP` and `TMPDIR` for GCC.

```powershell
cargo test --offline -p lx-app -p lx-library --no-fail-fast -- --test-threads=1
cargo test --offline -p lx-app -p lx-library --no-fail-fast --test import --test import_window -- --test-threads=1 --nocapture
```

The initial compact full run passed 90 app tests and all 30 library tests. One app test failed, with its 1920 × 1080 slideshow crossfade at 37.413 ms p95 against the 60 fps gate. The app suite reported 17 pre-existing ignored cases. The two review images are `D:/Dev-temp/luminexis/P6-18/review/import-add.png` and `D:/Dev-temp/luminexis/P6-18/review/import-copy.png`. All five focused import cases passed at `LX_THREADS=1` and at `LX_THREADS=8`. They cover file, folder, drop and DCIM paths, selection, grouping, catalogue identity, copy and backup, and preview and copy cancellation. Both import review PNGs matched SHA-256 across worker settings.

The initial debug-symbol build exceeded the storage budget and was stopped. Cargo removed 34.9 GiB of its artifacts before the compact build. Existing masks-suite tests write review screenshots to a hard-coded ignored worktree folder. Those screenshots were moved to the task target after the run.

## Speed

Single-run elapsed wall time at each worker setting in the 1920 × 1080 offscreen import test on the shared host. The 10,000 synthetic JPEGs already existed when the scan timer started. Copy includes the post-import preview refresh and the Library snapshot update.

| Operation | 1 worker | 8 workers |
| --- | ---: | ---: |
| Preview scan, 10,000 JPEGs | 1,969.7 ms | 2,814.2 ms |
| Sort input plus software repaint during scan | 73.0 ms | 119.6 ms |
| Preview scan cancellation | 6.2 ms | 3.1 ms |
| Selected RAW + JPEG pair, verified primary and backup, plus refresh | 1,005.8 ms | 380.8 ms |

## Remaining items

- RAW files without an embedded JPEG or TIFF show a filename tile. Rendering photos without an embedded preview would require a suitable fast RAW decoder path.
- Cameras must expose a mounted filesystem. PTP/MTP-only devices require a Windows Portable Devices transport and a hardware test device.
- Native picker and physical card insertion were outside offscreen automation. The tests exercise the same source ingestion path with synthetic files, folders, drops and a DCIM root.

## Proposed STATUS row

| P6-18 | Import window | Select files, folders and mounted cards, review and tick previews, and add in place or make verified destination and optional backup copies with naming templates. |

## Proposed README text

Open **File → Import…**, choose **Import** in the command bar, or drop photos onto LUMINEXIS. Add files, folders or a mounted camera card and tick the photos to import. Use **Add in place** to catalogue them where they are, or **Copy to destination** to organise new copies with folder and filename templates. Copy mode can make a second verified copy in a backup folder.
