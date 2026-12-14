# P2-02 — `lx-semantic`: control registry for Basic and White Balance (slice 2)

**Objective.** Build the semantic control layer that sits between the UI and darktable params, covering the Basic panel
and White Balance. The UI writes canonical semantic state; this crate composes the native params. That composition
never accumulates deltas, and no two controls silently overwrite the same native field.

**Read first:**
- `CLAUDE.md`
- `LUMINEXIS_README.md` §6, especially the panel table and the control-contract paragraph at about line 160
- `docs/ui/DEVELOP-UI.md`
- `docs/PORTING.md`
- the dossiers in `docs/ports/`: `exposure.md`, `sigmoid.md`, `colorequal.md`

For any other module you map to, read its C source in `spikes/s4_dt_build/src/src/iop/` (read-only). The source is the
specification. Write a short mapping dossier with file:line references for each binding you choose.

## Requirements
1. **Mapping doc.** Write `docs/ui/CONTROLS.md`. For each control, give:
   - stable ID;
   - label;
   - display range;
   - neutral value;
   - units;
   - step and fine step;
   - variation-strip step;
   - scope (global, or global+local);
   - native bindings (module, field, transfer function from semantic value to native value);
   - ownership policy;
   - the controls it interacts with;
   - reset semantics;
   - the test fixture idea.

   Controls:
   - **Basic:** Temp, Tint, Exposure, Contrast, Highlights, Shadows, Whites, Blacks, Vibrance, Saturation.
   - **White balance** as presets: As Shot, Auto, and the standard illuminants.

   Prefer darktable's scene-referred modules:
   - Temp/Tint → color calibration (CAT) or temperature; justify the choice from the source.
   - Exposure → exposure.
   - Contrast → sigmoid or filmic contrast; check which mapper is the project default.
   - Highlights/Shadows/Whites/Blacks → tone equalizer bands, or sigmoid/exposure targets; justify.
   - Vibrance/Saturation → color balance rgb.

   Never imply equivalence with Lightroom numbers.
2. **Crate.** Add `luminexis/crates/lx-semantic` to the workspace. It is std-only, plus `serde` if you need it.
   - `ControlId` and a `Registry` holding the specs above as data.
   - `SemanticState` (a canonical value per control, plus a version).
   - `compose(&SemanticState) -> Vec<NativeWrite { module, field, value }>`.
   - Ownership checks: a test fails if two controls write the same native field without a declared composition rule.
   - Parsing for the command bar: `parse_command("shadows +20") -> Command`. This is deterministic and handles relative
     and absolute values, aliases ("warmer" / "cooler", "brighter"), and unknown text as a search.
3. **Tests.**
   - Every control's neutral value composes to the module defaults. Verify this against `lx-dtbridge`
     `get_param(...)` on a loaded RAW if feasible; otherwise against the defaults listed in the dossiers.
   - Composition is idempotent: composing twice gives the same result.
   - Reset.
   - Parser cases.
   - One end-to-end test: set Exposure +1 EV via the semantic layer and the bridge, render, and check that the mean
     linear luminance roughly doubles (within 3%).

**Rules:**
- No git.
- Never touch `ports/`, `spikes/` (read-only), `lx-app` (another agent is building it) or ChromaScope.
- Originals are read-only.
- Network access for `cargo fetch` is fine.
- Be token-economical.

**Deliverable.** `docs/tasks/P2-02-result.md`: the decisions you need Opus to confirm, listed first, then the test output.
