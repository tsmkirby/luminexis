# P3-09 — `lx-chroma` slice 1: ChromaScope colour core and hue analysis in Rust (Sol)

**Objective.** Start moving ChromaScope's analysis to Rust (`docs/SOURCING.md` tier 4, BUILD). The Python package at
`C:\Dev\ChromaScope\chromascope` stays the **oracle** and is read-only. This slice feeds the Live wheel (DEVELOP-UI
interaction 5): the photo's hue/chroma cloud on the standard wheel.

**Read first:**
- `docs/SOURCING.md`
- `docs/MIGRATION.md`
- `docs/tasks/P3-04-inventory.md` §4–5 (ChromaScope inventory)
- `spikes/s2_chroma_rs/`: an earlier Rust spike (~425 LOC). Its status is in `docs/phase0/S2-result.md`, with two open
  residuals: the wheel table is off by 1.07e-4° against a 1e-5° target, and the histogram L1 by 2.0e-5 against 1e-6.
  Reuse what is right, and find and fix the residual causes; never loosen the targets.
- The ChromaScope sources:
  - `chromascope/color/wheel.py`;
  - `chromascope/analysis/hues.py` and `analysis/color.py`;
  - whatever OKLab, CIELab and transfer helpers they call (`chromascope/color/`);
  - `chromascope/advisor/rules.py`;
  - and their tests in `C:\Dev\ChromaScope\tests`.
- `C:\Dev\ChromaScope\CLAUDE.md` for the ChromaScope rules: it is read-only, deterministic, colour-only advice, and
  never names an editing application.

## Requirements
1. **Crate.** Add `luminexis/crates/lx-chroma` (std + `serde`), registered as a workspace member in
   `luminexis/Cargo.toml`. Add only your crate to the members list; another agent's `crates/lx-pipe` entry is already
   there, so leave it.
   - The colour core: sRGB/linear transfer, linear Rec.2020 ↔ XYZ ↔ OKLab, and CIELab where ChromaScope uses it, with the
     exact constants and order from the Python code.
   - The wheel: `oklab_to_wheel`, `wheel_to_oklab`, `wheel_name` and `ang_diff`, on the standard wheel (red 0°, yellow
     60°, green 120°, cyan 180°, blue 240°, magenta 300°).
   - The hue/chroma analysis from `hues.py` (histograms and weighted hue cloud), with an API that takes a linear Rec.2020
     float image (the app's render), so `lx-app` can call it on the preview.
   - The rules from `advisor/rules.py` that slice 1 needs.
2. **Oracle fixtures.**
   - Write `tools/chroma_oracle/export.py`, run with `C:\Dev\ChromaScope\.venv\Scripts\python.exe`. It exports Python
     results for deterministic inputs (synthetic ramps and patches, plus a few corpus-derived preview arrays: decode them
     with ChromaScope's own ingest, read-only) to `luminexis/crates/lx-chroma/tests/fixtures/` (small; JSON or `.f32`).
   - Your sandbox cannot run Python or cargo, so write the exporter and the tests and state the exact commands. A
     DeepSeek run will execute them and report.
3. **Tests.**
   - Rust vs Python on every fixture. Tolerances come from the S2 targets (1e-5° on the wheel, 1e-6 histogram L1) or
     tighter. Where Python uses float64, use f64.
   - Report the residuals honestly.

**Rules:**
- No git.
- Never modify ChromaScope, `spikes/`, `ports/`, `lx-dtbridge` or `lx-pipe` (another agent is working there), or `lx-app`.
- Originals are read-only.

**Deliverable.** `docs/tasks/P3-09-result.md`:
- the API;
- the mapping from each Python function to its Rust counterpart;
- the exact commands for DeepSeek to run;
- the expected risks.
