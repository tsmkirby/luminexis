# P3-07c — GreyCard scene/display-side sourcing

| Piece | GreyCard file | Origin | Departures from darktable | Recommendation | Cost (person-days) |
|---|---|---|---|---|---|
| DNG warp | C/develop/warp.rs:1 | DNG opcode spec | Composes inverse maps, bilinear read | BORROW-GC | 3–5 |
| Edit geometry | R/geometry.rs:1, E/geometry.rs:159 | GreyCard | Own projective transform and Catmull–Rom sampler | PORT-DT | 5–9 |
| Lens | C/develop/lens.rs:1, N/db.rs:113 | Lensfun models, GreyCard matching and resampling | Own XML/matching and cubic sampler | PORT-DT | 8–13 |
| Defringe | C/develop/defringe.rs:5 | RawTherapee, adapted | OKLab, hue windows and different sampling | BORROW-GC | 5–8 |
| Masks | E/mask.rs:167, R/finish.rs:555 | GreyCard | Shared finish weights instead of per-module blend | BUILD | 8–14 |
| Retouch | C/develop/retouch.rs:1 | GreyCard | Frequency-separation heal instead of Laplace solve | REFERENCE-GC | 5–9 |
| Local contrast | C/develop/local_contrast.rs:1 | GreyCard, guided filtering | Three log-luma bands instead of bilateral/local Laplacian | PORT-DT | 7–12 |
| Dehaze | C/develop/dehaze.rs:14 | darktable, adapted | Reduced luma-guided model and fixed floor | PORT-DT | 7–11 |
| Sharpen | C/develop/sharpen.rs:1, R/output_sharpen.rs:1 | No like-for-like GreyCard stage | Capture deconvolution and export unsharp mask occupy different slots | PORT-DT | 1–3 |
| Capture sharpening | C/develop/sharpen.rs:6 | RawTherapee, adapted | Post-matrix pedestal, border and clip policy | PORT-DT | 9–15 |
| Finish exposure | R/finish.rs:1064 | GreyCard | Source baseline and weighted EV before other finish ops | PORT-DT | 1–3 |
| Finish contrast | R/finish.rs:2189 | GreyCard | Per-channel scene power before display formation | PORT-DT | 4–7 |
| Finish tone shifts / equalizer | R/finish.rs:712, 2189 | GreyCard | Frame-relative range and reduced guide, shared RGB gain | PORT-DT | 8–13 |
| Finish colour mixer | R/finish.rs:1447 | GreyCard | OKLab hue bands, no equivalent CAT16 pass in this operator | PORT-DT | 11–18 |
| Finish grading | E/grading.rs:89, E/curve.rs:345 | GreyCard | OKLab wheel shifts and baked curves | PORT-DT | 4–8 |
| Finish point curves | R/finish.rs:1147 | GreyCard | Encoded lookup and bounded domain | PORT-DT | 2–5 |
| Finish look tables | C/lut.rs:238, R/finish.rs:1175 | GreyCard | Post-display table, explicit convention and compatibility gate | BORROW-GC | 4–7 |
| Finish output sharpen | R/output_sharpen.rs:1, V/viewport.wgsl:2440 | GreyCard | Soft-knee encoded-luma sharpen at delivery size | BORROW-GC | 5–9 |
| AgX | R/agx.rs:13, V/viewport.wgsl:2988 | darktable, Blender, OpenColorIO | Fixed Blender-style formation and Punchy grade | PORT-DT | 8–12 |
| Default display curve | R/finish.rs:2471, E/sections.rs:19 | GreyCard ACES-fit variant | Independent channels and baseline-bound white | REFERENCE-GC | 1–2 |
| Output ICC / soft proof | R/export/file_profile.rs:193, V/display.rs:227 | GreyCard and Little CMS | Restricted export profile reader and sampled monitor/proof table | BUILD | 7–12 |
| OKLab output gamut | R/gamut.rs:253, V/viewport.wgsl:3233 | GreyCard | Destination-dependent chroma roll and rail | BORROW-GC | 6–10 |
| Export resize / reduce | R/lanczos.rs:1, R/reduce.rs:1 | image-rs and GreyCard | Unbounded float Lanczos3, separate integer box reduce | BORROW-GC | 3–6 |
| GPU plumbing / twins | G/plumbing.rs:1, G/memory.rs:1, G/transfer.rs:1 | GreyCard, wgpu | WGSL and staged transfers with CPU fallback | REFERENCE-GC | 6–10 |
| Stage list / layer test | W/stages.rs:1, C/../tests/layering.rs:1 | GreyCard | Resolved plans per purpose and enforced dependency graph | REFERENCE-GC | 4–7 |
| Kept points / file reads | W/walk.rs:644, C/kept.rs:1 | GreyCard | Prefix checkpoints plus a separate scoped I/O cache | REFERENCE-GC | 5–9 |
| Scopes | V/scope.rs:1, V/scope.wgsl:1 | GreyCard | Encoded export tap and weighted bins | BORROW-GC | 4–7 |
| Camera colour match | M/lib.rs:1 | GreyCard and its Python reference | RAW/JPEG style fit and residual cube | BORROW-GC | 8–14 |
| Lightroom / XMP import | I/lightroom.rs:1, I/xmp.rs:1 | GreyCard interoperability | Heuristic Adobe translation and GreyCard sidecar semantics | BORROW-GC | 5–9 |
| Library index | L/lib.rs:1, L/index.rs:258 | GreyCard and SQLite | Rebuildable file/sidecar index with hash-based move tracking | BUILD | 10–16 |
| Tone touch and OKLab grading | R/finish.rs:712, E/grading.rs:101 | LUMINEXIS design proposals | Versioned controls for perceptual editing | BUILD | 5–8 tone touch, 10–16 grading prototype |

## Evidence and rating conventions

GreyCard paths below use `spikes/s5_greycard/src/crates/greycard-<crate>/src/` with aliases **C** core, **N** lens, **E** edit, **R** render, **V** viewport, **G** gpu, **W** engine, **M** match, **I** edit-io and **L** library. `../tests/` is relative to that crate's source directory. **D** is `spikes/s4_dt_build/src/src/`. **LX** is `luminexis/crates/`. **DT** means darktable and **RT** means RawTherapee.

Ratings describe GreyCard as a source for each task. Fidelity rates compatibility with the named oracle or, for non-rendering infrastructure, the intended LUMINEXIS contract. Quality rates the design and the strength of its source evidence. Engineering rates portability and testability. Licence rates clarity of provenance. Strategy rates value to LUMINEXIS. Costs estimate one engineer's scoped implementation or integration plus first validation. Reference-only rows estimate applying the pattern or evaluating the comparison. Costs overlap where work shares fixtures or plumbing. This is a static review. Numerical DT/RT parity, comparative image quality, runtime performance and any test execution are **unverified** unless specifically identified as previously reported project results.

GreyCard core, render and GPU declare GPL-3.0-or-later at `C/../Cargo.toml:5`, `R/../Cargo.toml:5` and `G/../Cargo.toml:5`. Other GreyCard rows use the project-level licence and attribution review in `docs/phase0/S5-greycard.md:9–17`. Per-file upstream exceptions appear below. Record lifted code and preserved upstream notices in `docs/THIRD_PARTY.md:3`. Complete per-file provenance and fixture redistribution rights are **unverified**. Engineering notes distinguish CPU/WGSL test sources from external oracles. Where no twin or FFI is cited, its presence and the full transitive unsafe surface are **unverified**.

File size helps explain the cost split. Finish and its viewport shader span 8,472 and 3,352 lines including tests/comments where present (`R/finish.rs:1–8472`, `V/viewport.wgsl:1–3352`). Lanczos and reduce together span 398 lines (`R/lanczos.rs:1–242`, `R/reduce.rs:1–156`). The three named GPU helpers total 893 lines (`G/plumbing.rs:1–233`, `G/memory.rs:1–246`, `G/transfer.rs:1–414`). A literal `unsafe` search found no matches in the surveyed Rust pixel kernels, GPU, lens, match, edit-I/O or library source directories. Native dependency and transitive safety remain **unverified**.

LUMINEXIS currently has the live DT bridge and pre/post taps (`LX/lx-dtbridge/src/engine.rs:343`), semantic composition (`LX/lx-semantic/src/lib.rs:367`) and the Rust sRGB display path (`LX/lx-app/src/display.rs:41`). The default bridge pipe and optional panel modules are listed in `docs/tasks/P3-04-inventory.md:16–58`. Use the more recent port status in `docs/MIGRATION.md:21–30`. For uncovered pieces below, “bridge/planned” means a DT counterpart can inform this work, or the LX feature is a proposal. It does not assert that the current UI enables the module.

### Geometry, local processing and detail

**DNG warp**

- Fidelity **med**. GreyCard traces consecutive OpcodeList3 WarpRectilinear/2 maps back to one read, clamps edges and uses bilinear sampling. DT's embedded DNG lens branch has a separate mapping and configurable interpolation (`C/develop/warp.rs:1–15, 91–198`, `D/iop/lens.cc:2108, 2308, 2750–2808`). LX equivalent is bridge lens/crop where configured (`docs/tasks/P3-04-inventory.md:54–56`).
- Quality **med**. One read avoids cumulative resampling, with potential softness and edge differences from the bilinear kernel (`C/develop/warp.rs:10–15, 198`).
- Engineering **high**. Isolate the slice-based kernel from raw active-area/placement handling. CPU tests cover the same file (`C/develop/warp.rs:24–51, 91, 250–409`).
- Licence **med**. Preserve GreyCard GPL and check the DNG notice and opcode provenance before lifting (`C/develop/warp.rs:1–15`, `docs/phase0/S5-greycard.md:17`).
- Strategy **med**. A profile-independent opcode path is useful for an explicitly specified DNG mode.
- **BORROW-GC** the opcode kernel for that mode. Validate identity, active area and scale, plane-specific CA, composed maps and edges against DNG reference fixtures. Compare the DT embedded-lens result on matching DNGs before claiming compatibility.

**Edit geometry**

- Fidelity **low**. GreyCard combines straighten, keystone and crop in its geometry model and samples with Catmull–Rom when transformed. DT uses the ashift homography and configured warp interpolation, with crop in its own module (`E/geometry.rs:159–166, 449–491`, `R/geometry.rs:1–3, 112–142`, `D/iop/ashift.c:755–769, 1092–1106`, `D/iop/crop.c:594`). LX counterpart is the bridge crop/geometry path (`docs/tasks/P3-04-inventory.md:56`).
- Quality **med**. Exact pixels for an untransformed crop and one resample for transformed geometry are good properties. Border coverage and ringing remain relevant (`R/geometry.rs:1–3, 189–212, 485–546`).
- Engineering **med**. The CPU geometry consumes `WorkingImage` and the edit geometry type; the shader has its own source-coordinate and cubic helpers (`R/geometry.rs:112–142`, `V/viewport.wgsl:1952, 2421`).
- Licence **med**. GreyCard render GPL applies to its resampler (`R/../Cargo.toml:5`).
- Strategy **high**. Pixel and mask alignment are part of reference compatibility.
- **PORT-DT** the geometry on the compatibility path. Test transformed points, crop and ROI bounds, interpolation settings, mask alignment and identity. Reuse the inverse-map test idea for native tools.

**Lens**

- Fidelity **low**. GreyCard parses Lensfun XML and matches lens names itself, then uses its own cubic tap for correction. DT asks the Lensfun modifier and uses the configured warp interpolation (`N/db.rs:113–171`, `N/matching.rs:222–262`, `C/develop/lens.rs:485–528`, `D/iop/lens.cc:1072–1130`). LX equivalent is the bridge Lensfun module (`docs/tasks/P3-04-inventory.md:54`).
- Quality **med**. Fusing correction into one resample is useful. Wrong lens selection or a different edge kernel can outweigh that advantage (`C/develop/lens.rs:1–21, 427–528`, `N/matching.rs:234–262`).
- Engineering **med**. `WorkingImage`, matching/database code and sampler are separate concerns. The GPU comparison checks agreement while allowing exceptional border pixels (`C/develop/lens.rs:427`, `G/lens.wgsl:1`, `G/../tests/lens.rs:51–137`).
- Licence **med**. Lensfun calibration data has its own CC BY-SA notice and download workflow (`N/store.rs:22–26, 190`).
- Strategy **high**. Calibrated lens selection and geometry are compatibility work.
- **PORT-DT** the Lensfun path using the same database snapshot and modifier settings. Check selected profile IDs, TCA coordinates, radial gains, scale, projection, interpolation and full-frame versus ROI edges. Use GreyCard's WGSL as a dispatch reference.

**Defringe**

- Fidelity **low**. GreyCard ports RT's chroma-deviation method into OKLab and uses purple/green hue windows. DT uses CIELAB and Fibonacci sample lattices (`C/develop/defringe.rs:5–40, 175–192`, `D/iop/defringe.c:179–200`). LX comparison is the optional DT module via the bridge.
- Quality **med**. Hue targeting can spare unrelated saturated edges, while the changed colour space and hue model change pixel selection (`C/develop/defringe.rs:16–40, 175–192`).
- Engineering **high**. Options and a mutable `WorkingImage` form a bounded interface. WGSL comparisons cover defaults, radius and thresholds (`C/develop/defringe.rs:198, 352`, `G/defringe.wgsl:1`, `G/../tests/defringe.rs:79–171`).
- Licence **high**. RT's Martinec/Weyrich attribution and GPL-3.0-or-later are explicit (`C/develop/defringe.rs:5–8`).
- Strategy **med**. Worth an opt-in axial-CA tool evaluated independently of lateral lens correction.
- **BORROW-GC** for the separate tool. Compare RT and DT on the same fast-lens frames and chromatic edge ramps. Measure residual fringe, legitimate colour loss, neutral edges and preview/export agreement.

**Masks**

- Fidelity **low**. DT produces drawn/parametric masks and applies opacity in each module's blend. GreyCard shares local weights inside finish, with range samples obtained separately and a shader evaluating mask shapes (`D/develop/blend.c:591–633`, `R/finish.rs:555–588, 1066–1081, 2751–2818`, `V/viewport.wgsl:1449–1567`). LX local scope is deferred (`docs/ui/CONTROLS.md:122`).
- Quality **med**. An explicit sampling tap gives a stable basis for local colour/luminance selections during finishing edits. Coverage still needs seam and coordinate checks (`R/finish.rs:2751–2818`, `V/viewport.wgsl:1449–1567`).
- Engineering **med**. Render-side coverage is entangled with edit shapes and baked locals, with CPU/GPU range-mask checks in the viewport suite (`E/mask.rs:167`, `R/finish.rs:555–588`, `V/render/tests.rs:949–987`).
- Licence **med**. The reviewed pipeline shape, raster sampling and blending code is covered by the GreyCard review. Imported raster or model assets are outside this evaluation (`E/mask.rs:167`, `docs/phase0/S5-greycard.md:9–17`).
- Strategy **high**. Mask identity, order and scoped controls belong to the LX edit model (`docs/ui/DEVELOP-UI.md:50–52`).
- **BUILD** coverage and a stable range-sampling tap. Preserve DT module blending when executing DT compatibility edits. Validate analytic shapes, feather and combine order, overlap, transformed coordinates and tiled/full-frame agreement.

**Retouch**

- Fidelity **low**. GreyCard clones or combines source texture with destination low frequencies measured around the patch. DT retouch uses wavelet layer dispatch and solves a masked Laplacian on the source/destination difference for heal (`C/develop/retouch.rs:1–6, 119–171, 232`, `D/iop/retouch.c:3528–3562, 3756`, `D/common/heal.c:354–377`). LX equivalent is bridge/planned local tools (`docs/ui/DEVELOP-UI.md:50–52`).
- Quality **med**. Ring-based colour estimation can limit contamination from a blemish, with potential mismatch on gradients and at patch boundaries (`C/develop/retouch.rs:85–110, 119–171`).
- Engineering **med**. `Region`, `WorkingImage` and the replacement trait give a CPU extraction boundary. A rendered retouch fixture is present (`C/develop/retouch.rs:20, 119–197`, `W/../tests/render-gate/edits/retouch.json:1`).
- Licence **med**. GreyCard GPL and DT's own attributed implementation are distinct sources (`C/develop/retouch.rs:1–8`, `D/iop/retouch.c:1–17`).
- Strategy **med**. A useful comparator for native patch tools.
- **REFERENCE-GC** for patch coverage and source scoring. Use DT heal for compatibility. Evaluate edge continuity, texture fidelity and overlapping-patch order before selecting a native heal algorithm.

**Local contrast**

- Fidelity **low**. GreyCard adds guided-filter texture, clarity and structure bands as a single gain in linear RGB. DT `bilat` selects bilateral or local Laplacian with ROI-dependent scale (`C/develop/local_contrast.rs:1–29, 194–212`, `D/iop/bilat.c:335–364`). LX has a bridge counterpart (`docs/tasks/P3-04-inventory.md:51`).
- Quality **med**. Log-luma bands separate detail scales and aim to preserve RGB ratios. Coarse grids and negative settings need halo, noise and transition checks (`C/develop/local_contrast.rs:4–29, 73–90`).
- Engineering **med**. Large filter surface with `WorkingImage`, reduced grids and several compute passes. Tests compare CPU/GPU and a float64 formulation (`C/develop/local_contrast.rs:167–239`, `G/local_contrast.wgsl:1`, `G/../tests/local_contrast.rs:174–228`).
- Licence **med**. The source identifies the guided-filter paper and GreyCard's implementation (`C/develop/local_contrast.rs:7–11`, `C/../Cargo.toml:5`).
- Strategy **med**. The three bands are candidates for a native texture tool with distinct controls.
- **PORT-DT** `bilat` for compatibility. Compare both modes, scale, borders and tiles. Prototype GreyCard's bands only if matched-strength tests on skin, masonry and backlit edges show a visible benefit.

**Dehaze**

- Fidelity **low**. Same dark-channel/airlight family as DT. GreyCard fits reduced coefficients with a luma guide and fixes the floor at 0.2. DT refines with the RGB input and computes a distance-dependent floor (`C/develop/dehaze.rs:14–32, 74–80`, `D/iop/hazeremoval.c:644–686`). LX counterpart is the optional bridge module (`docs/tasks/P3-04-inventory.md:52`).
- Quality **med**. Reduced modelling trades compute and memory for the risk of leaks near thin edges or equal-luma colour boundaries (`C/develop/dehaze.rs:18–31, 335`).
- Engineering **high**. The source separates reduction, model and apply. GPU tests exercise reduction, airlight, identity and float64 comparisons (`C/develop/dehaze.rs:127, 255–302, 488`, `G/dehaze.wgsl:1`, `G/../tests/dehaze.rs:95–139, 250–272`).
- Licence **high**. DT/Heiko Bauke attribution and GPL terms appear in the port (`C/develop/dehaze.rs:14–17`).
- Strategy **high**. Keep compatibility for a mapped dehaze slider.
- **PORT-DT** including distance, legacy branches and global airlight/preview consistency. Use the WGSL pass breakdown as reference. Compare signed strengths, distance extremes, equal-luma boundaries and full frame versus ROI.

**Sharpen**

- Fidelity **low**. DT `sharpen` is the existing native-control target. GreyCard's capture Richardson–Lucy and delivery-size encoded-luma unsharp mask are different operations (`D/iop/sharpen.c:250–290`, `C/develop/sharpen.rs:1–16`, `R/output_sharpen.rs:1–23`). LX already has `ports/lx-op-sharpen/src/lib.rs:15–20`.
- Quality **med**. The GreyCard operators can help at their own scales. Their quality as a replacement for the panel operation is **unverified** (`C/develop/sharpen.rs:1–4`, `R/output_sharpen.rs:14–23`).
- Engineering **high**. The existing Rust port and DT fixture harness give a direct integration path (`ports/lx-op-sharpen/src/lib.rs:20`, `ports/lx-op-sharpen/tests/oracle.rs:7–20`).
- Licence **high**. DT attribution is present in the canonical source (`D/iop/sharpen.c:1–17`).
- Strategy **high**. Preserve the established control and use this ready port to exercise a live swap (`docs/MIGRATION.md:21`).
- **PORT-DT** by integrating the existing port, reported bit-exact on 36 cases. Test live pre/post taps, alpha, tile borders and the effect of surrounding stages.

**Capture sharpening**

- Fidelity **low**. GreyCard's RT adaptation deconvolves working-space luma with a pedestal, clips via the working image and clamps tile edges. DT credits the same RT original, uses a per-pixel Gaussian index and calls capture as part of demosaic. LX has this through DT where enabled (`C/develop/sharpen.rs:1–30, 340–445`, `D/iop/demosaic.c:151–156, 306, 718`, `D/iop/demosaicing/capture.c:18–30`).
- Quality **med**. The pedestal addresses negative post-matrix values and the flat-area blend can protect noise. Relative detail recovery and ringing are **unverified** (`C/develop/sharpen.rs:1–30`).
- Engineering **med**. Requires raw radius evidence plus working pixels and supports a sizable WGSL implementation. Tests compare CPU/GPU radii and iterations (`C/develop/sharpen.rs:340, 445, 525–571`, `G/sharpen_iterate.wgsl:1`, `G/../tests/sharpen.rs:154–231`).
- Licence **high**. RT/Ingo Weyrich origins and GPL-3.0-or-later are explicit (`C/develop/sharpen.rs:6–9`).
- Strategy **med**. Match DT's capture hand-off for the compatibility decode. GreyCard is a strong engineering reference for a future post-matrix mode.
- **PORT-DT** with demosaic. Test Bayer/X-Trans radius and thresholds, saturated and noisy patches, different scales and capture on/off taps. Benchmark any GreyCard-derived alternative against both DT and RT.

### Finish and display

GreyCard's CPU finish combines source and local edits, shapes scene values, applies formation and curves, then feeds look/output stages. The viewport performs corresponding operations in its fragment shader (`R/finish.rs:1064–1197`, `V/viewport.wgsl:881–938, 1058–1065`). These are different operator contracts from LX's exposure, sigmoid, toneequal, colorbalancergb, colorequal, rgbcurve and channelmixerrgb bindings (`docs/ui/CONTROLS.md:44–68, 125–132`, `docs/tasks/P3-04-inventory.md:25–28, 46–50`). Keep the DT core. The source offers no verified cross-engine image-quality win sufficient to change how those controls render. The strongest finish pickups are opt-in delivery sharpen and the look-table kernel.

**Exposure**

- Fidelity **med**. Both use an EV gain. GreyCard also sums a source baseline, vignette stops and weighted mask EV. DT has black subtraction and RAW/deflicker setup (`R/finish.rs:1064–1106`, `D/iop/exposure.c:468–541`, `ports/lx-op-exposure/src/lib.rs:36–63`).
- Quality **med**. A gain is predictable once the black and baseline contracts are fixed (`R/finish.rs:1066–1106`, `ports/lx-op-exposure/src/lib.rs:54–63`).
- Engineering **med**. The scalar is simple. The containing finish depends on baked edit state. LX already has a fixture harness (`R/finish.rs:28, 1064–1106`, `ports/lx-op-exposure/tests/oracle.rs:6–12`).
- Licence **med**. GreyCard finish uses the render crate licence (`R/../Cargo.toml:5`).
- Strategy **high**. Physical EV and existing edits require the bridge's loaded baseline (`docs/ui/CONTROLS.md:125–132`).
- **PORT-DT** via the existing Rust port, reported 42/42 bit-exact with deflicker open (`docs/MIGRATION.md:24`). Validate live RAW/non-RAW, black offset, exposure bias and fallback for deflicker.

**Contrast**

- Fidelity **low**. GreyCard clamps negatives then raises each channel to a mid-grey-centred scene power. DT sigmoid applies its generalized log-logistic curve in per-channel or ratio mode. LX binds Contrast to sigmoid (`R/finish.rs:2189–2245`, `V/viewport.wgsl:1760`, `D/iop/sigmoid.c:300, 764–780`, `docs/ui/CONTROLS.md:45`).
- Quality **med**. The power gives a clear tonal pivot, but acts on channel ratios before display formation. Saturated highlight hue can shift with the chosen contrast (`R/finish.rs:2245`, `E/sections.rs:19–28`).
- Engineering **med**. CPU and WGSL implementations are coupled to a shared finish state and guide inputs (`R/finish.rs:2215–2245`, `V/viewport.wgsl:1760`).
- Licence **med**. GreyCard render licence covers the implementation reviewed (`R/../Cargo.toml:5`).
- Strategy **high**. Contrast is already calibrated as a sigmoid edit (`docs/ui/CONTROLS.md:45, 60–61`).
- **PORT-DT** sigmoid from the dossier. Validate mid-grey slope, skew, primaries, ratio/per-channel modes, negative inputs and highly saturated highlight ramps.

**Tone shifts and equalizer**

- Fidelity **low**. GreyCard reads a reduced pre-exposure log-luma guide, shifts its coordinate by exposure/contrast and positions highlights from median and 99th percentile. DT applies a guided exposure mask and interpolated EV bands. LX's shifts compose into those bands (`R/finish.rs:712–735, 1117–1130, 1901–1904, 2189–2245`, `D/iop/toneequal.c:1167–1248, 1379`, `docs/ui/CONTROLS.md:46–49`).
- Quality **med**. A shared gain can preserve ratios. Frame-relative weighting can make the same preset drift between crops, brackets or frames if the guide statistics change (`R/finish.rs:727–730, 1123–1130`).
- Engineering **med**. Extracting the operation entails the guide plane, its statistics, merge-headroom handling and matching shader inputs (`R/finish.rs:721–735, 1968–1979`, `V/viewport.wgsl:1621–1793`).
- Licence **med**. GreyCard render licence covers its tone implementation (`R/../Cargo.toml:5`).
- Strategy **high**. Guided tone controls are foundational. Native zone selection can be built over the reference curve.
- **PORT-DT** toneequal. Verify per-band gain, all-zero settings, mask filters, halo widths and tile edges at equal scene EV. The bridge records a measurable default-enable delta, relevant to neutral-state tests (`docs/ui/CONTROLS.md:125–128`).

**Colour mixer**

- Fidelity **low**. GreyCard mixes by OKLab hue and chroma. DT colorequal uses its own periodic interpolation and processing, while channelmixerrgb dispatches matrix and chromatic adaptation paths including CAT16. LX uses colorequal for colour edits and channelmixerrgb for WB (`R/finish.rs:1447–1531`, `V/viewport.wgsl:2228–2327`, `D/iop/colorequal.c:953, 1654`, `D/iop/channelmixerrgb.c:2236–2275`, `docs/ui/CONTROLS.md:52`, `docs/MIGRATION.md:25`).
- Quality **med**. OKLab controls provide an interpretable hue space, with smoothness near neutral, extreme hues and gamut edges to prove (`R/finish.rs:1473–1531`, `V/viewport.wgsl:2312–2327`).
- Engineering **med**. Mixer, tint, monochrome and local colour can share the OKLab pass, making a wholesale lift wider than the mixer (`R/finish.rs:1467–1531`, `V/viewport.wgsl:2228–2312`).
- Licence **med**. The reviewed implementation sits in GreyCard's GPL render crate (`R/../Cargo.toml:5`).
- Strategy **high**. Compatibility for WB and hue edits matters independently of the native wheel design.
- **PORT-DT** colorequal and channelmixerrgb. Validate hue wraps, low-chroma stability, hue/saturation/brightness isolation, adaptation whites, neutral and negative RGB, and layer placement.

**Grading**

- Fidelity **low**. GreyCard shifts OKLab chroma by lightness-weighted wheels and bakes grading into its curve data. DT colorbalancergb uses Ych masks, grading RGB offsets/slopes/power and a selectable saturation formula, including JzAzBz (`E/grading.rs:89–107`, `E/curve.rs:345`, `D/iop/colorbalancergb.c:689–812`). LX has a Rust port (`ports/lx-op-colorbalancergb/src/lib.rs:206, 407`).
- Quality **med**. The wheel math is useful for perceptual editing. Preservation of neutral ramps, skin hue and gamut depends on the whole path (`E/grading.rs:101–107, 129–148`, `R/finish.rs:1473–1531`).
- Engineering **med**. The wheel math is compact. Full behaviour depends on the curve bake and finish/viewport pass (`E/curve.rs:345`, `R/finish.rs:338, 1473`, `V/viewport.wgsl:2213–2312`).
- Licence **med**. GreyCard GPL provenance is documented at crate level (`docs/phase0/S5-greycard.md:9`).
- Strategy **high**. Keep existing grading reproducible and give new ChromaScope controls a versioned operator.
- **PORT-DT** using the current port. Close the reported JzAzBz residual and test pivot, saturated ramps and shadow/midtone/highlight cross-talk before swapping (`docs/MIGRATION.md:22`).

**Point curves**

- Fidelity **low**. GreyCard blends local encoded-domain curve offsets, clamps and reads a global curve. DT rgbcurve has manual/automatic paths, preserve-colour norms and an unbounded continuation (`R/finish.rs:1147–1152`, `V/viewport.wgsl:2609–2637`, `D/iop/rgbcurve.c:1885–1925`).
- Quality **med**. Bounded display edits can be useful. The clamp removes distinct input levels outside the lookup domain (`R/finish.rs:1147–1152`).
- Engineering **med**. There is a CPU/WGSL lookup pair. LX already has the target CPU port (`V/viewport.wgsl:2609–2637`, `ports/lx-op-rgbcurve/src/lib.rs:335`).
- Licence **med**. GreyCard render licence applies to the finish lookup (`R/../Cargo.toml:5`).
- Strategy **high**. Curves are precise controls with existing fit and highlight behaviour to preserve.
- **PORT-DT**. Replay manual and automatic colour-norm fixtures using the dumped Rec.2020 matrix, with values above the final knot, negative channels and near-black ramps (`docs/MIGRATION.md:23`).

**Look tables**

- Fidelity **low**. GreyCard applies its table after formation with a declared encoding and display-curve compatibility. DT lut3d converts into a selected profile and supports tetrahedral, trilinear and pyramid methods (`R/finish.rs:1175–1179`, `C/lut.rs:54–79, 238, 504`, `E/look.rs:233, 1337–1345`, `D/iop/lut3d.c:1124–1168`). LX equivalent is the planned Looks surface (`docs/ui/DEVELOP-UI.md:119`).
- Quality **high**. A declared domain and tetrahedral interpolation are suitable for an explicit creative look. Their effect is fixture-testable in isolation (`C/lut.rs:238, 495–504`, `V/render/tests.rs:1642–1669`).
- Engineering **high**. Lift parser and sampler with an LX-owned convention record. The viewport has its own sampler and CPU comparisons (`C/lut.rs:435–448, 504`, `V/viewport.wgsl:2640–2744`, `V/render/tests.rs:1642–1669`).
- Licence **med**. GreyCard code provenance is documented. Reuse of each shipped or fitted look payload is **unverified** (`docs/phase0/S5-greycard.md:9–17`, `E/look.rs:233`).
- Strategy **high**. An explicit, versioned look is an appropriate creative choice.
- **BORROW-GC** the parser and sampler for opt-in looks. Validate cube ordering, identity and knots, 1D/shaper handling, domain bounds and CPU/GPU tolerances. Compare DT tetrahedral only with the same profile, domain and placement.

**Output sharpen**

- Fidelity **low**. GreyCard sharpens encoded luma at output size and puts the gain back into display-linear RGB with a soft threshold. DT sharpen's module and placement are different. LX's port is the compatibility operator (`R/output_sharpen.rs:1–25, 385–395`, `D/iop/sharpen.c:250–290`, `ports/lx-op-sharpen/src/lib.rs:20`).
- Quality **high** for evaluation as a delivery tool. Encoded-luma halos and a smooth threshold target two concrete artifacts. The source supplies edge tests (`R/output_sharpen.rs:5–23, 702–755`).
- Engineering **med**. The scalar and separable blur can be isolated. Local-radius/export planning and viewport sampling expand the integration (`R/output_sharpen.rs:354–375, 558–638`, `V/viewport.wgsl:2440–2570`).
- Licence **med**. The CPU algorithm uses the render crate GPL and the shader is part of GreyCard (`R/../Cargo.toml:5`, `V/viewport.wgsl:2440–2570`).
- Strategy **high**. Delivery sharpness can vary per destination without changing the reference render.
- **BORROW-GC** a global delivery-size version first. Validate matched-size previews, slanted edges, halo symmetry, noise and hue after gamut mapping, including downsized exports and off/zero identity.

**AgX**

- Fidelity **low**. GreyCard borrows DT's log encoding, two-sided sigmoid, decode, HSV hue restore and low-side compression. It fixes Blender-style matrices and applies Punchy via an OpenColorIO shadow grade and log-space power, with a narrow-output rail. DT derives transforms from configurable base primaries and exposes slope, offset, brightness/power and saturation in its look (`R/agx.rs:13–43, 74–87, 594–625, 659`, `D/iop/agx.c:648–707, 843–851, 1071, 1300–1323, 1345–1357, 1399`). LX currently uses sigmoid (`docs/ui/CONTROLS.md:5, 45`).
- Quality **med**. AgX is a plausible alternative for bright saturated colours. GreyCard reports that 29.3% of its in-Rec.2020 full-grid samples differ from Blender's sRGB formation by over one 8-bit level once the omitted rail step and early clip are both counted. The sampled test permits up to 40% and a maximum under 25 levels for that subset. This is a Blender formation comparison. Relative quality against tuned DT sigmoid/AgX remains **unverified** (`R/agx.rs:984–1035`, `V/render/tests.rs:1578–1579`).
- Engineering **med**. The CPU/WGSL twins help explain the math. Matrices, look, white fit and destination rail are separate decisions (`R/agx.rs:594–699`, `V/viewport.wgsl:2840–3015`).
- Licence **med**. Preserve DT attribution and the OpenColorIO BSD-3-Clause notice if reusing that look. GreyCard documents Eary Chow as method provenance (`R/agx.rs:13–43, 45–87`).
- Strategy **med**. Useful as an explicit alternative display transform.
- **PORT-DT** AgX if adding the DT mode. Compare configured primaries, hue preservation, stops and SDR saturation ramps against DT. Benchmark GreyCard Punchy separately against Blender plus matched-white DT AgX/sigmoid.

**Default per-channel display curve**

- Fidelity **low**. GreyCard defaults to Channels, a per-channel ACES-fit shoulder normalized to a baseline-dependent white. DT/LX's active analogue is sigmoid, with a ratio option. DT basecurve is another per-channel/norm comparator (`E/sections.rs:19–28`, `R/finish.rs:2429–2435, 2471–2506`, `D/iop/sigmoid.c:764–780`, `D/iop/basecurve.c:1382`, `docs/ui/CONTROLS.md:5`).
- Quality **low** as a default replacement. Independent shoulder crossings can turn blue toward magenta and red toward yellow, a documented behavior (`E/sections.rs:19–22`).
- Engineering **high**. Compact CPU function with a shader analogue and display-curve tests (`R/finish.rs:2471–2506`, `V/viewport.wgsl:2746`, `V/render/tests.rs:5614`).
- Licence **med**. The source names Narkowicz's ACES fit. Verify the formula's upstream terms before reuse (`R/finish.rs:2470–2484`, `R/../Cargo.toml:5`).
- Strategy **low**. This would change every compatible render for an unverified quality benefit.
- **REFERENCE-GC** as a comparison curve. Compare hue trajectories and clipping on equal-white/equal-grey ramps. Keep sigmoid as the compatibility default.

**ICC output and soft proof**

- Fidelity **med**. Both use Little CMS. GreyCard's custom export path accepts matrix/shaper profiles and the viewport samples an output-to-monitor/proof table. DT uses a matrix fast path or float LCMS transforms, including Lab-based proof with intent/flags (`R/export/file_profile.rs:193–213, 309–377`, `V/display.rs:227–295`, `D/iop/colorout.c:488–544, 691–732`). LX currently encodes Rec.2020 to sRGB in Rust (`LX/lx-app/src/display.rs:15, 41`, `docs/MIGRATION.md:28`).
- Quality **high** for the colour-management approach. Profile intent, black-point handling and LUT grid resolution determine proof accuracy (`V/display.rs:265–295, 338`, `D/iop/colorout.c:691–732`).
- Engineering **med**. Native LCMS dependency sits behind Rust wrappers. Profile validation, export embedding and the proof table have separate contracts (`R/export/file_profile.rs:193–213, 537`, `V/display.rs:227–320`).
- Licence **med**. Audit LCMS packaging and profile redistribution separately (`spikes/s5_greycard/src/Cargo.toml:79`, `R/export/file_profile.rs:193–213`).
- Strategy **high**. Proof target and monitor transform belong to LX's output settings.
- **BUILD** an LX LCMS wrapper and proof contract using DT as a differential oracle for compatible settings. Test matrix/TRC and LUT profiles, intent and BPC, proof/gamut alarms, malformed profiles, embedded profiles and quantization against direct LCMS.

**OKLab output gamut**

- Fidelity **low**. GreyCard computes destination RGB boundary reach along OKLab rays and softly rolls chroma before a final rail/clamp. DT colorout follows profile transforms and gamut-check flags. The latter's gamut warning has a different purpose (`R/gamut.rs:253–322, 408–455`, `D/iop/colorout.c:488–544, 691–712`). LX currently clips at its sRGB encode (`LX/lx-app/src/display.rs:28–48`).
- Quality **high** as an opt-in candidate. Tests compare reach against its definition and exercise corners, blue-gradient seams, lightness and hue (`R/gamut/tests.rs:133, 194, 272, 699`).
- Engineering **med**. Mostly math with space matrices, solver and CPU/WGSL duplication. Verify the shader and the output wiring together (`R/gamut.rs:220–263, 408–455`, `V/viewport.wgsl:3071–3280`).
- Licence **med**. Review mathematical provenance and retain the render crate GPL when lifting (`R/gamut.rs:1–42`, `R/../Cargo.toml:5`).
- Strategy **high**. An explicit destination mapper can improve native output independently of calibration or proof.
- **BORROW-GC** if the CPU/GPU and image gates pass. Compare against hard clip and selected LCMS intent on matched destinations. Measure ΔE, hue/lightness trajectories, neutral identity and seams in sRGB, P3 and a wide target.

**Export resize and reduce**

- Fidelity **low**. GreyCard's separable float Lanczos3 keeps negative and over-one values. Integer preview reduction averages in linear light. DT finalscale calls its clip-and-zoom/ROI machinery (`R/lanczos.rs:1–16, 94–110`, `R/reduce.rs:1–49`, `R/export.rs:1619–1643`, `D/iop/finalscale.c:172–187`). LX export resize is bridge/planned.
- Quality **high** for preserving working values. Joint testing of aliases, ringing and overshoots is needed for delivery-size defaults (`R/lanczos.rs:200–236`).
- Engineering **high**. The Lanczos input is a float slice. The small reducer has a `WorkingImage` path and a viewport half-float readback path with tests (`R/lanczos.rs:94–110`, `R/reduce.rs:12–49, 87–120`).
- Licence **high**. Lanczos preserves the image-rs MIT notice and identifies its modifications (`R/lanczos.rs:4–19`).
- Strategy **high**. These are useful delivery/preview primitives with a clear API boundary.
- **BORROW-GC** for native delivery and explicitly reduced previews. For compatible resizes match DT kernel, stage placement and taps. Check signed and HDR samples, impulse/zone plate, edge taps, aspect ratio and tiny dimensions.

### Infrastructure

**GPU plumbing and reference twins**

- Fidelity **med**. A WGSL twin supports a CPU/GPU differential gate. It proves agreement with GreyCard's CPU contract, while DT uses its own OpenCL stage implementations (`G/../tests/dehaze.rs:95–139, 250–272`, `D/iop/hazeremoval.c:940–966`). LX starts with the CPU ports and bridge taps (`docs/MIGRATION.md:6–16`, `LX/lx-dtbridge/src/engine.rs:343`).
- Quality **high**. Bounded banded transfers and retry/CPU fallback address interactive memory pressure (`G/transfer.rs:1–12`, `G/memory.rs:1–14`, `W/walk.rs:4650–4706`).
- Engineering **high** for the pattern. Layout and dynamic uniform helpers are compact. wgpu 30, texture organization and memory policies are implementation dependencies. Adapter selection can skip tests unless explicitly required (`G/plumbing.rs:95–217`, `G/../tests/dehaze.rs:24–40`, `spikes/s5_greycard/src/Cargo.toml:92`).
- Licence **med**. The GPU crate is GPL. Any transplanted per-op kernels retain their upstream notices (`G/../Cargo.toml:5`, `C/develop/dehaze.rs:14–17`).
- Strategy **high**. LX should own adapter choice, tolerance, scheduling and fallback.
- **REFERENCE-GC**. Keep CPU as the spec, test it first against DT taps, and compare WGSL to CPU on signed/HDR, odd sizes, tiles and border fixtures. Require a real adapter in the GPU test lane. Inject OOM and check retry, eviction and steady CPU fallback.

**Stage list and layering**

- Fidelity **high** for the planning pattern. GreyCard resolves ordered steps from purpose and edit. DT has versioned iop orders, including different placements for finalscale. LX should compile its compatibility plan from DT order and tap contracts (`W/stages.rs:1–11, 842–897, 1164`, `D/common/iop_order.c:497–529, 619–650`, `docs/MIGRATION.md:14`).
- Quality **high**. Explicit skips and taps make preview/export differences inspectable (`W/stages.rs:4–11, 812–897`).
- Engineering **high** for the pattern. GreyCard compares Cargo metadata against permitted edges and checks that the UI avoids develop internals (`C/../tests/layering.rs:95–151, 186, 345`).
- Licence **med**. Use the architectural pattern. Copied test code would inherit GreyCard GPL provenance (`C/../Cargo.toml:5`).
- Strategy **high**. A typed plan provides one execution model for native ops and the bridge.
- **REFERENCE-GC**. Build a resolved list with explicit format/space/ROI contracts, typed taps and skip reasons. Snapshot plans by purpose, compare retained tap order with the live bridge, and enforce dependency direction with Cargo metadata.

**Kept points and scoped read cache**

- Fidelity **high** for the reuse contract. GreyCard's walker resumes a compatible prefix tied to the input allocation and resource placement. DT has a per-pipe hash cache. GreyCard's `core/kept.rs` is a distinct thread-scoped directory/byte/decode cache with write invalidation (`W/walk.rs:750–805, 979–1048`, `D/develop/pixelpipe_cache.c:31–53`, `C/kept.rs:1–15, 74–133`). LX has bridge taps and a source-copy cache (`LX/lx-dtbridge/src/engine.rs:343, 560–567`).
- Quality **high**. Longest valid prefix reuse can save work without changing pixels. An export-resume test is present (`W/walk.rs:997, 5859`).
- Engineering **med**. GreyCard checkpoints carry device buffers, planes and fill state. Copying those types would couple LX's walker to GreyCard (`W/walk.rs:644–702, 750–828`).
- Licence **med**. The two caches have GreyCard GPL provenance (`C/../Cargo.toml:5`, `docs/phase0/S5-greycard.md:9`).
- Strategy **high**. Interactive latency and correctness depend on LX-specific invalidation.
- **REFERENCE-GC**. Design explicit checkpoint keys over source/edit identity, resolved prefix, profile, scale/ROI and sample dependencies, with backend/format compatibility and a bounded residency budget. Test cold versus resumed pixels, file replacement, invalidation and cancellation. Use a request-scoped read cache only where LX has repeated reads.

**Viewport scopes**

- Fidelity **med**. GreyCard bins an encoded export draw before monitor/proof display mapping. DT has its own scopes dispatch and vectorscope implementation. LX's current relevant pieces are sRGB display and planned ChromaScope analysis (`V/render/scopes.rs:125–127, 487`, `V/viewport.wgsl:1065`, `D/libs/histogram.c:22–23, 80–99`, `docs/MIGRATION.md:28–29`).
- Quality **high**. One chosen output tap supports consistent histogram, waveform, parade and vectorscope, including mask weighting (`V/scope.rs:1–14, 126–174`).
- Engineering **high**. Bin math takes arrays and dimensions. CPU/GPU tests compare weighted/unweighted bins and counts (`V/scope.rs:126–174`, `V/scope.wgsl:1`, `V/render/tests.rs:455–477`).
- Licence **med**. GreyCard code falls under the project GPL provenance (`docs/phase0/S5-greycard.md:9`).
- Strategy **high**. An export scope and a scene analysis tap serve distinct LX controls.
- **BORROW-GC** binning. Set LX's output-space and metric conventions. Test uniform and clipped colours, exact bin counts, mask coverage, sample scaling and independence from monitor ICC.

**Camera colour match**

- Fidelity **low** to DT and **unverified** against more cameras. GreyCard registers RAW developments to companion JPEGs, separates exposure and fits a display-referred matrix, curves and residual cube. DT channelmixerrgb fits chart patches for calibration (`M/lib.rs:8–34`, `D/iop/channelmixerrgb.c:1557, 1642`). LX's closest capability is planned ChromaScope analysis and Looks (`docs/MIGRATION.md:29`, `docs/ui/DEVELOP-UI.md:119`).
- Quality **med**. Texture/clipping rejection, neutral checks and regularization are sensible. The Rust residual design diverges from the Python model, and the oracle fixture covers a Canon R6 II Faithful set (`M/fit.rs:1–38`, `M/../tests/oracle.rs:86–129, 181–191`).
- Engineering **med**. CPU fitting is already factored. Colour math and table output depend on core. Runtime and the full test breadth are **unverified** (`M/lib.rs:29–34`, `M/fit.rs:869, 953`).
- Licence **med**. Review fit code and training/fixture data separately before redistribution (`docs/phase0/S5-greycard.md:9–17`, `M/../tests/oracle.rs:23–31`).
- Strategy **high** as an explicit camera-style look with a baked reference transform.
- **BORROW-GC** registration, sample filters and fit for a prototype. Validate held-out bodies, illuminants, skin, neutral ramps, unsupported colours and ΔE against maker JPEGs. Freeze reference output/preset IDs and retain DT-render identity when the look is off.

**Lightroom and XMP import**

- Fidelity **low** for rendered edits. GreyCard maps Adobe values into GreyCard edit scales and branches on ProcessVersion. DT XMP restores its own parameter/history schema. LX composes its own native writes (`I/lightroom.rs:1–20, 237–250, 1409–1412`, `D/common/exif.cc:3491–3501, 4072`, `LX/lx-semantic/src/lib.rs:367`).
- Quality **med**. Scaled import provides a documented starting point. Unsupported features need explicit reporting (`I/lightroom.rs:4–9`).
- Engineering **med**. Lift parse and field recognition while replacing GreyCard edit mapping. The sources include older Lua-template and XMP regressions (`I/lightroom.rs:340–391, 2299–2313, 2532–2588`).
- Licence **med**. GreyCard code and any Adobe-authored preset fixtures have separate provenance (`docs/phase0/S5-greycard.md:9–17`, `I/lightroom.rs:1464`).
- Strategy **high**. Read-only interop fits the LX storage contract. GreyCard's in-place XMP updates and adjacent `.gcd` do not fit it (`I/xmp.rs:1–7, 64–73`, `docs/tasks/P3-07-greycard-sourcing.md:19`).
- **BORROW-GC** parse-only helpers. Build LX mappings and import reports. Test metadata, neutral mappings, unsupported keys and process versions, malformed input, and unchanged originals and adjacent files.

**Library index**

- Fidelity **low** to LX persistence. GreyCard mirrors sidecar metadata into a rebuildable SQLite index and uses content hashes to track moves. DT has image, history and mask tables. LX requires immutable originals and no adjacent sidecars (`L/lib.rs:1–25, 539–600`, `D/common/database.c:1804, 1862, 1934`, `docs/tasks/P3-07-greycard-sourcing.md:19`).
- Quality **high** for incremental scanning. Size/mtime, fail-soft missing entries and move detection address real indexing cases (`L/lib.rs:12–20`, `L/index.rs:258–392`).
- Engineering **med**. SQLite and scan logic are useful references. The schema couples metadata and versions to GreyCard's persisted edits. The 14,274-line index includes move and offline-root regressions (`L/lib.rs:22–25, 539–600, 1738–1748`, `L/index.rs:1–14274, 5675, 9398, 9684`).
- Licence **med**. GreyCard and rusqlite are declared sources/dependencies, with bundled SQLite packaging to verify if reused (`docs/phase0/S5-greycard.md:9`, `spikes/s5_greycard/src/Cargo.toml:88`).
- Strategy **high**. LX must define durable edit and asset identity independently of its derived index.
- **BUILD** the LX catalog. Use the incremental scan and missing-file patterns. Test moves, duplicates, offline/remounted roots, crash/transaction recovery and rebuild of the derived index without loss of workspace edits.

## Parity boundary and order of work

In the compatible render, keep numeric parity from scene-linear working RGB through DT geometry, detail, local blending, tone, colour and the selected reference display transform. Require parity through compatible output conversion and resampling when comparing final DT output. Use pre/post float taps first, then rendered pixels with identical profiles, dimensions and quantization. Pin the configured operation and its stage order in the fixture. This follows the existing source-dossier, faithful-port and optimization sequence (`docs/PORTING.md:1–3`, `docs/MIGRATION.md:6–16`, `docs/ui/CONTROLS.md:125–132`).

Own the editing semantics and analysis above that contract. **BUILD Tone Touch first** by locking the sampled zone on pointer-down, driving existing canonical controls through toneequal and showing affected coverage. Rate the GreyCard zone analogy fidelity **low** (its guide uses frame statistics), quality **med** (shared gain), engineering **med** (guide/shader coupling), licence **med** (GreyCard render GPL), strategy **high** (the gesture is an LX design). Validate monotonic gain, shadow noise, guide-edge halos and stability under crop/zoom. Add a separately versioned zone operator only if those tests and matched images show it solves a measured limit of the existing path (`R/finish.rs:712–735, 2189–2245`, `V/viewport.wgsl:1760`, `docs/ui/DEVELOP-UI.md:65`).

**BUILD a ChromaScope-driven OKLab grading prototype** with smooth hue/local weights, stable neutrals, measurable skin protection and a declared input/output gamut. The GreyCard analogue rates fidelity **low** (different wheel and curve composition), quality **med** (perceptual shift with limited comparative evidence), engineering **med** (wheel math separate from the baked finishing pass), licence **med** (GreyCard GPL), strategy **high** (LX already owns harmony, skin and advisory semantics). Validate neutral and hue ramps, skin ΔE, exposure stability, gamut edges and A/B quality against the parity render. Version the native operator and retain user-controlled preview/apply (`E/grading.rs:101–107, 129–148`, `E/curve.rs:345`, `docs/tasks/P3-04-inventory.md:98–112`, `docs/ui/DEVELOP-UI.md:68–69`).

Build the resolved stage list, typed taps, kept-point policy, CPU/WGSL gates and layering check into `lx-pipe` as the compatible run is integrated. For native output, add look tables, destination gamut compression, resize and output sharpen at explicit stages with versioned settings and independent image-quality gates. Use the later monitor/proof transform as a viewing operation and keep a stable export tap for scopes. Prioritize the existing exposure and sharpen swaps, then sigmoid, toneequal and the remaining colour core. This keeps the migration measurable while making native choices available per edit or export (`docs/MIGRATION.md:14, 21–29`, `W/stages.rs:1–11`, `V/render/scopes.rs:125–127, 487`).
