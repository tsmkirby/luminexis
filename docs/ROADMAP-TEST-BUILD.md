# Roadmap to the first public test build

Defined 2026-12-21. This is the shortest dependable path to a Windows test build that outside photographers can install and
use for real editing. "Test build" means a feature-limited preview, not a finished release. Each phase has exit criteria.
Items marked **(owner)** need a decision before that phase can finish.

## What the test build must do

A photographer can:
1. install it;
2. import photos from a card or a folder;
3. cull them in the Library;
4. edit them in Develop, including crop and masks;
5. export JPEG/TIFF/PNG.

None of this may damage originals, crash, or leave them unable to report problems.

## Phase 1: Safety and the engine (gate for everything else)

- **Read-only originals:** fix the load path that needs write access to a photo (P7-05 part 11). Then add a gate that
  fails if any code path opens an original for writing. This is a hard blocker.
- **Native engine as the default:** finish the promotion checklist in `docs/ports/native-pipeline.md`:
  - full GPU integration in Develop;
  - integrated export and frame-parity replays;
  - the full app suite under Native.

  Then flip the default.
- **Bridge-free (WP6):** remove `lx-dtbridge` from the app's production dependencies, so the build ships without
  darktable's runtime. **Decided (owner): required for the first test build.**
- **Exit:** every suite green under Native, with zero write-mode opens on originals, and the app builds without
  `lx-dtbridge`.

## Core-first gate (owner, 2026-12-21)

Before any new module port: all of the core (RAW decoding and the whole Develop pipeline) is native, on the GPU, and
at or above darktable's speed. Tracked in `docs/CORE-AUDIT.md`. Phase 2's new modules (perspective, heal and clone,
Effects, chromatic aberration) wait for this gate.

## Phase 2: The minimum editor

**Running or done:**
- Import window (P6-18, running);
- copy, paste and sync of settings (P6-19, running);
- Presence: Texture, Clarity, Dehaze (P5-34) - **essential (owner)**;
- sharpening, profiled and AI denoise, lens correction, Defringe, masks with AI masks (done);
- Library culling and filters, and Export (done).

**Missing, and needed:**
- **Crop, straighten, rotate 90°, flip and perspective.** These have no interface today. **Decided (owner): the blended
  design** from `docs/design/overlap/crop-perspective.md`, meaning darktable's geometry engine (crop, flip, and ashift for
  perspective; exact ports) with GreyCard's normalised geometry model and direct on-photo handles. Lightroom-style
  controls: aspect presets, an angle slider, drawing a straighten line, an overlay grid, and Upright-style automatic
  perspective.

**Decide what is in or out of the first build (owner):**
- **Chromatic aberration:** **decided (owner): darktable** `cacorrect` (raw, Bayer) plus optional `cacorrectrgb`, exact
  ports. **Essential (owner).**
- **Effects** (vignette, grain, glow): **decided (owner): GreyCard for all three**, as P5-35 recommended. **Essential (owner).**
- **Heal and clone:** **in**. **Decided (owner): GreyCard's Heal, Clone and Fill, plus AI Remove (LaMa, RORem) and AI
  Heal (LaMa, optionally MI-GAN for live preview). No AI clone.** Building (P6-24).
- **Workspaces (owner):**
  - Color, Slideshow and **Print**: in. Print stays visible, so its redesign is in scope.
  - **Map: hidden.**
- **Exit:** the core flow (import, cull, develop with crop, export) works end to end on the corpus, with Fit edits
  under 150 ms.

## Phase 2 follow-on: Import Lightroom profiles

After the native/core gates and existing editor work, add a Windows-first **Import Lightroom Profiles** workflow
for the local owner test build. The [implementation plan](design/ADOBE-PROFILE-IMPORT.md) defines the first
renderable subset and the checks required before enabling it.

- Discover locally installed profiles and accept user-selected files or folders. Import camera DCPs, lens LCPs,
  and XMP looks with stable IDs and a report for incompatible or unresolved profiles.
- Apply qualified camera profiles in Develop, lens profiles in Optics, and XMP looks in a Look picker that shares
  its RGB LUT renderer with `.cube`. Include Adobe Color and representative Vintage, Artistic, Modern, B&W,
  and Film-Inspired looks in compatibility checks.
- **Exit:** a tester can import, apply, save, reopen, and export a photo using the supported profiles, with the
  same selected versions in Develop, Loupe, and Export. The stock pipeline keeps its existing parity gates.

## Phase 3: Robustness

- **GPU fallbacks:** Vulkan, then DirectX 12, then a software adapter or CPU, with a clear message. Test on NVIDIA, AMD
  and Intel GPUs, on Windows 10 and 11.
- **Crash handling:**
  - a crash log written locally;
  - on next start, an offer to open it for a bug report;
  - no automatic upload.
- **Catalogue safety:**
  - an automatic catalogue backup before any schema migration;
  - backup and restore commands.
- **Errors:** human-readable messages for unsupported files, missing GPU features, and full disks.
- **Soak and scale tests:**
  - an 8-hour edit and export loop;
  - a 50,000-photo library;
  - low-memory and 4K/8K-display checks.
- **Exit:** no known crash in the core flow; zero test failures across 5 runs under load.

## Gate: the owner tests a local build (before any installer)

- After phases 1-3, build a **portable release build**: a self-contained folder with everything the build will bundle,
  plus a `README-TEST.txt` covering what to try, known issues and where logs go. Include a profile-import exercise
  and the supported formats and limitations.
- The owner runs and tests it locally. Packaging (phase 4) starts **only after the owner signs off** (owner, 2026-12-21).
- Each round of owner feedback is fixed, and a new local build is handed over, until sign-off.

## Phase 4: Packaging and distribution

- **Installer (owner): a WiX MSI, unsigned**, with install notes explaining the SmartScreen warning. Code signing and MSIX
  can come later.
- **What the build bundles:**
  - the camera data, lensfun database and noise profiles;
  - the ONNX Runtime DLLs, including WebGPU;
  - fonts;
  - shader caches built on first run.

  AI models are downloaded on first use, after the licence sheet.
- **Install and uninstall:** a per-user install; uninstall keeps the catalogue and edits unless the user asks to remove
  them.
- **First run:** a short welcome, the GPU check, choosing a catalogue location, and importing the first photos.
- **Versioning:** a version such as `0.1.0-test.1` shown in About. Update checks are off; testers download new builds
  manually.
- **Exit:** a clean install, use and uninstall on a fresh Windows 10 and Windows 11 virtual machine and on two physical
  machines.

## Phase 5: Legal, documentation and feedback

- **Licences:**
  - GPL-3.0 compliance: the source is public on GitHub, with the matching tag for each build;
  - an About box with licences and THIRD_PARTY notices (the About command was approved by the owner);
  - the AI model licence texts shown before download.
- **Documentation:**
  - a getting-started guide;
  - keyboard shortcuts;
  - a known-issues list;
  - system requirements.
- **Feedback:** GitHub Issues with bug-report and feature-request templates, and a "Report a problem" menu item that
  opens a pre-filled issue. No telemetry.
- **Exit:** documentation published, and the issue templates live.

## Phase 6: The test build release

- A release checklist: suites green, installer tested, notes written, known issues listed.
- Release notes, a git tag, and a GitHub Release with the installer and checksums.
- **Audience (owner): public straight away**, as a GitHub Release.

## Decisions needed from the owner

**Decided (2026-12-21):**
- bridge-free required;
- crop and perspective use the blended design;
- Map hidden, while Print, Color and Slideshow are in (Print's redesign is in scope);
- chromatic aberration, Effects and Presence are essential for the test build;
- a WiX MSI, unsigned with notes;
- public straight away;
- Effects: GreyCard vignette, grain and glow;
- chromatic aberration: darktable `cacorrect` + optional `cacorrectrgb`;
- heal and clone: GreyCard plus AI Remove and AI Heal, with no AI clone.

- platform: Windows 10 and 11 x64 first; macOS follows after the owner approves the Windows build.

No decisions are open.

## Not in the first test build

The darktable map view port, tethering, slideshow video export, the Color workspace additions (moodboards, the 3D
colour space, colour cards), the full LUMINEXIS-authored Looks and rendering-profiles system, advanced Adobe
profile variants and Lightroom develop-preset or catalogue migration, the full lcms2 port, and Linux builds.
macOS comes next (below).

## After Windows sign-off: macOS (owner, 2026-12-21)

- Once the owner approves the Windows build, the owner sets up a remote session on a Mac. There, the build is checked on
  macOS (Apple silicon), with wgpu on **Metal**, ONNX Runtime on macOS (CoreML or WebGPU), and the GPU twins and parity
  gates rerun on Metal.
- **Until then, keep the code portable:**
  - Windows-only code (Recycle Bin, DLL loading, removable-drive detection for Import, file associations, the MSI) goes
    behind `cfg(windows)` with a stated macOS counterpart (Trash, dylibs, mounted volumes, a .app bundle and DMG).
  - No new Windows-only dependency without a macOS equivalent noted in the result file.
