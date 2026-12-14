# P4-04 — Capture darktable oracle fixtures for AgX, Filmic rgb and Base curve (DeepSeek, medium)

**Goal.** Produce oracle fixtures for every case in the three fixture plans, in **the same format as the existing
fixtures** in `ports/fixtures/sigmoid/` and `ports/fixtures/sharpen/`, so the Rust ports can be tested exactly like
sigmoid was.

**Inputs:**
- The fixture plans: `docs/ports/agx-fixtures.json` (117), `docs/ports/filmicrgb-fixtures.json` (163) and
  `docs/ports/basecurve-fixtures.json` (113). Each case is `{case, params: {field: value}, note}`. Some params are
  special keys starting with `$`, for example `$pixels` (synthetic input pixels) and `$roi` (scale and origin); see each
  dossier `docs/ports/<module>.md` §Fixture plan for their meaning.
- **The existing capture tool**, `tools/module_oracle/` (its build is `build.sh`, its main is `src/main.rs`, and
  `src/bin/p108.rs` is the P1-08 capture). Read `docs/tasks/P1-08-result.md` for how the fixtures were made: the
  `dtb_hook_process` input/output capture inside the real pipe, `commit_data`, roi scale/iscale as `{"v","bits"}`, the
  Leica M10 and Nikon Z6 II images at Fit 512, and the working profile. Reuse that machinery; do not invent a new one.
- Existing fixture schema: the JSON keys are `module`, `module_version`, `image`, `case`, `w`, `h`, `fit`, `channels`,
  `layout`, `tap`, `working_profile`, `working_profile_enum`, `module_iop_order`, `module_input_colorspace_enum`,
  `module_output_colorspace_enum`, `image_exif_exposure_bias`, `image_exif_highlight_preservation`, `commit_data`,
  `commit_data_hex` and `params`, alongside `<image>__<case>.in.f32` and `.out.f32`.

## Steps
1. Add a generic capture binary, `tools/module_oracle/src/bin/plan.rs`. It reads a plan JSON, sets each case's params
   **by introspection field name** (as the existing tool does), and writes the fixtures to
   `ports/fixtures/<module>/`.
   - **Enums and bools:** follow the existing tool's convention.
   - **Synthetic `$pixels` cases:** if the existing machinery cannot inject synthetic pixels, write them under
     `ports/fixtures/<module>/synthetic/` with an explicit note in the result. Do not fake outputs; record such cases as
     "not captured" with the reason.
   - **Neighbourhood ops** (filmic highlight reconstruction, base-curve exposure fusion): capture at Fit 512 **and** one
     full-resolution case each, if the plan asks for it.
   - **CPU only** (the tool already disables OpenCL); note that in the JSON.
2. Run it for all three modules on both images. The original RAWs are read-only, so work on the copies the tool already
   uses in `tools/module_oracle/work/`.
3. **Validate each module:**
   - every case has its `.in.f32`, `.out.f32` and `.json`;
   - for every case, `params` read back after commit equal the requested values; list any field darktable
     clamped or rejected;
   - the defaults case has a module version that matches the dossier.
4. **Determinism:** capture 5 cases per module twice and confirm the outputs are byte-identical.

## Rules
- No git.
- Edit only `tools/module_oracle/` (add the new binary; small shared helpers are fine) and write only under
  `ports/fixtures/{agx,filmicrgb,basecurve}/`. The fixtures are git-ignored.
- Never edit `spikes/`, `luminexis/`, `ports/*/src`.
- Do not loosen anything. Do not "fix" a case by changing its params. Report the case instead.
- Shell: PowerShell. Use `build.sh` via bash if that is how the tool builds; read it first.

**Deliverable.** `docs/tasks/P4-04-result.md`, at most 60 lines:
- per module, the cases captured / planned, the not-captured cases with reasons, the clamped fields, and the
  determinism result;
- the total size on disk;
- the command used.
