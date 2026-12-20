# LUMINEXIS — engineering status

This page holds the detailed engineering status that used to live in the README: how closely each ported module matches
darktable, how fast it runs, and what remains. The README gives the short version.

**Reference:** darktable 5.6.2 (the shipped Windows build). **Test machine:** i9-13900K, RTX 4090.
**Timing image:** Leica M10 at full resolution (5976×3984) unless noted. Times are milliseconds, median of several runs.

## What "parity" means

A module is at parity when it meets all four of these:
1. its output is **identical** to darktable's shipped build (bit for bit, wherever darktable's own output is defined);
2. it gives identical output **at any thread count**;
3. it has a **GPU version** inside an agreed accuracy limit;
4. it runs **at least as fast as darktable at its best** (OpenCL where darktable has it).

## Module status

| Module | Exact on the CPU | GPU version | Speed vs darktable's best |
|---|---|---|---|
| exposure, sharpen, sigmoid | bit-exact | ✔ | 0.8 / 1.4 / 0.8 vs 16 / 50 / 16 |
| rawprepare, temperature | bit-exact | ✔ bit-exact | 0.58 / 0.34 vs 4 / 3 |
| colorin (matrix and ICC paths) | bit-exact | ✔ matrix path | 11.3 vs 18; ICC lookup-table path 150 vs 220 |
| colorout (matrix, LUT, ICC, soft proof, gamut check) | bit-exact | display encode | ICC lookup-table path 149 vs 167 |
| AgX | bit-exact (one case undefined in darktable) | ✔ | 0.81 vs 17 |
| channelmixerrgb | bit-exact | ✔ | 18.2 vs 35 |
| colorbalancergb | bit-exact | ✔ | 0.8 vs 18 |
| rgbcurve | bit-exact | ✔ | 0.8 |
| colorequal | bit-exact | ✔ | 87.6 vs 297 |
| Filmic rgb (incl. highlight reconstruction) | bit-exact | ✔ | 7.1 vs 22; reconstruction 158 vs 365 |
| Base curve (incl. exposure fusion) | bit-exact (one case undefined in darktable) | ✔ | 0.7 vs 18; fusion 19.7 vs 152 |
| toneequal | bit-exact, native Rust | ✔ bit-exact | GPU 5.3, CPU 66 vs 78 (CPU; darktable has no GPU path) |
| highlights (all seven modes) | bit-exact | ✔ | opposed (default) 7.3 vs 9; clip 0.36 vs 3; LCh 0.77 vs 3; inpaint 18 vs 40; segmentation 401 vs 426; Laplacian 687 vs 1,085 (clip 0.5) |
| RCD demosaic | bit-exact | ✔ bit-exact | 19.3 vs 43 |
| flip, crop, gamma | bit-exact | ✔ bit-exact | flip 0.9, crop 0.5 vs 17 / 11 |
| finalscale (4 resampling filters) | bit-exact | ✔ bit-exact | Lanczos3 (darktable's default) 2.0 vs 5; 61 MP 4.8 vs 9 |
| X-Trans demosaic (all modes) | bit-exact (FDC: darktable's single-thread result) | ✔ bit-exact (1-pass, 3-pass, VNG) | X-T5 40 MP: 1-pass 94 vs 210; 3-pass 350 vs 356; VNG 7.6 vs 65 |
| lensfun 0.3.4 library (foundation for lens correction) | bit-exact vs the shipped DLL (full database, every model) | n/a (library) | geometry + subpixel at 1080p 14.9 vs 27.3 (DLL) |
| local contrast (local Laplacian, bilateral) | bit-exact | not yet | CPU **77** vs 309 (darktable CPU) and 82 (OpenCL); bilateral **31** vs 65 / 34 |
| shadows and highlights (Gaussian, bilateral) | bit-exact | not yet | Gaussian CPU 181 vs 212 (darktable CPU) and 73 (OpenCL); bilateral **52** vs 136 / 56 |

Every CPU port is multithreaded (`ports/lx-par`) without changing a single output bit.

**Notes on darktable's own behaviour found while porting:**
- **Undefined cases:** a few darktable cases are undefined. For example, Base curve with two curve nodes at the same
  x reads an unwritten table. These cases are documented and excluded with evidence.
- **Thread-count dependence:** darktable's Base curve exposure fusion and toneequal's zero-feathering case depend on
  how many threads darktable used. The ports reproduce darktable's 32-thread results.
- **A race:** darktable's multi-threaded highlight segmentation recovery has a data race. The port matches its
  deterministic single-thread result.
- **X-Trans FDC:** darktable's Frequency Domain Chroma gives different output at different thread counts, because
  each worker reuses scratch memory across tile rows. As with highlight segmentation, the port will follow darktable's
  single-thread result.

## Open items

- **Speed:** every ported module is now at least as fast as darktable's best. The highlights "opposed" time is
  measured on a real decoded mosaic (`examples/gpu_bench_p474.rs`), because the main GPU benchmark does not yet feed
  raw mosaics.
- **Soft proofing:** it is exact, but takes about 390 ms on the CPU. A GPU preview path is planned for interactive
  use.
- **X-Trans demosaic:** every mode is exact on the CPU, Markesteijn 1-pass, 3-pass and VNG have bit-exact GPU versions,
  and Fujifilm X-Trans files render through the native pipeline (the X-T5's default render matches darktable bit for
  bit). Open: GPU versions of FDC and dual demosaic; a first Fit render of the X-T5 that takes about 2.1 s; and a
  small difference from darktable for 3-pass at reduced preview sizes (506 of 6.8 million values, at most 3.5e-4).
- **Local contrast and shadows and highlights:** exact on the CPU. Both bilateral modes now share one parallel grid
  (`ports/lx-bilateral-grid`) and beat darktable's CPU. Local Laplacian on the CPU now matches darktable's OpenCL time.
  GPU versions are still needed for the other modes to match darktable's OpenCL times.
- **Port reference data:** the new ports' generated oracle data lives in each crate's ignored `target/` folder rather
  than the shared `ports/fixtures` store used by the earlier ports.

## Known issues

- **Intermittent headless access violation:** GraphicsMagick has reported crashes in Library, panel-restart and
  screenshot tests. Its process-wide handler can report faults in other modules. Two real causes were found and fixed
  (concurrent darktable initialisation, and offscreen windows keeping render workers alive after closing). The
  original fault has not recurred, but its exact site was never captured.
- **Slow "no advice" searches:** advice appears 0.4–0.8 s after opening a photo, including the first photo after
  launch. When a chosen relationship has no safe suggestion, the search can still take 1.7–2.1 s to conclude that
  (Leica M10 with Square), because each rejected candidate is rendered and measured.

- **Edit history save queue:** saves are written in the background (0.7 ms each). If the app is killed while several
  steps are still queued, those queued steps can be lost; completed writes always survive.

## The one C dependency

`luminexis/crates/lx-cms` wraps Little CMS 2.20 (the version darktable uses) for ICC colour management: lookup-table
profiles, black-point compensation, soft proofing and gamut checking.
- It is the only C library in the editor.
- A pure-Rust replacement is planned.

## How exactness is achieved

See `docs/PORTING.md`:
- Every module is ported from darktable's source and checked against the **shipped** darktable binary.
- Where darktable's compiler reorders arithmetic or uses vector and approximate instructions, the port reproduces
  that from evidence (disassembly, compiler dumps, hardware tables).

The efficiency baseline is in `docs/bench/BASELINE.md`. Per-module dossiers are in `docs/ports/`, and task records in
`docs/tasks/`.
