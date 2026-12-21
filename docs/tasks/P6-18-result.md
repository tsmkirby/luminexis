# P6-18 — Import window

**File → Import…**, the Library toolbar and **Ctrl+K → Import** open the same modal import workspace. Drop files or folders anywhere in the app, or use the file and multi-folder pickers. Folder recursion is optional. Mounted removable drives and volumes with DCIM are offered as sources. DCIM scans include its camera folders.

The preview provides capture-time and name sorting, per-photo ticks, All and None, and a selection count and byte-size summary. An unchanged catalogue identity uses the canonical path, size, modified time and content hash. The window hides these entries by default. RAW and JPEG companions in the same folder with the same stem and EXIF capture timestamp occupy one tile. The RAW/JPEG switch chooses the displayed member. Both new members are included when the tile is selected.

**Add in place** references the selected photos. **Copy to destination** expands both templates against the selected photos and shows an example. The simple variables are `{year}`, `{month}`, `{day}`, `{hour}`, `{minute}`, `{second}`, `{name}`, `{sequence}`, `{camera}` and `{ext}`. The corresponding darktable-style capture date/time, filename, extension, model and sequence forms are accepted, including `$(EXIF.YEAR)`, `$(FILE.NAME)`, `$(FILE.EXTENSION)` and `$(SEQUENCE[4,1])`. Date variables use capture wall time, with file modification time in UTC as the fallback when capture metadata is absent.

Copy reads source bytes, verifies the staged primary and optional backup with BLAKE3, and publishes them with no-clobber semantics. Existing same-content files of the same type within either destination satisfy that copy. A different file at a template-generated path produces a per-file issue. The catalogue refers to the verified primary path. Both modes write no sidecars. Cancellation during add-in-place rolls back catalogue updates. During Copy, completed verified files are catalogued and incomplete staged files are cleaned up. Closing the main window during an import requests cancellation and exits after the worker settles.

## Reference and implementation

The requested darktable source is in the sibling reference checkout at `C:/Dev/LUMINEXIS/spikes/s4_dt_build/src/src/`. The relevant behavior is in `libs/import.c` (preview extraction at 422–485, recursive enumeration and duplicate marking at 778–868, and selection controls at 2164–2180), `common/import_session.c` (folder and filename templates at 117–150, and collision handling at 245–309) and `common/variables.c` (EXIF date fields at 410–466 and filename, extension and sequence expansion at 679–725). The catalogue identity, content deduplication and verified backup follow the P6-18 requirements. Darktable's GTK controls, film rolls and collision renumbering are outside this implementation.

The import screen uses the app's Slint rendering path. It stages only the current preview page, prefers embedded previews and falls back to raster decode for JPEG/TIFF. Exiv2 writes a selected embedded JPEG or TIFF into private catalogue scratch without copying the entire RAW. A Nikon D750 probe produced a valid 113,808-byte embedded JPEG using the configured Exiv2 executable. Catalogue indexing, source enumeration, metadata and copy run on workers. The app composites the window with its existing Slint/wgpu backend, and the review harness uses Slint's offscreen renderer. No darktable bridge dependency or processing module was added. The change has no pixel algorithm, so darktable pixel-oracle parity and OpenCL throughput figures do not apply.

## Merge resolution

- `lx-library/src/metadata.rs` retains P6-18's embedded-preview selection and main's byte-stream staging into a newly created writable scratch file. This avoids carrying read-only source attributes into scratch. Exiv2's hidden-process creation flag is Windows-gated.
- `test-support/mod.rs` retains the `LX_TEST_SCRATCH` override, main's `CARGO_TARGET_DIR/test-tmp` fallback, and a workspace `target/test-tmp` default. The Windows path is made absolute without producing a verbatim prefix. Main's `run_isolated_with` remains available, and `run_isolated` delegates to it.
- The worktree has both conflict resolutions. The merge index still has the two unmerged entries for the integrator to stage. No tests or thresholds changed during conflict resolution.

## Verification

Run from `luminexis/` with `CARGO_BUILD_JOBS=4`, `CARGO_TARGET_DIR=D:/Dev-temp/luminexis/P6-18/target`, `CARGO_INCREMENTAL=0`, `CARGO_PROFILE_TEST_DEBUG=0`, `CARGO_PROFILE_DEV_DEBUG=0` and `CARGO_PROFILE_TEST_OPT_LEVEL=1`. Tests use the existing worktree runtime. Set `LX_TEST_SCRATCH` to the task's `target/test-tmp`, `LX_DATA` to `target/full-data` and `LX_IMPORT_REVIEW` to the task's `review/`. Cargo commands use task-local `TMP`, `TEMP` and `TMPDIR` for GCC. `LX_THREADS`, `RAYON_NUM_THREADS` and `OMP_NUM_THREADS` matched the requested worker count. Libtest ran one test at a time.

```powershell
cargo test --offline -p lx-app -p lx-library --no-fail-fast -- --test-threads=1 --nocapture
cargo test --offline -p lx-app -p lx-library --no-fail-fast --test import --test import_window -- --test-threads=1 --nocapture
cargo test --offline -p lx-app -p lx-library --no-fail-fast --test import --test import_window --test masks_native_controls -- --test-threads=1 --nocapture
```

The merged build finished in 4m 09s. Its full run (`D:/Dev-temp/luminexis/P6-18/merge-full.log`) passed 94 app tests and 30 library tests, with 17 existing ignored app cases. Both Native mask tests passed with their write-deny guards, as did GreyCard defringe, AI masks, sharpening and both naming expansion unit tests. The pre-merge edit-storage and slideshow timing failures cleared. Reopen p95 was 4.328 ms against a 20 ms gate, and crossfade p95 was 1.406 ms against the 60 fps gate. The existing Recycle Bin case reported `Access is denied. (0x80070005)` from the Windows shell at runtime and completed via its existing unavailable-environment handling.

The full run's SHA-256 manifests matched for all 1,727 input paths, including source photos, corpus files and both existing bridge DLLs. The review images are `D:/Dev-temp/luminexis/P6-18/review/import-add.png` and `D:/Dev-temp/luminexis/P6-18/review/import-copy.png`. The focused import cases cover file, folder, drop and DCIM paths, selection, grouping, catalogue identity, copy and backup, and preview and copy cancellation.

The full test binaries were built before the Exiv2 process flag was placed behind `cfg(windows)`. The focused runs rebuilt the final source. All five import cases passed at each worker count, and both Native mask tests passed again at eight workers. Both review PNGs matched SHA-256 across worker settings, and the post-focus SHA-256 manifest matched the original 1,727-path manifest. Logs are `merge-focus-1.log` and `merge-focus-8.log` in the task scratch root.

The initial debug-symbol build exceeded the storage budget and was stopped. Cargo removed 34.9 GiB of its artifacts before the compact build. The pre-merge masks suite wrote review screenshots to an ignored worktree folder, and those screenshots were moved to the task target after that run. The merged masks suite wrote its artifacts under the redirected task root. The `rustfmt --check` output covered existing GPS parsing and isolation command formatting outside the conflict hunks.

The task's `target/` is now 9.88 GiB (10,611,486,718 bytes). Generated test data, stale scratch and duplicate screenshots were removed. The empty `D:/Dev-temp/luminexis/P6-18/gcc-temp/Intel` directory remains after PowerShell `Remove-Item` reported access denied during cleanup. Builds and tests completed using the task-local temporary directory.

## Speed

Single-run elapsed wall time in the 1920 × 1080 offscreen import test on the shared host. The 10,000 synthetic JPEGs already existed when the scan timer started. Copy includes the post-import preview refresh and the Library snapshot update.

| Operation | Final focused, 1 worker | Final focused, 8 workers | Merged full run, 8 workers |
| --- | ---: | ---: | ---: |
| Preview scan, 10,000 JPEGs | 788.9 ms | 988.5 ms | 877.3 ms |
| Sort input plus software repaint during scan | 42.3 ms | 51.5 ms | 38.4 ms |
| Preview scan cancellation | 1.6 ms | 1.6 ms | 1.5 ms |
| Selected RAW + JPEG pair, verified primary and backup, plus refresh | 154.6 ms | 183.8 ms | 179.0 ms |

## Remaining items

- RAW files without an embedded JPEG or TIFF show a filename tile. Rendering photos without an embedded preview would require a suitable fast RAW decoder path.
- Cameras must expose a mounted filesystem. PTP/MTP-only devices require a Windows Portable Devices transport and a hardware test device.
- Native picker and physical card insertion were outside offscreen automation. The tests exercise the same source ingestion path with synthetic files, folders, drops and a DCIM root.
- The Windows picker and mounted-drive enumeration use the existing Windows crate behind `cfg(windows)`. The macOS counterparts would use `NSOpenPanel` and mounted removable-volume enumeration via Foundation, feeding the same import controller and source type. This Windows host has only the MSVC Rust target installed, so a macOS/Metal build and hardware verification require a macOS runner.

## Proposed STATUS row

| P6-18 | Import window | Select files, folders and mounted cards, review and tick previews, and add in place or make verified destination and optional backup copies with naming templates. |

## Proposed README text

Open **File → Import…**, choose **Import** in the command bar, or drop photos onto LUMINEXIS. Add files, folders or a mounted camera card and tick the photos to import. Use **Add in place** to catalogue them where they are, or **Copy to destination** to organise new copies with folder and filename templates. Copy mode can make a second verified copy in a backup folder.
