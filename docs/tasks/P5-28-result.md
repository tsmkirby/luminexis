# P5-28 result: darktable vs GreyCard overlap reports

## Done

- Added five source-based feature reports: [dehaze](../design/overlap/dehaze.md), [defringe](../design/overlap/defringe.md), [chromatic aberration](../design/overlap/chromatic-aberration.md), [crop and perspective](../design/overlap/crop-perspective.md), and [heal and clone](../design/overlap/heal-clone.md).
- Added the owner-ready [summary table](../design/overlap/SUMMARY.md). Prior decisions remain untouched.
- Read the requested local inventories and porting/bridge guidance, then inspected the darktable 5.6.2 iop source and GreyCard Rust/WGSL source at `C:\Dev\LUMINEXIS\spikes\...` (the named source trees are in the main checkout; this worktree's spike directories contain build artifacts only).
- Confirmed GreyCard and darktable headless executables exist. GreyCard CLI can independently enable dehaze and defringe; darktable-cli needs a module-enabled XMP/history/style for comparable output. No appropriate module-enabled sidecars were found in the available corpus.

## Verification evidence

- Source inventory commands: `rg -n ...` across the specified darktable module files and GreyCard core/GPU/edit sources; `Get-ChildItem` checks for binaries, source trees and corpus. Read-only inspection only.
- Confirmed command surfaces with `greycard.exe --help`, `greycard.exe develop --help`, and `darktable-cli.exe --help`; all returned successfully. These were help queries and did not read source photos.
- No build or test suite was run; this task requested comparative documentation, and no implementation code changed.
- No source photo was rendered or modified, so no photo hash run was needed. No generated image data was written.
- Source reading: darktable `hazeremoval.c`, `defringe.c`, `cacorrect.c`, `cacorrectrgb.c`, `crop.c`, `rotatepixels.c`, `ashift.c`, `retouch.c`; GreyCard dehaze/defringe/CA core and GPU modules, `geometry.rs`, `retouch.rs`, and associated source comments/notes.

## Speed table

| Feature | darktable measured | GreyCard measured | Static source assessment |
|---|---:|---:|---|
| Dehaze | Not measured | Not measured | darktable CPU/OpenCL; GreyCard GPU full-resolution apply with CPU reduced model and readback; synchronization may cost on previews |
| Defringe | Not measured | Not measured | both parallelizable; GreyCard two-pass reduction/apply with memory-heavy bands/readback |
| CA | Not measured | Not measured | inspected darktable raw and RGB modules have CPU paths and no `process_cl`; GreyCard raw path has a substantial GPU working set (source estimates 812 MiB at 45 MP) |
| Crop/perspective | Not measured | Not measured | both lend themselves to GPU resampling; automatic line detection/fit is setup work, with correctness harder than throughput |
| Retouch | Not measured | Not measured | darktable has OpenCL copy/fill/blend but iterative heal/wavelet passes; GreyCard uses local patches and may invoke learned inference for remove |

## Remaining items and blockers

- Produce matched side-by-side RAW crops for dehaze/defringe/CA. **Blocker:** no module-enabled darktable XMP/history/style is present in this worktree's corpus, and darktable-cli's help confirms it only applies edits supplied by XMP, library or style. A valid matched darktable edit stack must be prepared before output can be compared fairly.
- Produce geometry and retouch crops with identical guides, masks, sources and brush strokes. **Blocker:** requires explicit module/repair state in both applications; no shared test case or darktable retouch history is available.
- Benchmark both render paths on the same machine and resolution, including darktable OpenCL. **Blocker:** no matched operator renders or per-module timing fixtures were run in this report pass.
- Revisit confidence levels after those outputs exist; the current recommendations are source-and-product-fit assessments, not visual benchmark verdicts.

## Proposed STATUS row

| Darktable/GreyCard overlap review | Five decision-preparation reports complete; owner decision pending; comparative renders and timings not collected | See [P5-28](tasks/P5-28-result.md) |

## Proposed README text

LUMINEXIS evaluates overlapping photo-editing tools against darktable and GreyCard source implementations before selecting its native controls and rendering behavior. The overlap reports document algorithms, interaction models, known failure cases and parity considerations; product choices remain owner decisions.
