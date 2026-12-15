# P5-09: colour-relationship fitting and advice in Rust, wired into the app (Sol, medium effort)

**Problem.** The real app's Harmony row shows "Relationship fitting unavailable". The text is hard-coded at
`luminexis/crates/lx-app/ui/shell.slint:191`. The six relationship chips have no fit scores, and there is no advice,
hover preview or apply, because ChromaScope's fitting was never ported to `lx-chroma` (slice 1 ported only the
analysis).

**Part 1: port (bit-identical to the Python oracle).**
- **Source:** ChromaScope (read-only) `C:\Dev\ChromaScope\chromascope\harmony\__init__.py` (`normalized_wheel`,
  `sector_distance`, `_score_rotations`, `_fit_continuous`, `_fit_template`, `fit_at`, `fit_relationships`,
  `analysis_from_arrays`, `analyze_harmony`, clusters, skin check) and `chromascope\advisor\harmony_rules.py` (the
  advice text, priorities and ranges). See `docs/HARMONY.md` in ChromaScope for the templates and thresholds.
- **Into `lx-chroma`:** new modules `harmony.rs` and `advice.rs`.
- **Oracle:** generate fixtures with ChromaScope's own venv (`C:\Dev\ChromaScope\.venv\Scripts\python.exe`). Use the
  lx-chroma slice-1 fixture images plus synthetic hue distributions for each relationship, with skin cases. Gate **discrete outputs exactly** (the relationship chosen, rotation bins, priorities and advice text) and continuous
  values (fit scores, angles) within a proposed f64 tolerance, as slice 1 does (its wheel gate is 1e-5°).
- **Hidden dependency** (P5-10 inventory): `harmony/__init__.py` needs `CB_SCALE`/`CR_SCALE` from
  `chromascope/analysis/skin.py`. Port those constants and their derivation too.
- ChromaScope must never be modified.

**Part 2: wire into lx-app.**
- **Chips:** the Auto chip plus the six relationship chips show their fit % (as the prototype does,
  `prototypes/develop-v2.html` `adviceCalc`/RELS). Clicking a chip pins that relationship.
- **Advice card:** ChromaScope's advice text, plus the S/M/H ghost markers on the Live wheel showing where the advice
  moves the grade.
- **Hover:** preview the advice on the photo; **click:** apply it through the existing colorbalancergb bindings.
  - The mapping must use colorbalancergb's full range (`docs/ui/V2-DESIGN.md`, wheel geometry).
  - The end-to-end calibration proof stays in P5-04. Note any approximation explicitly in the result.
- Regenerate the offscreen screenshots (`--screenshot-v2`). The Harmony row must show a real fit.

**Rules:**
- No git.
- Edit only `lx-chroma`, `lx-app` and the result file.
- Use `cargo --offline`.
- No GUI windows; offscreen only.
- The existing lx-app tests must pass.

**Report** in `docs/tasks/P5-09-result.md`, written first and updated as you go.
