# LUMINEXIS priorities

The official order by which every decision is made, by the owner and by every agent. It was set on 2026-12-22. When
two pieces of work compete, the higher priority wins. When a rule below conflicts with an older document, this file
wins.

**The goal is productivity: close real things, fast, and ship them.**

## Priority order

1. **Safety.**
   - Originals are never modified (read-only, hash-checked).
   - No data loss, and no crash in the core flow.
2. **Off the bridge.**
   - Native is the default renderer.
   - The app builds and runs with no darktable runtime (WP6).
   - darktable remains only as a test oracle.
3. **The core: native, on the GPU, and fast.**
   - The core is RAW decoding plus the entire Develop pipeline (Fit, slider drags, Loupe, masks, denoise, sharpening,
     Presence, geometry).
   - Each item needs perceptual parity with its reference, a GPU twin wired into the app (except CPU-by-nature work:
     RAW bitstream decoding, metadata, I/O, the catalogue), and speed at or better than darktable's fastest backend.
   - Tracked in `docs/CORE-AUDIT.md`.
4. **The other completed items** (thumbnails, Export, Import, Library, Color analysis, sync and history): the same
   bar as the core. Measure first; fix only what actually misses.
5. **New modules and features.** Only after 1-4 are closed.

## Decision rules

Every module follows [`PERFORMANCE.md`](PERFORMANCE.md) from the start; its filled-in checklist is part of the result.

1. **Visible over invisible.**
   - Perceptual parity counts as a pass: max abs difference at or below 1e-5 in linear float, or within 1 code value
     at 16-bit, or ΔE2000 below 0.5 on real photos.
   - Record the number and move on. Never spend time or budget investigating, re-running or blocking a merge on
     floating-point rounding.
2. **Close concrete gaps first, in this order:**
   1. a crash, or data at risk;
   2. a file that won't open;
   3. wrong visible output;
   4. a visible speed gap.

   Never park a closable functional gap as a "known issue" while working on anything invisible.
3. **Merge when green, then iterate.**
   - Work that is correct (perceptually) and passes the suites lands on main the same hour.
   - Leftovers become the next task. They don't hold the merge back.
4. **Keep every slot busy.** Up to 4 workers, always loaded with the highest open priority. Never leave a slot idle, never pause or stop a running job (restarting costs more; owner, 2026-12-22),
   and never stop real work to save budget unless the owner says so.
5. **Use the cheapest capable model:**
   - **DeepSeek** runs suites, corpus checks, benchmarks and verification, and digests logs.
   - **DeepSeek is the default for every job** (fixes, UI, research, audits, runs) (owner, 2026-12-22).
   - **Grok** only for genuinely hard porting or numerics, or after DeepSeek has tried and failed.
   - **Sol** only when the Cursor models can't do the job.
   - **Claude** (the integrator) writes specs, merges and decides. It does not read raw logs.
6. **Bounded jobs.**
   - Every job has a clear done condition and a stop condition.
   - A job that isn't converging writes up its findings and stops. No looping.
7. **Small, frequent merges; one owner per hot file.** Work that touches the same core file (such as the Develop
   worker) goes to one job at a time.
8. **Don't change course mid-job.** Priorities change only on the owner's word. A running job is redirected only when
   it is working on the wrong priority.
9. **Decide, don't ask.**
   - When the next step follows from this list, take it.
   - Ask the owner only for genuine product decisions, and always with a recommendation.
10. **Report results, not activity.** Send one line to the owner when something lands on main, plus any decision
    needed. No long status essays.

## Definition of done

A task is done when:
- it is merged to main;
- the suites pass;
- originals are unchanged;
- perceptual parity and speed are met (or the remaining gap is a recorded next task);
- `docs/STATUS.md` and README are updated when user-visible status changed.

## Owner decisions

- 2026-12-22: AMaZE and LMMSE match darktable's multi-threaded result at a fixed 32 OpenMP threads (static schedule), not single-thread.
- 2026-12-22: Map (hidden) and Print (being redesigned) are excluded from the priority-4 'completed items' gate.

- 2026-12-22: NO trial build goes to the owner until it measures at or faster than darktable 5.6.2 on the REAL APP PATH (actual binary, default engine, offscreen at the owner's window sizes and DPI): slider drags, strips, touch editing, first zoom and zoomed edits on 24 and 45 MP RAWs. Below that, the owner gets the measurement table, not a build.

- 2026-12-22: CPU first. Builds B and D (and any pipeline work) must match or beat darktable 5.6.2's CPU on the real app path (offscreen) for Fit drags, zoom, zoomed edits and export, BEFORE further GPU work. GPU work resumes only after the CPU gate passes.

- 2026-12-23: Vibrance and Saturation: the owner approved Option 1 in docs/design/overlap/vibrance-saturation.md for both controls (P8-33, queued after P8-32). Lightroom is a guide, not a parity target.
- 2026-12-23: Control surface: approved per docs/design/overlap/control-surface.md ("Owner decision"). Sharpening unchanged; tone mappers get Basic and Advanced folds; the Colour Calibration panel stays, as the spec has it. Items that were in the original spec and are missing from Develop come first, starting with the Tone Curve.
- 2026-12-23: Control budget: at most about 100 controls in Develop outside Advanced folds; one panel open by default; about 6 visible controls per panel. No demosaic menu and no vignette Saturation slider. Details in docs/design/overlap/control-surface.md.
- 2026-12-24: Meeting or exceeding darktable on EVERY metric (picture, CPU, GPU, zoom, Loupe, Export) stays the goal, but it is not a condition for merging. This replaces the 2026-12-23 rule that held build D back.
  - Work merges when it is safe, the suites pass and it is no worse than main for the user.
  - Every remaining gap is listed with its numbers in the same commit, and work on it continues at once.
  - No new module or feature starts while a gap is open. Gaps never slide in favour of new work.
- 2026-12-26: New modules start again once these four gaps are closed: (1) Clarity at 100 % on the GPU, alone and with Texture and Dehaze; (2) refined, AI, path and local-sharpening masks that render the whole photo at 100 %; (3) photos above about 134 MP on the GPU; (4) the missing equal-work comparisons with darktable, with a fix for every place where it turns out ahead. The remaining gaps are then worked on alongside the modules, not dropped: CPU drags with the Mixer or all three Presence controls, CPU drags at 5760x3240, graphics memory of Dehaze and of Clarity at 24 MP, and Exposure on the GPU (0.01 ms).
- 2026-12-23: No thread limits: tests, benchmarks and builds use all 32 threads, on both sides of a comparison.
- 2026-12-23: Astra 6.3 reviews and fixes the pipeline code; DeepSeek runs all tests, measurements and results.
- 2026-12-23: One Auto button that mirrors Lightroom's: Exposure, Contrast, Highlights, Shadows, Whites, Blacks, Vibrance and Saturation. It does NOT change white balance, which has its own Auto in the WB menu. Not a Tone Auto button. No Midtones slider.
- 2026-12-27: The new Vibrance and Saturation were shown as before/after pictures on four photos and approved as they are (P8-33).
- 2026-12-27: A camera profile brings its contrast curve. A checkbox with the profile turns it off, it is ticked when a profile is chosen, and the choice is saved with the edit. The curve replaces the tone mapper.
- 2026-12-27: The default render curve for profiles without a curve of their own may ship, with its credits and the Adobe DNG notice. It is the only Adobe data in the project.
