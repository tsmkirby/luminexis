# P8-63 — source handoff

Added `gpu-modules` and `jpeg-export` to the P8-59 runner with the existing gate, machine checks, fault retry and resumable row journals. The drivers use the pinned darktable 5.6.2 DLL and the native production dispatches and export queue. Build and run commands are in [P8-63-notes.md](P8-63-notes.md).

## Verification and speeds

Source inspection only. **0 builds, 0 benchmark runs, 0 tests, 0 speed or memory samples.** The integrator owns the four commands in the notes. No original photo contents were read during authoring. The runner hashes originals and snapshots around each attempted row and checks for sidecars. The checkout's pre-existing `target/` holds 671,818,431 bytes (about 641 MiB). P8-63 created no scratch there and left no stale task output.

| Comparison | Planned | Eligible to attempt | Blocked in source | Measured speed |
| --- | ---: | ---: | ---: | --- |
| Resident GPU modules | 34 | 13 | 21 | Pending |
| RAW-to-JPEG, CPU and GPU | 18 | 6 | 12 | Pending |

The 13 GPU attempts cover rawprepare and temperature for both cameras and routes, plus the five D750 Fit points from exposure through sigmoid. There is no timing verdict for native output above 1e-5. The journal preserves darktable OpenCL's separate error against the darktable CPU anchor.

The six JPEG attempts cover the sharpening-off control for three cameras on both backends. The runner records total, phase estimates, metadata classes, encoded sizes, peak process memory and the observed coding envelope from the same RGB8 image.

## Remaining work and blockers

- Opposed compute is blocked by shipped OpenCL's host accumulator read and reduction. Opposed chroma reuse has no corresponding native production dispatch because the cache retains the recovered mosaic.
- Demosaic replay still needs captured CFA phase, committed method, and matching Fit sampling or haloed export geometry. Fit finalscale lacks a separate equal-work dispatch.
- The remaining full-size point rows and 50% finalscale still need resident production halo-band replay. Color Output also needs a matched output profile and storage boundary.
- The default-sharpened JPEG rows need an equivalent darktable edit for Develop's combined Detail sharpening. Turning on darktable's demosaic capture switch alone changes the work.
- The Windows launchers reuse the existing UCRT64, gate, PSAPI and WDDM tooling. A macOS integrator needs a native darktable plug-in link and process peak counters in place of the Windows launcher and counters. The Rust hooks and offscreen example add no dependency or Windows API.

## PERFORMANCE.md section 9

- Parity suite before/after at 1 and 8 workers — pending integrator, no kernel edits and no tolerance changes.
- CPU SIMD lane tests and NaN/−0 cases — existing kernels only.
- Assembly and `__mm256_` calls — existing kernels only, assembly generation outside this source handoff.
- Large allocations per frame, tile or band — replay buffer allocation and image upload precede the timer. Product-managed export allocations remain part of the file action.
- Serial whole-picture work and 1/32-thread comparison — no new production loops. Runs request the existing 32-worker configuration.
- Neutral skip — product behavior preserved. The P8-62 fixtures carry explicitly committed stages.
- Point fusion and neighbourhood halos — production encoders preserved. Rows that need a missing halo replay remain blocked.
- Stage hashes and edit-sensitive tests — existing production keys. CPU capture SHA-256 covers the footprint, parameters and pixels.
- Fit, detail, bands, cropped/rotated geometry and CFA matrix — this benchmark attempts Fit and the shared raw export prefix. Other coverage is listed above.
- App GPU twin and residency — timed module replay keeps the scene data on-device and checks results after the timed finish. JPEG uses the real offscreen worker.
- CPU, GPU and memory measured on the same work — pending integrator. No measured changes to propose for the guide.

## Proposed STATUS row

| P8-63 performance harness | CPU module and JPEG references from darktable 5.6.2 | Resident native GPU replay and offscreen export queue | Source handoff. Timings and parity results pending. |

## Proposed README text

The performance harness includes resident GPU stage replay and offscreen RAW-to-JPEG export comparisons against darktable 5.6.2. The benchmark handoff lists the currently comparable cases and their verification thresholds.
