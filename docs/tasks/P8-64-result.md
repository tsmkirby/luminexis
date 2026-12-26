# P8-64: folder scan memory and Mixer drags on the CPU

## Folder scan and in-place import

Each worker held one whole RAW file, up to 32 at a time. All reads of whole photos in a scan, an import preview and an in-place import now
share a limit of 768 MB (`parallel::ReadBudget`; a larger single file waits until it is alone).

69 RAW files, 2.6 GB, in the file cache, median of five, `lx-library/examples/scan_speed.rs`, same catalogue hash in every run:

| Limit | Scan | Peak memory |
|---|---:|---:|
| none (before) | 231 ms | 1,380 MB |
| **768 MB** | 234 ms | 810 MB |
| 512 MB | 264 ms | 541 MB |
| 256 MB | 332 ms | 272 MB |

In-place import: 245 → 240 ms, 1,397 → 815 MB. Memory-mapped files were not used: a read error on a card or network drive would end the
program.

**Also fixed:** one photo with unreadable metadata (found with a Sigma X3F) made the whole folder scan fail. It is now left out and named in the
message, as the import dialog does. A photo that is already in the Library keeps its record. Test: `an_unreadable_photo_does_not_stop_its_folder`.
Still open: unreadable XMP (sidecar or embedded) of a new photo ends the whole scan or import with a message.

## Mixer on the CPU

- The steps of one Mixer drag keep what the band sliders do not change: the picture in HSB, its smoothed saturation, the smoothed guide colours
  and their covariance (`process_kept`).
- Every step mapped fresh memory for up to a dozen planes, and grew reused planes with a serial fill. The working memory now lives as long as
  the drag (`Work`), for all renders with a Mixer edit. It is released a second after the last request, and right after pictures above 8 MP.
- Bit-identical to the plain call: `tests/kept.rs`, 15 changes in 4 sizes, twice each, and the shipped-object fixtures.

Mixer module alone, 32 threads, ms per step (`examples/drag_speed.rs`):

| Size | Before | Upstream edit with a Mixer edit | Mixer drag |
|---|---:|---:|---:|
| 1169×782 | 43 | 25 | 10.6 |
| 2512×1680 | not measured | 126 | 56 |

Whole actions against darktable 5.6.2, equal pictures, seven alternating pairs, D750, median ms (new cases `mixer` and `exposure-with-mixer`):

| | 1080p CPU | 1080p GPU | 4K CPU | 4K GPU (judged by darktable's CPU picture) |
|---|---:|---:|---:|---:|
| Mixer drag | 125.2 → 24.7 | 115.6 → 19.5 | 578.6 → 121.1 | 207.2 → 65.2 |
| Exposure drag with a Mixer edit | 132.3 → 50.3 | 115.8 → 19.6 | 598.5 → 244.1 | 208.6 → 65.5 |

In the app, CPU engine, 1169×782, input to painted frame, median: Mixer slider 64 → 32 ms, colour strip 63 → 31, colour touch 63 → 28, exposure unchanged.

Suites: `lx-library` 39 passed, `lx-pipe` 173, `lx-app` 191 (one deliberate FAILED line of the crash-report test), Mixer port 10.
