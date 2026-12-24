# LUMINEXIS — Professional RAW Editing Suite
## Product and technical design specification — revision 0.1

**Status:** Proposed engineering baseline · **Scope:** Separate non-destructive RAW development application · **Date:** 2026-12-13

## 1. Product objective and protected boundary

Build LUMINEXIS, a complete photographic editing suite with the computational foundation of darktable, the ergonomic editing vocabulary of Lightroom Classic, and the distinctive color intelligence of ChromaScope. The photographer should concentrate on the photograph, not on selecting and ordering technical processing modules. Preserve the benefits of a scene-referred, wide-gamut, floating-point pipeline rather than reproducing Adobe's proprietary processing or appearance.

The existing ChromaScope is a finished, independently useful read-only application. Its README is the baseline for this document, not a request to redesign it. Do not change its source, dependencies, UI, data, settings, packaging, behavior, or repository history. Do not make its continued operation depend on the editor. Develop the suite in a separate repository and use an external integration adapter owned by the suite. The editor may render and export edits; ChromaScope remains read-only, including all its display-only previews. Both applications must continue to run independently.

### Existing capabilities to preserve

| Existing ChromaScope feature (README) | Suite integration objective |
|---|---|
| Analyse: six harmony models, fit landscape, Hue Orbit, now/aim swatches, hold-to-preview | Send current rendered photograph for analysis; translate selected advice into proposed editor adjustments only when requested |
| White balance: Neutral, Warm, Cool, Custom; GPU full-resolution display preview | Analyze the current edit; keep ChromaScope preview settings independent from editor white balance |
| Skin tones: opt-in people detection and manual brush | Preserve existing analysis; investigate exportable region information only if already supported |
| Looks: 505 film, cinema and retoucher looks, similarity and recipe | Use the existing recipes as guidance; do not assume they are transferable LUTs or licensed for redistribution |
| Match: reference image or weighted moodboard; paired hue rings | Provide reference-guided editing with user-approved application of recipes |
| Protect a colour | Respect a requested protected color during recipe translation; verify resulting color change |
| Alternatives: three supported directions | Present alternative edit versions without overwriting the current version |
| Coach: optional read-only export-folder watch | Render revision snapshots into an isolated, user-approved watch folder |
| Series: consistency, color river, hero image, saveable recipe sheet | Support synchronized editing with per-image exposure and white balance exceptions |
| Explore: 3D OKLab, regions, hue maps, color card, command palette | Continue using the original tools without rewriting them |

The README documents Python invocation with `python -m chromascope [image]`, headless `--selftest`, pytest and Windows packaging; it does not establish an IPC API, recipe schema, mask interchange, or reusable library interface. Inspect the actual repository read-only before promising any such integration. Do not infer implementation details from feature descriptions. Data/model licensing is documented in the existing `docs/THIRD_PARTY.md`; audit it before reuse.

## 2. Product experience

### 2.1 Main workspaces

- **Library:** folder browsing, import without moving originals by default, thumbnails, ratings, flags, labels, keywords, collections, metadata, search, culling and comparison.
- **Develop:** central image viewer; left presets/history/snapshots; right editing panels; bottom filmstrip; histogram and clipping warnings; zoom, before/after, reference view, soft proofing and keyboard shortcuts.
- **Color Intelligence:** launch the original ChromaScope as an independent companion; show current revision, open analysis, and optionally receive a recipe using supported interchange. Do not embed or modify the existing UI as a prerequisite.
- **Export:** format, dimensions, quality, color profile, output sharpening, naming, metadata/privacy, batch queue and destination.

Use original branding, icons, visual assets and interaction design. Lightroom is a usability reference, not a pixel-perfect UI clone or a source of algorithms, profiles, trademarks or proprietary assets.

### 2.2 Core interaction

Import → choose camera/rendering profile → adjust Basic → refine tone and color → mask local regions → inspect ChromaScope advice → optionally apply selected recommendations → review before/after → export. Editing panels are logically ordered by photographic intent. The engine chooses the processing sequence. Switching panels, collapsing them or changing their visual order must never reorder the pixelpipe.

Default controls should be immediately understandable; progressive disclosure exposes advanced parameters only when useful. Slider dragging uses cancellable interactive preview, commit on release, undo/redo, numeric entry, reset per control/panel and double-click reset. All editing is reversible. Provide clear indicators for disabled controls, clipping, incompatible profiles and stale analysis. Never imply Lightroom slider numbers are numerically equivalent.

## 3. Upstream strategy

### 3.1 Recommended foundation: maintained darktable fork

Start by pinning a tested stable darktable release tag and commit. Retain its RAW decoding, camera support, pixelpipe, image operation modules (IOPs), masks/blending, history, catalog, preview/cache machinery, ICC management, export, CPU and supported GPU paths. Replace the user-facing editing workflow with a semantic control layer. Keep engine patches small and maintainable. Do not begin by extracting the pixelpipe into a standalone library or replacing the toolkit: darktable is an application with internal APIs and dependencies, not a guaranteed stable embeddable SDK.

Prototype using its existing build and UI infrastructure (C/C++, GTK and CMake as applicable to the pinned branch). Build a new Develop view or panel host using the existing native machinery; isolate product-specific UI and semantic mapping code. A separate Qt shell or engine worker is a possible later option only after measuring cost, portability and extraction complexity. ChromaScope's existing Python/Qt-associated workflow does not require the new editor to share its toolkit.

Phase-zero evaluation must compare: (A) retained application fork with redesigned views, (B) extracted native engine plus independent UI, (C) CLI/XMP-based prototype. Choose A unless evidence shows it cannot deliver the required experience. CLI rendering is useful for baseline tests and interchange experiments, not a presumed solution for interactive editing.

Track upstream remote, pinned baseline, patches, upstream merges, API changes and regression results. Keep upstream module versions and parameter migrations intact. Avoid replacing engine subsystems solely to achieve a new appearance.

### 3.2 Selective open-source reuse

| Project | Candidate contribution | Integration policy |
|---|---|---|
| darktable | Core RAW engine, scene-referred IOPs, camera profiles, masks, color management, caching and export | Primary implementation; preserve native behavior |
| RawTherapee | Alternative demosaic/denoise methods, DCP support, color appearance tools, tone/detail algorithms | Evaluate gaps; port only specific justified algorithms with tests and license provenance |
| ART (Another RawTherapee) | Streamlined workflow, local editing and selected processing techniques | Study as workflow reference and selective donor; verify file-level licensing |
| Little CMS | ICC transforms | Reuse existing engine integration where available |
| OpenColorIO / ACES | Optional interchange, viewing transforms or specialized color pipelines | Deferred; only where clear benefit and correct transform contracts exist |
| Darkroom (ambiguous name) | Potential workflow inspiration | Identify exact project/repository first; do not assume the commercial Darkroom editor is open source or reuse its code |

Avoid importing entire second RAW pipelines into the same edit path. RawTherapee's processing order and assumptions may differ from darktable's. Any donor operation must have a defined input/output color domain, transfer function, white point, numeric range, alpha convention, processing stage, dependency set, CPU/GPU behavior and parameter migration policy. Compare against native darktable before adopting. Prefer existing native options when equivalent. If an alternative full rendering engine is ever introduced, isolate it as a separately versioned rendering mode with its own edit state, never silently switch engines for an existing edit.

## 4. Architecture

```mermaid
flowchart TD
  U[Library / Develop / Export UI] --> S[Semantic adjustment controller]
  S --> H[Versioned edit state and transactions]
  H --> A[darktable IOP adapter]
  A --> P[Native pixelpipe and module ordering]
  P --> V[Color-managed preview and scopes]
  P --> X[Export renderer]
  P --> R[Analysis snapshot adapter]
  R --> C[Existing standalone ChromaScope - unchanged]
  C -. existing recipe or manual transfer .-> Q[Recipe translator and approval]
  Q --> S
```

### Responsibilities

| Layer | Responsibility |
|---|---|
| UI | Photographer-facing controls; no direct pixel operations |
| Semantic controller | Convert user intent into native parameter changes with explicit mappings and limits |
| Edit state | Undo, redo, snapshots, masks, history, process versions and provenance |
| Native adapter | Resolve IOP instances, validate parameters and commit atomic history changes using pinned APIs |
| Pixelpipe | Actual processing, ordering, ROI, masks, caching, CPU/GPU execution |
| Color management | Camera/input characterization, working profile, tone mapping, display/proof/output transforms |
| Integration adapter | Snapshot and recipe exchange; process lifecycle and privacy |

Prefer a modular monolith. Do not introduce microservices, distributed infrastructure or a custom agent orchestration system. Use existing engine facilities before adding new ones.

## 5. Color science and processing contracts

### 5.1 Preserve darktable's default color pipeline

Use darktable's native scene-referred workflow with **linear Rec.2020 RGB** as the default working profile and native 32-bit floating-point processing. Retain the pinned version's actual processing order and profile handling. Some native modules operate in other domains; do not claim every operation is linear RGB. The following is a conceptual domain flow, not an exact IOP ordering specification:

```
RAW sensor samples → sensor corrections / demosaic / input characterization
→ scene-linear working RGB and ordered scene-referred operations
→ selected output tone mapper / rendering transform
→ output-referred operations and color-managed display or export
```

Respect upstream ordering of white balance, highlight reconstruction, input profile, color calibration, geometry, masks and tone mapping. Never collapse highlight recovery and highlight tone shaping into one undocumented operation. Preserve negative and greater-than-one scene values where upstream algorithms permit; do not clamp every intermediate to [0,1]. Handle nonfinite values explicitly. Use one primary tone mapper per standard recipe (AgX, sigmoid or filmic RGB where available in the pinned version), not multiple stacked rendering transforms by default. Choose the initial mapper via comparative testing; preserve native upstream defaults for baseline parity.

### 5.2 Distinguish color-space roles

| Role | Initial choices | Later/advanced choices and constraints |
|---|---|---|
| Camera/input | Native camera matrices, supported ICC, embedded profiles | DCP via validated donor integration, including illuminant and LUT stages; not a mere matrix substitution |
| Working RGB | Linear Rec.2020 (default) | Native linear Rec.709 and linear ProPhoto RGB if available/validated; ACEScg (AP1/D60) only after full compatibility testing |
| Module/analysis | Native operation-specific domains; OKLab/OKLCh for perceptual inspection | CIELAB/LCh, XYZ, CAM16/CAM16-UCS, JzAzBz for justified tools; not arbitrary global working-space toggles |
| Display | OS/monitor ICC, multi-monitor aware | HDR display path with explicit luminance/transfer support |
| Proof | User-selected printer/output ICC, rendering intent | Paper/ink simulation and gamut warnings where supported |
| Export | sRGB, Adobe RGB, Display P3, ProPhoto or custom ICC where supported | Rec.2020/PQ/HLG and scene-linear interchange only with correct encoding, format and metadata |

Expose input, working, display/proof and export selections separately. A wide-gamut working space is not an output look. ACEScg is a working encoding, not an ACES display transform; ACES2065-1 may be considered separately for interchange. Distinguish linear versus encoded ProPhoto, P3 D65 versus cinema DCI-P3, and Rec.2020 primaries versus PQ/HLG transfer functions. Use validated chromatic adaptation at white-point boundaries. Do not reinterpret numeric RGB values when changing profiles.

A working-profile switch can change module response, gamut behavior and existing edit appearance even when converted correctly. Lock profile into each edit version, warn before conversion, create a new snapshot/version and rerender. Do not promise mathematical equivalence across profiles. Validate each module's assumptions and restrict unsupported combinations. Do not enable ACEScg merely because an ICC profile can be loaded.

#### Profile interchange

The first test build plans local import of user-installed Adobe Camera Raw and Lightroom camera DCPs, lens LCPs,
and XMP looks. These supply camera characterization, optical correction, and look stages respectively.
Save profile revisions with the edit, preserve the original photo and existing sidecars, and surface any missing
dependency or unsupported operation before selection. See the [profile import plan](docs/design/ADOBE-PROFILE-IMPORT.md).
The broader authored rendering-profile system retains its later milestone.

### 5.3 Analysis/display/export consistency

Use the same committed edit state for preview and export. Scopes must state whether sampling scene-linear, rendered output, or soft-proof data; specify profile, encoding and clipping definitions. Exposure and RAW clipping are distinct from output clipping. ChromaScope snapshots should represent the rendered image, with embedded ICC and revision identity; do not feed an unlabelled scene-linear buffer into a display-oriented analyzer. Do not bake monitor ICC transforms into exported files. For initial interchange use a tested rendered format supported by both applications; prefer high-bit-depth TIFF with an embedded supported ICC if the original analyzer accepts it, otherwise a documented lossless/profiled alternative. Verify with real files.

## 6. Lightroom-style Develop panels and native mapping

Mappings below are candidate native implementations, not confirmed one-to-one API calls. Inspect exact IOP names, parameter structs, ordering and version migrations at the pinned commit. The semantic adapter must be able to coordinate multiple native operations without destroying unrelated edits. Never claim Adobe-equivalent rendering.

| Panel / controls | Candidate darktable backend | Design requirements |
|---|---|---|
| Profile and WB: camera profile, temperature, tint, eyedropper | input color profile, white balance, color calibration | Distinguish RAW sensor multipliers and chromatic adaptation; avoid duplicate WB correction; rendered inputs use appropriate correction |
| Basic: exposure, contrast, highlights, shadows, whites, blacks | exposure, tone equalizer, selected tone mapper, color balance RGB where appropriate | Exposure in EV; use monotonic, calibrated tone shaping with predictable roll-off; protect clipping and avoid halos |
| Presence: texture, clarity, dehaze | contrast equalizer, diffuse or sharpen/local contrast, haze removal | Separate spatial scales; signed controls where validated; preserve skin and noise behavior |
| Color: vibrance, saturation | color balance RGB and/or validated color operations | Distinguish chroma and saturation; implement restrained vibrance behavior independently if no equivalent |
| Tone Curve: parametric and point curve, RGB and individual channels | rgb curve or dedicated scene/display-domain curve operations | Define domain/axis/encoding; monotonic luminance mode, optional creative channels; disclose effects on color |
| Color Mixer: red, orange, yellow, green, aqua, blue, purple, magenta H/S/L | color equalizer or dedicated perceptual hue-range operation | Smooth overlapping weights, circular hue wrapping, targeted adjustment tool; no discontinuities |
| Point Color: sampled hue range, width and H/S/L | color equalizer / native parametric masks / dedicated range operation | Show affected range and mask; stable sampling stage; feathered ranges |
| Color Grading: shadows, midtones, highlights, global wheels, blending/balance | color balance RGB | Map hue/chroma/luminance and tonal ranges; avoid double-applying native global controls |
| Detail: sharpening, radius, detail, masking, luminance/color NR | diffuse or sharpen, denoise (profiled), contrast equalizer, other native detail operations | Use camera noise profiles; inspect at 100%; avoid fixed vendor slider equivalence |
| Optics: distortion, vignetting, CA, lens profile | lens correction, chromatic aberrations and RAW CA where appropriate | Native lens database, manual override, metadata and profile availability |
| Geometry: crop, rotate, perspective, straighten | crop, rotate/perspective and related IOPs | Maintain coordinate transforms and mask alignment; non-destructive aspect ratios |
| Effects: grain, vignette | grain, vignette | Predictable sizing; export resolution consistency |
| Calibration: primary hue/saturation, channel mixing | color calibration, appropriate primary controls in rendering modules | Separate camera characterization from creative primary adjustments; clear domain and reset semantics |
| Rendering: tone mapper, highlight roll-off, gamut handling | AgX / sigmoid / filmic RGB | Advanced panel; preserve one primary default mapper, no hidden stacking |
| Masking: brush, gradients, radial, color/luminance ranges | native drawn/parametric masks and blending | Add/subtract/intersect, invert, feather, density, overlay, per-mask controls |
| Retouch: heal/clone, spot removal | native retouch | Non-destructive local corrections; generative fill and advanced object removal deferred |

### 6.1 Semantic control contract

Each control has a stable ID, display range, neutral value, units, scope (global/local), supported inputs/profiles, native bindings, conversion version, valid combinations, reset semantics and test fixtures. A composite control has a named ownership policy for every affected native parameter. Several UI controls must not unknowingly overwrite the same parameter. If contributions overlap, compose from canonical semantic state, not accumulated deltas. Preserve advanced native edits as explicit overrides or mark them incompatible; do not silently reset them.

Example (illustrative, deliberately not fabricated native parameter values):

```yaml
control_id: basic.highlights
value: -25
ui_range: [-100, 100]
neutral: 0
mapping_version: 1
scope: global
backend: tone_shaping_adapter
processing_domain: scene_referred
native_parameters: resolved_from_pinned_engine
transaction: atomic
```

Calibrate each mapping with synthetic ramps and representative portraits, landscapes, high-contrast and mixed-light scenes. Test neutral identity, monotonic response where applicable, endpoint behavior, inter-control interactions, and repeatability. EV is physical; normalized sliders are product-specific. Changing mapper or working profile may require different mappings. Record mapping version per edit.

## 7. Masking, presets and editing history

Use native masks initially. Provide a unified masking panel with independent named masks, selection overlays and local tone/color controls. Define mask coordinate spaces, crop/rotate transforms, feathering and evaluation stage. Test image-edge behavior and preview/export parity. Add local subject, sky, people and object detection only with optional locally run, suitably licensed models and explicit privacy controls. Store versioned mask results or reproducible model identifiers; never make an existing edit depend on a remote model being available.

Presets are selective semantic parameter sets, not opaque destructive image transforms. Provide amount only where interpolation semantics are well defined. Copy, sync and auto sync open with nothing selected; the user ticks what to copy (owner decision, 24 December 2026). Use virtual copies and snapshots for alternative grades. Undo/redo must group a gesture or applied recipe into one transaction; export never changes the edit history.

## 8. ChromaScope integration — no changes to the original

### 8.1 Progressive integration

1. **Baseline:** editor renders a committed snapshot and launches existing ChromaScope using its documented image argument. Support manual transfer of advice to Develop controls. Confirm installed application invocation; README documents source-run syntax, not necessarily packaged CLI support.
2. **Coach:** allow explicit configuration of a separate export/watch folder. Use unique revision filenames and atomic completion/rename; debounce snapshots; avoid continuous writes on every slider movement and feedback loops. Do not alter ChromaScope settings programmatically unless an existing supported interface exists.
3. **Structured recipes:** inspect existing saved recipe sheets or other documented outputs. If machine-readable and legally reusable, parse them in the suite adapter. Otherwise offer manual entry or explicitly approved read-only clipboard import. No modifications to ChromaScope, no screen scraping as a required architecture, no invented API.
4. **Optional deeper integration:** only if an already-supported interface can exchange data without changing ChromaScope. A future change to ChromaScope requires separate explicit owner authorization and is outside this specification.

### 8.2 Recipe translation

Convert hue movement, saturation change and tonal tint into editor-specific candidate operations. Preserve source revision and profile. Hue offsets are circular; distinguish relative versus absolute saturation and hue/chroma semantics. Do not treat a display-referred hue shift as an identical scene-linear operation. Use deterministic candidate evaluation against the rendered result where practical: compare affected regions, target hue/chroma, luminance, protected colors, gamut, and undesired changes. Show suggested control changes and optional ephemeral editor preview; user chooses Apply, Adjust or Cancel. Never auto-apply analysis merely because ChromaScope is open. Reject stale recipes after intervening edit revisions or explicitly rebase and show differences.

If the existing recipe only contains prose, do not invent precision; mark uncertain mappings as suggestions. For color protection, use the available region/sample if supported, otherwise ask the editor user to select a target and evaluate ΔE in a specified rendered profile. Avoid promising exact color invariance under arbitrary changes. Preserve undo and allow selective application.

### 8.3 Suite-owned interchange format (proposed, not existing API)

```json
{
  "schema_version": 1,
  "image_id": "local-image-id",
  "revision": "edit-revision-id",
  "render_profile": "embedded ICC profile identifier",
  "source": "manual-or-supported-chromascope-export",
  "moves": [
    {"kind": "hue_shift", "region": "yellow-range", "degrees": -8}
  ],
  "protected_regions": [],
  "status": "proposed"
}
```

This schema belongs to the new editor, not ChromaScope. Validate actual source units and sign conventions before conversion. Treat imported content as data, not executable commands. No photos or recipes leave the computer by default. Store snapshots in a controlled directory with cleanup policy and user-configurable retention; do not delete files outside suite ownership.

## 9. Persistence and interoperability

Reuse darktable's native database/history and XMP machinery where feasible, but isolate suite configuration, database, caches and sidecars from installed darktable and ChromaScope. Never write to an existing darktable library or overwrite existing sidecars by default. Treat original RAW and rendered source files as immutable. Use namespaced suite metadata or separate sidecars with a versioned schema. Preserve native history, semantic state, module versions, mapper, profiles, masks and recipe provenance. Design a single authoritative state or transactional consistency between native history and semantic projection; avoid divergent competing histories. On opening legacy darktable edits, preserve native parameters and report controls that cannot be mapped losslessly. XMP compatibility must be tested; Lightroom XMP import may recover metadata and selected approximate settings but must never promise identical Adobe rendering. Support catalog backups, migrations, crash recovery and missing-file relinking.

## 10. Performance and reliability

Retain native pixelpipe ROI, preview and caching. Benchmark CPU and supported GPU paths independently; do not assume OpenCL support or performance on every platform, including Apple Silicon. Keep CPU fallback correct. Only investigate Metal or other backend work after profiling. Use cancellable preview jobs and revision IDs so outdated results cannot replace newer previews. Keep UI responsive during full-resolution export, analysis and batch jobs. Separate display-resolution preview from export-quality processing, while validating perceptual/numerical consistency at comparable resolution.

Initial engineering targets (proposed, measure on named hardware and representative RAW files): responsive slider feedback at fit-to-screen, target p95 under 150 ms for common cached color controls; no UI blocking during expensive operations; stable memory over repeated edits; deterministic export within declared CPU/GPU tolerance. Measure 20–60 MP Bayer/X-Trans images where supported, high-ISO, wide-gamut saturated colors and high dynamic range. Report actual performance rather than declaring untested targets achieved.

## 11. Validation and acceptance

| Test family | Acceptance evidence |
|---|---|
| ChromaScope preservation | Existing repo clean / unchanged baseline hash; original selftest and test suite pass when available; original application still launches independently |
| Engine parity | Stock pinned darktable and suite render same input, native parameters, profiles and versions; compare pixels with documented tolerances and explain differences |
| Semantic controls | Neutral identity relative to baseline; predictable signed response; composite ownership, resets and undo/redo tested |
| Color science | Published/reference transforms, gray ramps, saturated patches, white-point adaptation, gamut boundaries, negative/HDR values; no unintended clipping |
| Working spaces | Per-module support matrix, render comparisons, explicit profile-switch versioning and unsupported-combination rejection |
| Display/export | ICC embedding, monitor profile changes, soft proof, export/preview consistency, no double transforms |
| RAW support | Representative cameras including Nikon, OM System and Panasonic where supported; Bayer/X-Trans fixtures; missing profile behavior |
| Masking | Geometry alignment, range smoothness, feathering, inversion, add/subtract/intersect, local/global interactions |
| Recipe integration | Revision-safe handoff, profile-correct snapshot, no automatic application, protected-color assessment, undo and failure fallback |
| Data safety | Hash original files before/after edits and export; isolated catalog/sidecars; crash recovery and migrations |
| Performance | Measured latency, memory, CPU/GPU parity, cancellation, batch throughput and long-session stability |
| Distribution | Reproducible builds, dependency manifests, license audit, installers and platform smoke tests |

Use existing upstream test infrastructure, deterministic numerical fixtures and real licensed test images. Independent verification should focus on critical color science, data integrity and composite control mapping, not every trivial UI change. Subjective grade quality requires photographer evaluation; numeric harmony scores are not universal artistic correctness.

## 12. Licensing and distribution gate

Darktable is GPL-family software (verify the pinned source notices; upstream CLI files identify GPLv3-or-later). RawTherapee is GPLv3. ART is an open-source RawTherapee derivative; verify its exact license and every imported file at the chosen commit. A distributed modified darktable-derived editor should be planned as GPL-compatible with corresponding source, build scripts and required notices. Do not assume proprietary distribution is viable. Audit dependencies, camera/lens profiles, LUTs, fonts, models, test images and bundled data separately. Maintain upstream origin, revision, license, modifications and attribution in `THIRD_PARTY.md` and a software bill of materials. Do not copy Adobe algorithms, UI assets, proprietary profiles or code; use independently specified controls and public documentation as workflow references.

Preserve ChromaScope's existing licensing and independence. A separate executable and ordinary file interchange reduce coupling but do not automatically settle whether combined distribution creates a derivative work. Review actual integration and distribution with qualified licensing counsel before shipping; do not assume separate processes circumvent GPL obligations. No license change to ChromaScope is authorized by this specification.

## 13. Delivery roadmap

### Phase 0 — feasibility and preservation (mandatory)

Record original ChromaScope revision and README feature baseline; inspect repository read-only. Pin darktable and build stock on primary development platform. Inventory native IOPs, licenses, supported profiles and APIs. Demonstrate baseline render parity, one composite control (exposure plus tone), one color control and independent ChromaScope launch using an exported snapshot. Confirm no original files/settings changed. Choose toolkit and fork strategy in a short architectural decision record. Stop and report material licensing or API blockers rather than fabricating integration.

### Phase 1 — usable RAW editor

Library/import, Develop viewer, histogram, Basic, WB, tone mapper, curves, Color Mixer, Color Grading, crop, native lens correction, detail, undo/redo, presets, sidecars, JPEG/TIFF export, snapshot handoff to ChromaScope. Maintain native color pipeline. Acceptance: photographer can complete a full global RAW edit and export without opening raw native module stack.

### Phase 2 — complete everyday workflow

Masks and local edits, Point Color, retouch, virtual copies, reference view, batch sync, catalog search, soft proofing, richer export, recipe translator and revision-aware Coach integration. Validate cross-platform builds. Acceptance: complete a portrait/landscape shoot with repeatable global/local corrections and ChromaScope-assisted grading.

### Phase 3 — advanced color options

Validated additional working spaces, alternative rendering profiles, selected RawTherapee/ART algorithms, DCP variants beyond the initial import scope, local semantic masks, HDR/interchange where supported. Each addition needs measured photographic benefit, license approval, domain contract and regression coverage. No second full pipeline by default.

### Phase 4 — refinement

Performance optimization, accessibility, camera/lens coverage, workflow polishing, migration/backup and release packaging. Collect photographer feedback before expanding feature scope. Panorama/HDR merge, focus stacking, generative retouch, pixel layers and compositing are optional future products/features, not release blockers.

## 14. Lightweight AI development assignments

Use existing Claude Code and available legitimate model interfaces, shared Markdown specifications, Git and tests. No custom orchestrator. Opus 5.5 owns architecture and upstream strategy; Grok 4.7 implements complex native integration; Sol independently verifies color science and state integrity; Sonnet handles routine implementation/integration; Terra handles visual UX where supported; Luna handles bounded coding/tests; Haiku handles semantic repository research when deterministic search is insufficient; Astra handles unresolved advanced scientific problems. Treat these as provisional preferences; verify actual model access and measured capabilities. No unauthorized paid API usage, destructive operations or remote publication. Delegate only when it improves cost per accepted feature. Preserve the original ChromaScope repository regardless of agent assignment.

## 15. Decisions and open questions

- Product name: LUMINEXIS; ChromaScope remains a separate companion application.
- Proposed approach: maintained darktable fork with native UI infrastructure initially; final decision follows Phase 0.
- Default working profile: native linear Rec.2020; alternative profiles are gated by testing.
- Primary platforms: Windows and macOS; maintain Linux compatibility where practical. Actual platform priority and supported OS versions require owner confirmation.
- No assumption of proprietary licensing; distribution model and compatibility review remain open.
- Exact Darkroom project identity is unresolved. No code reuse until identified and license verified.
- ChromaScope's actual code, structured recipe capabilities, supported image formats and licenses have not been inspected; README is the only supplied project evidence. Phase 0 must resolve these without changing the application.
- Native IOP bindings, release version, performance and interoperability remain implementation hypotheses until tested against source and real images.

## 16. Primary references

The existing ChromaScope README supplied by the owner is the authoritative description of the current application. External sources below inform the proposed suite, not claims about ChromaScope internals. Development documentation may differ from a stable release; pin the applicable docs and source together.

1. darktable source and build documentation: https://github.com/darktable-org/darktable
2. darktable pixelpipe architecture: https://github.com/darktable-org/darktable/blob/master/dev-doc/pixelpipe_architecture.md
3. darktable pixelpipe and ordering: https://docs.darktable.org/usermanual/4.2/en/darkroom/pixelpipe/the-pixelpipe-and-module-order/
4. darktable color spaces: https://docs.darktable.org/usermanual/development/en/special-topics/color-pipeline/color-spaces/
5. darktable input profile: https://github.com/darktable-org/dtdocs/blob/master/content/module-reference/processing-modules/input-color-profile.md
6. darktable output profile: https://docs.darktable.org/usermanual/development/en/module-reference/processing-modules/output-color-profile/
7. darktable modules: https://docs.darktable.org/usermanual/development/en/module-reference/processing-modules/
8. darktable tone mapping: https://darktable-org.github.io/dtdocs/en/overview/workflow/tone-mapping/
9. RawTherapee source/license: https://github.com/RawTherapee/RawTherapee
10. RawPedia color management: https://rawpedia.pixls.us/color_management/
11. ART source: https://github.com/artraweditor/ART and https://artraweditor.github.io/
12. Adobe public Develop workflow reference: https://helpx.adobe.com/lightroom-classic/desktop/process-and-develop-photos/develop-module-tools.html
13. Adobe public color mixer reference: https://helpx.adobe.com/lightroom-classic/desktop/process-and-develop-photos/color-mixer.html
14. GNU GPLv3: https://www.gnu.org/licenses/gpl-3.0.html

---
**Implementation principle:** darktable supplies the rendering science; the new suite supplies the photographic workflow; the existing ChromaScope supplies independent color intelligence. Keep all three responsibilities distinct.
