# Autonomous development plan (from 2026-12-21)

Work that runs while the owner is away. Everything here follows decisions the owner has already made. Anything that
needs a new owner decision is listed under **Waiting for the owner** and is not started.

## How each job is run

- Each job runs in its own git worktree (`C:\Dev\LUMINEXIS-<name>`) with Sol (medium effort), using the standard rules:
  exact port first, then threads, GPU and speed; never loosen tolerances or delete tests; originals read-only; no GUI
  windows; no new app dependencies on the darktable bridge.
- When a job finishes:
  1. Read its result file.
  2. Check the gates in the worktree.
  3. Merge to `main` and rerun the affected suites on `main`.
  4. Update README and STATUS.
  5. Push, which is authorized at milestones.
  6. Retire the worktree, then start the next queued job.
- A job that ends partial continues in the same worktree. If Sol stalls twice on the same blocker, the blocker is
  recorded here and the job waits for the owner.

## Wave 1 (running)

| Task | Worktree | Work |
|---|---|---|
| P4-88-speed | libjpeg | **Done.** libjpeg-turbo port complete; encode and decode faster than the shipped DLL |
| P4-90 | rsspeed | **Done.** rawspeed faster than darktable in every family, every file exact |
| P4-91 | libraw | LibRaw full port. **CR3 and Sigma X3F exact** (RAW decoding gaps closed); remaining formats, full metadata and app input path running |
| P4-92 | rswire | **Done (decoder side).** Lossy DNG and the native RAW input path match darktable's loader exactly. Production wiring needs the native settings model and pipeline, so it continues in bridge-free WP1/WP3/WP5 |
| P4-93 | demosaic | **Done.** Every Bayer demosaic mode exact on the CPU with GPU versions; GPU AMaZE single and CPU LMMSE still slower than darktable CPU |
| P4-94 | denoise | **Done.** Profiled denoise exact, GPU, faster than darktable |
| P4-95 | sharpen | **Done (engine).** Lightroom-style sharpening: 24 MP blend 5.6 ms on GPU vs 57 ms darktable OpenCL |
| P6-08 | exportmeta | **Paused for owner.** ICC (72/72), JPEG streams and pixels match; whole-file parity needs exiv2's exact serialisation |

## Wave 2 (starts as wave 1 slots free; already decided)

Running: **P4-96** masks engine part 4 (`masks`); **P5-31** AI engines part 2 (`ai`); **P7-05** bridge-free WP5 native pipeline (`bf5`; now: per-instance mask API for the Masks panel, the 23 export failures, cold-render speed) and **P7-06** GPU parity for Color Equalizer and AgX (`cegpu`; split out after three WP5 parts stayed at 36/48). Done: P5-28 overlap reports, P5-29 DX12/Loupe fixes, P5-30 mixer Auto engine, P7-01 WP1 settings/history (fully native), P7-03 WP3 camera data, P7-04 inventory and rotatepixels.

1. **Done (engine):** **Masks engine:** port darktable's per-module blending (`develop/blend.c`), drawn masks (`develop/masks/*`) and
   parametric masks, exactly. Then build the layer model from docs/design/MASKS.md (option 3: area, AI and range
   components with add, subtract and intersect). Engine only.
2. **AI masks and AI denoise:** port GreyCard's AI segmentation and AI denoise, and darktable's AI segmentation, as
   mask components and denoise options. Engine only.
3. **Local Defringe** per mask layer (docs/design/MASKS.md). Engine only.
4. **Bridge-free work packages** (docs/BRIDGE-FREE.md), started once P4-91 and P4-92 close the RAW decoding gaps:
   - WP3: camera data;
   - WP4: module defaults;
   - WP1: the settings and history model;
   - WP5: the native pipeline;
   - WP6: removing the bridge swaps.
5. **Done:** **Overlap comparison reports** for dehaze, defringe, CA correction, crop and perspective, heal and clone (darktable
   vs GreyCard). These are written comparisons with renders only; the choice is the owner's.
6. **Colour mixer and colour strip "Auto"**, driven by the Live wheel relationship (the solved-advice engine). Engine
   only.
7. **Loupe ring visibility** on dark photos (polish within the approved Loupe design).
8. **DX12 shader fix:** the existing RCD WGSL fails FXC compilation on the DirectX 12 backend (found in P4-95).

## Wave 3 (approved designs; interface work, after wave 2 engines land)

**Done: P6-09** system menu bar (ten menus, 50 commands, Windows-style Alt). Screenshots for the owner's review in `C:\Dev\LUMINEXIS_data\review\menubar-p609`. Proposed additions without a command yet: Copy/Paste Edits, About and a keyboard-shortcut reference, and a Show/Hide Navigator toggle.

**Done: P6-10** Color workspace (wheel, palette, six relationships, Reference comparison, Series via the Color Constellation). Screenshots in `C:\Dev\LUMINEXIS_data\review\color-workspace-p610`. **Done: P6-11** Map workspace (globe-to-map morph, clusters, geotagging, GPX, offline place search; 60 fps at 50,000 photos; screenshots in `C:/Dev/LUMINEXIS_data/review/map-p611`; the generated offline map asset `natural-earth.lxmap` must be staged by the installer) and **P6-12** Print workspace (16/16 pages byte-identical to darktable's print path; unedited JPEG/PNG/TIFF for now, RAW and saved edits after the native pipeline; screenshots in `C:/Dev/LUMINEXIS_data/review/print-p612`). **Done: P6-13** Slideshow (GPU cross-fades, prefetched saved-edit renders; screenshots in `C:/Dev/LUMINEXIS_data/review/slideshow-p613`; video export recorded as a proposal). Every approved workspace now exists. **Done: P6-14** Sharpening panel (screenshots in `C:/Dev/LUMINEXIS_data/review/sharpen-panel-p614`; defaults pending owner review). **Done: P5-32** test robustness (5/5 full runs under load; three real races fixed). **P6-15** Masks panel merged (layers, drawn/range/AI components, overlays, GPU-resident brush ~12 ms; local Defringe behind a flag until the owner's defringe decision); the remaining per-layer adjustments (Mixer, Curve, local WB, grading, denoise, local contrast) wait on WP5's per-instance mask API. ChromaScope features deliberately left out are listed in `docs/tasks/P6-10-result.md` (owner may want some back: moodboards/automated matching, Looks, 3D colour space, colour cards).

- The system menu bar (docs/ui/V2-DESIGN.md, workspaces section).
- The Color workspace (ChromaScope-based), then Print, Map (globe that morphs into a flat map) and Slideshow.
- The Sharpening and Masks panels, built to the recorded designs. Screenshots are kept for the owner's review before
  anything is called final.

## Known intermittent issues

- **Disk full (2026-12-21, ~12:00):** drive C reached 0 bytes free. Agent build and reference outputs had grown by about
  220 GB, mostly WP5's `target/p705` (149 GB: an 88 GB build directory and 39 GB of reference frames). I freed 60 GB by
  deleting rebuildable compiler output (main's debug build and incremental caches, and the build folders of the paused
  export-metadata and AI worktrees). Reference data was kept. Agents now have a disk budget rule. Drive D has 563 GB free if
  large reference sets need to move (owner's call).

- `lx-pipe` test `native_raw_input_matches_shipped_loader` failed once on main under heavy parallel load (2026-12-21) and passed
  three reruns (77 exact, 10 both rejected, 0 differences). Watch for recurrence; if it repeats, capture the failing file.
- `lx-app` tests `colour_touch_uses_the_full_fit_preview` (screenshot write) and `saved_edit_river_survives_restart`
  (`load_and_wait` timeout) failed once each in a second back-to-back full-suite run while four agents loaded the
  machine; both pass alone and the suite passed in the first run. Likely load-sensitive timeouts and file locks. A test
  isolation pass (per-test data folders, timeouts scaled to load) is worth doing before a release build.
- `lx-app` `gpu_suffix_at_fit_on_rotated_bridge_working_buffer` failed once (0.6 s, in its isolated child) while the WP5
  agent ran heavy GPU work; it passed alone twice and in a full rerun. Likely GPU contention.
- **Read-only originals (2026-12-21):** `masks_native_controls::drawn_layer_adjustments_render_and_reopen` fails on main with
  Access denied when the source RAW carries the read-only attribute (92 corpus files now do). Some load path needs write
  access to the photo, which violates the read-only rule. Assigned to P7-05 part 11 (root cause + regression test for every
  load path). It is not caused by the native-pipeline merge, which was held back for its own review.
- A real race was found and fixed (P6-14): a thumbnail write could make rating Undo revert the wrong change.

## Owner decisions (2026-12-21, evening)

- **Temporary work goes to `D:\Dev-temp`** (cargo targets, oracle dumps, renders).
- **Visual Studio updated** (MSVC 14.52 installed), so the AI WebGPU link can proceed.
- **exiv2: full port approved** (exiv2 0.28.9 as in darktable's MSYS2 build; source checksum-verified in `spikes/exiv2`). Export
  metadata (P6-08) resumes on top of it.
- **Defringe: GreyCard's implementation** (global and per mask layer); Local Defringe leaves its feature flag.
- **Sharpening default: Amount 40** (Lightroom-like), on the 0-150 Amount scale; other defaults unchanged.
- **Map (revised the same evening):** the owner first scrapped the custom Map, then decided to **port darktable's map view
  core** (views/map.c, libs/geotagging.c, libs/map_locations.c, libs/map_settings.c, common/map_locations.c, common/gpx.c and
  the osm-gps-map 1.2.2 library it is built on), with a LUMINEXIS UI/UX update on top later. **Very low priority: to be
  added later.** osm-gps-map 1.2.2 source is checksum-verified in `spikes/osm-gps-map` (MSYS2 applies no source patches).
  The current Map workspace stays as it is until then. The tile-provider question returns with that port.
- **Dehaze: darktable's `hazeremoval`.** A Lightroom-style **Presence** group after Tone: Texture (contrast equalizer,
  medium-detail bands), Clarity (local contrast) and Dehaze (P5-34, running).
- **Effects panel (owner, 2026-12-21):** a LUMINEXIS version of Lightroom's Effects panel with post-crop vignetting, grain and
  glow. Both darktable and GreyCard have all three, so a comparison with renders runs first (P5-35); the owner picks per
  effect.
- **Overlap decisions still open (CA, crop/perspective, heal/clone):** the owner will review the reports.
- **Loupe:** keep the original ring look (P5-29 rim reverted).
- **Slider focus cue:** make it subtler (faint 1px line under the track).
- **Import (P6-18, running):** a real Import window - files, folders with subfolders, drag and drop, a preview grid with
  tick/untick, already-imported marked, RAW+JPEG grouped; plus copy from card or camera with date folders, renaming
  templates, verified copy and an optional backup copy. Apply-on-import not chosen for now.
- **Tethering: planned for later** (owner, 2026-12-21). Port darktable's tethering view and its libgphoto2-based
  camera control (`views/tethering.c`, `common/camera_control.c`; gphoto2 2.5.34 in darktable's MSYS2 build), with a
  LUMINEXIS UI on top. GreyCard has no tethering (only design notes naming it a goal). On Windows, gphoto2 needs a
  libusb driver for the camera (for example via Zadig), so camera support and setup need care.

## Owner decisions (2026-12-21, night)

- **Chromatic aberration:** choose ONE of darktable's `cacorrect`/`cacorrectrgb` or GreyCard's RawTherapee-derived raw CA,
  not both. A comparison with real photos comes first (P5-36).
- **Apply edits to other photos** (Lightroom-style copy/paste and sync of settings across library photos) and a
  **Show/Hide Navigator toggle**: approved (P6-19).
- **Color workspace:** bring back moodboards and automatic matching, the 3D colour space, and colour cards - **in the future**
  (owner: not now; the spec is kept for later).
  **LUMINEXIS-authored looks** go into Develop as part of the later rendering-profile work.
- **Screenshots:** Color, Slideshow, menu bar, Sharpening panel and the others are good as scaffolding for further UI/UX
  refinement. **Print does not meet the innovation bar:** redesign its UX (P6-21, after Import lands). Masks panel
  screenshots are now in `C:\Dev\LUMINEXIS_data\review\masks-panel-p615` (for review).
- **AI:** push subject (BiRefNet), depth (DA3) and people (SAM 3) masks onto the GPU (P5-31 part 5).
- **LibRaw:** stop here; the remaining maker-note long tail is not needed.
- **Slideshow:** video and GIF export - **in the future** (owner: not now; the spec is kept for later).
- Still open: crop and perspective, heal and clone overlap choices.

## Planned after the native/core gates

[Adobe profile import](design/ADOBE-PROFILE-IMPORT.md) is a first-test-build item. Sequence the work as local
discovery and history, DCP camera colour, LCP optics, then the `.cube` and XMP look renderer. Qualify the supported
subset in the portable owner build. The broader authored Looks and rendering-profile work follows later.

## Waiting for the owner

- **Visual Studio update for AI on the GPU:** GreyCard's WebGPU ONNX Runtime must be linked with MSVC toolset 14.51 or newer;
  this machine has 14.44. Updating Visual Studio Build Tools is a system change, so it waits for you. AI masks and denoise
  already work (bit-identical to GreyCard) on the CPU.
- **exiv2 full port?** Byte-identical export files (P6-08) need exiv2's exact EXIF/XMP/IPTC serialisation. A full exiv2
  port (also used by darktable to read metadata, so it helps bridge-free work) is a new library port: owner's call.
- **Loupe ring:** decided (owner, 2026-12-21): **keep the original look**; the P5-29 dual-tone rim was reverted. Screenshots were in `C:\Dev\LUMINEXIS_data\review\loupe-p529`.
- **Sharpening review:** calibrated defaults are Amount 0 (off by default), Radius 1, Detail 25, Masking 55. Review renders
  and Alt previews are in `C:\Dev\LUMINEXIS_data\review\sharpen-p495`.

- **Overlap decisions:** which implementation (darktable or GreyCard) wins for dehaze, defringe, CA, crop and
  perspective, heal and clone. Reports and recommendations: `docs/design/overlap/SUMMARY.md`; dehaze/defringe renders in
  `C:\Dev\LUMINEXIS_data\review\overlap-p528` (one photo only; better test photos would raise confidence).
- **Final look and feel** of the new panels and workspaces.
- **Release build timing.**
- **Any jump in scope or new dependency.**
- **Full lcms2 port:** only after the app is complete (owner decision).

## Job queue (2026-12-21, at most 2 agent jobs at once, owner rule)

Stopped mid-run to cut machine load. Each worktree keeps its work so far, and each job resumes with a "continue" prompt,
in this order:
1. P7-05 part 11: read-only safety (running).
2. P6-23: crop and geometry (test-build blocker).
3. P6-18: Import window.
4. P6-26: mask groups, thumbnails, Shift+W/Esc.
5. P6-19: edit copy/paste/sync, plus the Navigator toggle.
6. P6-24: heal, clone and AI Remove/Heal.
7. P6-25: the Effects panel.
8. P5-34: Presence.
9. P4-97 part 3: exiv2 makernotes.
10. P5-31 part 5: AI masks on the GPU.

Inserted after 7 (Effects): **P5-37 chromatic aberration**, exact ports of darktable `cacorrect` and `cacorrectrgb`,
with GPU twins and a Lightroom-style "Remove chromatic aberration" checkbox in Optics (owner decision).

Brand (owner approved C3-final, 2026-12-21; assets in docs/brand): queued small job **P6-27**. It wires the window
icon and the Windows exe icon resource (luminexis.ico; check the offline cargo cache for a resource crate first), uses
the splash card in the About box and the first-run welcome, and adds the GitHub social preview image to the release
checklist. macOS .icns comes later, from icon-macos-1024.

Priority (owner, 2026-12-21): partly built or small items come first. Up to 4 workers.
- Running:
  - crop part 4;
  - mask groups (P6-26);
  - edit sync and the Navigator toggle (P6-19);
  - Presence (P5-34).
- Next small items:
  - hide Map, plus brand integration (P6-27), as one small job;
  - then heal and clone, Effects, chromatic aberration, and the Print redesign.

## Core-first gate (owner, 2026-12-21)

There are no new module ports until all of the core (RAW decoding and the whole Develop pipeline, including masks,
thumbnails and Export) is native, in the Develop GPU graph, and at speed parity with darktable's fastest backend or
better. The tracking is in `docs/CORE-AUDIT.md` (P7-08, measuring now).
- **Paused:** ashift/perspective (WIP saved on p623-crop-geometry), heal/clone, Effects, chromatic aberration, and
  exiv2 makernotes.
- **Running:**
  - P7-05 part 13 (bridge-free coverage, then the Native default);
  - P5-34 part 2 (Presence on the GPU);
  - P7-08 (core audit);
  - P6-27 (Map hidden, brand).
- **Next:** mask groups part 2 (masks are core), then one job per audit gap, in order of user impact.

**Widened the same day (owner):** NO new development of any kind until EVERY completed item has:
- total parity, except decided divergences;
- speed at or better than the reference's best;
- a GPU twin wired into the app.

CPU-by-nature work (RAW bitstream decoding, metadata, file I/O, the catalogue) stays on the CPU.
- **Also paused:** P6-27 (Map hide, brand), and the crop UI finishing.
- **Running:**
  - P7-05 part 13 (bridge-free coverage);
  - P5-34 part 2 (Presence on the GPU);
  - P7-08 (completion audit of everything completed);
  - P6-26 part 2 (mask groups merge, speed and copy/paste).

- Verification note: lx-pipe tests/presence_twin.rs needs P534_ORACLE_DIR=D:\Dev-temp\luminexis\P5-34\target\oracle (darktable OpenCL captures); without it the test panics by design.
