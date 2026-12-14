# P4-06 — Rendering characters, first build on the bridge (Sol)

**Objective.** Build the owner-approved **Rendering characters** experience (`docs/ui/DEVELOP-UI.md`, the "Rendering
characters" section and principle 7, *innovative AND intuitive*; `docs/tasks/P4-05-result.md`) in `lx-app`, using
darktable's own AgX, Sigmoid, Filmic rgb and Base curve modules through `lx-dtbridge` (strangler: the Rust ports swap in
later without UI changes).

**Read first:**
- `CLAUDE.md`
- `docs/ui/DEVELOP-UI.md`
- `docs/ui/CONTROLS.md`
- `docs/adr/ADR-002-quality-efficiency-gates.md`
- `docs/tasks/P4-05-result.md`
- `docs/tasks/P4-02-ui-complexity-counts.md`
- `lx-semantic` (registry, `compose`, ownership tests, `required_modules`)
- `lx-app`: the controller, worker, photo interactions and variation strip from P3-06
- `lx-dtbridge` `Engine::add_module`, `set_enabled`, `set_param`, `get_param`
- the mapper sources `spikes/s4_dt_build/src/src/iop/{agx,sigmoid,filmicrgb,basecurve}.c`, read-only, for param names,
  ranges and defaults

## Requirements
1. **The semantic layer** (`lx-semantic`):
   - Add a `RenderingCharacter` choice: AgX | Sigmoid | Filmic | BaseCurve. The default is the project workflow's default
     (sigmoid; `CONTROLS.md` line 5).
   - **Exactly one** mapper module is enabled at a time. The others are disabled, and their values are kept, so that
     switching back restores them.
   - **Rebind Basic Contrast away from sigmoid.** Contrast must be mapper-independent. Bind it to
     `colorbalancergb.contrast` (scene-referred, with grey fulcrum; check the field name, range and fulcrum default in
     `colorbalancergb.c`).
     - Keep a monotonic transfer with an exact neutral.
     - Update `CONTROLS.md` with the decision, its rationale and file:line references.
     - Update the ownership tests: no Basic control writes any mapper parameter. Add a test that enumerates every
       mapper's fields and checks this.
   - Mapper parameters are a new semantic group, `rendering.<mapper>.<param>`. Each one's ID, range, neutral (the
     darktable default), units and step come from the source.
   - Neutral and reset semantics follow P2-03: neutral equals the loaded state.
2. **Compare characters** (`lx-app`):
   - A Rendering panel under Basic, collapsed by default, showing the active character's name and a **Compare
     characters** button. `R` and the command bar ("compare characters", "agx", "filmic", …) also open it.
   - It shows four tiles, one per character, each a **real full fit-resolution render** of the current state with that
     mapper. Reuse the variation-strip machinery: revision-tagged, cancellable and stale-dropping, with per-tile render
     state.
   - Hover or focus previews that character on the main canvas. Click or Enter applies it (one history entry). Esc
     cancels. The active character is clearly marked, and so is preview vs applied.
   - Switching character keeps every Basic value; test this.
3. **Advanced: one complete panel.** Rendering › Advanced for **Sigmoid** with every user-facing parameter from
   `sigmoid.c` `gui_init`:
   - grouped as darktable groups them;
   - each with the standard behaviour (typed values, double-click reset, Alt fine steps, focus-only wheel, changed-dot);
   - reachable by the command bar.

   For AgX, Filmic and Base curve, Advanced shows "Full controls coming", with the character switch still fully working.
4. **Innovative AND intuitive check.** For each new interaction, write one line in the result: what is innovative, and why
   a Lightroom user will find it intuitive. If you can't write both, simplify it to the Lightroom-like convention.
5. **Tests and evidence:**
   - Ownership: no Basic → mapper writes, and exactly one mapper enabled.
   - Switching AgX → Filmic → Sigmoid keeps the Basic values, and undo restores the previous character
     **bit-identically** (render hash).
   - Compare apply equals a direct set of the same character (identical render hash). Esc leaves the state untouched.
   - Contrast neutral is bit-identical to the loaded render, and Contrast is monotonic: mean-luminance spread grows with
     the value.
   - Screenshots under `docs/ui/shots/`: `p4-06-compare.png`, `p4-06-advanced-sigmoid.png`, `p4-06-basic.png`. These
     are offscreen only.
   - `--bench-latency` adds "compare open → first tile" and "→ all four tiles".
   - Originals hashed before and after.
6. **The environment cannot run cargo.** Write the code and tests carefully, and in the result list the exact commands
   for DeepSeek to run.

**Rules:**
- No git.
- Don't touch `ports/`, `spikes/`, `lx-chroma` or `lx-pipe`.
- Only touch `lx-dtbridge` if a missing API forces it, and document why.
- No GUI windows. Never use reduced-resolution previews.

**Deliverable.** `docs/tasks/P4-06-result.md`: what was built, the Contrast rebinding decision, the innovative/intuitive
lines, the commands, and open issues.
