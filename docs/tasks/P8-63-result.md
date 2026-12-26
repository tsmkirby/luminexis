# P8-63: GPU modules alone and JPEG exports with the file, against darktable

Added `gpu-modules` and `jpeg-export` to the P8-59 runner with the existing gate, machine checks, fault retry and resumable row journals. The drivers use the pinned darktable 5.6.2 DLL and the native production dispatches and export queue. Build and run commands are in [P8-63-notes.md](P8-63-notes.md).

## Results

RTX 4090, i9-13900K, run by the integrator outside the sandbox, seven alternating pairs, medians. Sol wrote the harness.

**RAW file to finished JPEG**, original size, quality 95, 4:4:4, sharpening off, ms (LUMINEXIS through its export queue):

| | darktable CPU | LUMINEXIS CPU | darktable GPU | LUMINEXIS GPU |
|---|---:|---:|---:|---:|
| D750 (24 MP) | 744 | 288 | 624 | 286 |
| D850 (45 MP) | 1,471 | 546 | 1,271 | 577 |
| X-T5 (40 MP) | 1,353 | 559 | 1,210 | 549 |

Peak process memory on the CPU: 1.0 against 1.8 to 1.9 GB (X-T5 0.9 against 1.7). Dedicated graphics memory: D750 1,815 against 1,872 MiB,
D850 1,782 against 1,946, X-T5 2,270 against 5,080 (measured before the smaller highlights scratch). Each process first exports another
photo, so the figures include that one.

Proof: the CPU JPEGs are the same picture (no pixel at a colour difference of 0.5, same-encoder check). On the GPU a JPEG comparison is not
usable: a difference below one 16-bit code can flip a quantized coefficient and change a block. darktable's own GPU and CPU JPEGs differ in
4,637 pixels for that reason. The GPU rows are proven before the encoder: our GPU and CPU exports as 16-bit TIFF differ by at most 1 of 65,535,
and our CPU JPEG equals darktable's.

**GPU modules alone**, data on the card, ms per call:

| Module | Photo, picture | darktable OpenCL | LUMINEXIS |
|---|---|---:|---:|
| Raw black/white point | D750, sensor | 0.555 | 0.399 |
| Raw black/white point | X-T5, sensor | 0.658 | 0.652 (level) |
| White balance | D750, sensor | 0.555 | 0.400 |
| White balance | X-T5, sensor | 0.733 | 0.646 |
| Exposure | D750, 1080p Fit | **0.031** | 0.041 |
| Input profile | D750, 1080p Fit | 0.772 | 0.052 |
| Color Calibration | D750, 1080p Fit | 0.396 | 0.061 |
| Color Balance RGB | D750, 1080p Fit | 1.168 | 0.998 |
| Sigmoid | D750, 1080p Fit | 0.388 | 0.041 |

Exposure alone is 0.01 ms behind. Workgroups along the rows gave 0.038 ms and were not kept. The whole Exposure step takes 6 ms against 22.

**Found and fixed on the way:** the highlights scratch had room for every sensor site in all three colours. A site has one colour, so the three
lists now share a block (`compact_base` in `highlights.wgsl`): D850 856 → 490 MB, same values bit for bit. First Fit at 1080p on the
D750: 952 → 775 MiB of graphics memory, 60 → 53 ms.

The benchmark needed three corrections: darktable's image allocator has no memory limit until a pipe claims a device
(`dt_opencl_check_tuning`), the repeat limit was too low for steps of 0.03 ms, and the GPU proof described above.

## Remaining work and blockers

- Opposed compute is blocked by shipped OpenCL's host accumulator read and reduction. Opposed chroma reuse has no corresponding native production dispatch because the cache retains the recovered mosaic.
- Demosaic replay still needs captured CFA phase, committed method, and matching Fit sampling or haloed export geometry. Fit finalscale lacks a separate equal-work dispatch.
- The remaining full-size point rows and 50% finalscale still need resident production halo-band replay. Color Output also needs a matched output profile and storage boundary.
- The default-sharpened JPEG rows need an equivalent darktable edit for Develop's combined Detail sharpening. Turning on darktable's demosaic capture switch alone changes the work.
- The Windows launchers reuse the existing UCRT64, gate, PSAPI and WDDM tooling. A macOS integrator needs a native darktable plug-in link and process peak counters in place of the Windows launcher and counters. The Rust hooks and offscreen example add no dependency or Windows API.

## Proposed STATUS and README text

Applied by the integrator.

Suites on the merged code: `lx-pipe` 173 passed, `lx-library` 40, `lx-app` 191.
