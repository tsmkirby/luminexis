# P4-14 — Native GPU editing pipeline, v0 (Grok)

**Why.** After P4-12, exposure and sharpen beat darktable's best on CPU threads. sigmoid (70 vs 16 ms), colorbalancergb
(434 vs 18 ms) and colorequal (1607 vs 297 ms) lose only to darktable's **OpenCL** path. ADR-002's "split pipe"
architecture wins that:
- darktable (the bridge) computes RAW → linear Rec.2020 working space **once per image**, and it is cached;
- a native **Rust/wgpu** pipeline runs the editing modules on the GPU, then the display transform, straight to the
  canvas.

**Read:**
- `docs/adr/ADR-002-quality-efficiency-gates.md` (the split pipe; total efficiency; GPU twins within a **measured
  perceptual tolerance** of the bit-exact CPU reference, whose test stays)
- `docs/bench/BASELINE.md`
- `docs/tasks/P4-12-result.md`
- `docs/SOURCING.md` tier 3: GreyCard's `greycard-gpu` (`plumbing.rs`, `memory.rs`, `transfer.rs`), its CPU-reference /
  WGSL-twin test pattern and its `stages.rs`, as **references** (read them, don't lift them)
- `luminexis/crates/lx-pipe`, `lx-dtbridge` (taps), `lx-app/src/display.rs` (today's CPU display encode)

## Build, in `luminexis/crates/lx-pipe` (new modules; keep the live-swap registry intact)
1. **The GPU core:**
   - a wgpu device/queue, shared with the UI later (Slint femtovg-wgpu, as GreyCard does; not this task);
   - a buffer pool;
   - a typed **stage graph** in darktable pipe order;
   - upload of the cached working-space image **once**; a stage only re-runs when its params change;
   - kept intermediates, so a slider re-runs only the stages from the edited one onwards.
2. **WGSL twins, first set:** exposure, sigmoid, and the display transform (linear Rec.2020 → sRGB with the TRC, as
   `display.rs` does). Each has a CPU reference: the bit-exact ports in `ports/`.
3. **Tolerance, measured not assumed:**
   - run each twin against its CPU reference on the oracle fixtures plus the corpus at Fit 1600;
   - report max abs, the p99.9 error, and ΔE OKLab (×100) after the display transform;
   - propose a per-module tolerance from that measurement, and record it in the result for Opus to approve. **Do not
     set it in tests until approved.** For now the tests assert the measured value with a small margin, and log it.
4. **The working-space tap:** get the cached linear Rec.2020 input from the bridge, after colorin and channelmixerrgb (WB)
   and before exposure, at Fit 1600, through the existing tap mechanism (`pre:exposure`; see `docs/tasks/P1-08-result.md`
   and the `lx-dtbridge` taps).
5. **Bench:**
   - one GPU frame for exposure + sigmoid + display at 1600 and at full resolution, after the cached upload;
   - the same with a slider change (only the stages from exposure onwards re-run);
   - compare with darktable's OpenCL module times (BASELINE table B) and with today's 62 ms app frame;
   - GPU memory used.

**Not in scope:** wiring into `lx-app` (next task); colorbalancergb, colorequal and AgX twins (next, after the core is
proven).

Build and test yourself; in PowerShell, prepend `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`.

**Rules:**
- No git.
- Don't touch `lx-app`, `spikes/`, or `ports/*/tests` (the bit-exact tests stay).
- No GUI windows (headless wgpu only).
- Never use reduced-resolution previews.

**Deliverable.** `docs/tasks/P4-14-result.md`: the architecture (one diagram), the measured tolerances, the bench vs
darktable, and open issues.
