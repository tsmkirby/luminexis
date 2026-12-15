# P4-22 — Capture oracle fixtures for toneequal and channelmixerrgb (DeepSeek, medium)

Do what P4-04 and P4-15 did (`tools/module_oracle`: `plan.rs` for RGBA modules, `rawplan.rs` patterns as needed), now
for:
- `docs/ports/toneequal-fixtures.json`
- `docs/ports/channelmixerrgb-fixtures.json`

Read both dossiers **including the Sol reviews** first. Sol defined:
- the `$profile` RAW state, `$tile` (crop and halo comparisons) and `$backends` (separate captures);
- the missing runner support for these directives and for channelmixerrgb **array** fields.

Add that support to the capture tool. **Prioritise the CONTROLS.md-bound cases**, the ones our Basic and WB sliders
drive.

**Rules:**
- CPU captures only, unless a `$backends` case asks for OpenCL; record it.
- Never fake outputs or bend params; report uncapturable cases with reasons.
- Write to `ports/fixtures/{toneequal,channelmixerrgb}/`.
- Determinism (5 cases twice); hash the originals before and after.
- No git. Edit only `tools/module_oracle/`.
- Write and reply only in English.

**Deliverable.** `docs/tasks/P4-22-result.md`, at most 60 lines, in P4-15's format.
