# P4-15 — Capture darktable oracle fixtures for the RAW side (DeepSeek, medium)

Do exactly what P4-04 did (`docs/tasks/P4-04-result.md`: the `tools/module_oracle` `plan.rs` capture, the direct-process
path, validate, determinism), now for the five RAW-side plans:
- `docs/ports/rawprepare-fixtures.json`
- `docs/ports/temperature-fixtures.json`
- `docs/ports/highlights-fixtures.json`
- `docs/ports/demosaic-rcd-fixtures.json`
- `docs/ports/colorin-fixtures.json`

**Read the dossier and Sol's review for each** (`docs/ports/<module>.md`) before you start. Sol's review changes some
taps:
- colorin's immediate output is **Lab**: capture camera RGB, Lab and the converted Rec.2020 separately;
- rawprepare's gain-map cases are **synthetic**, because the Leica DNG has no OpcodeList2;
- colorin's matrixless ICC is selected by filename in the capture harness.

**Additions** `plan.rs` may need:
- taps before and after a RAW-side module, on **mosaic** (1-channel CFA) buffers, not only RGBA;
- recording the CFA pattern and phase after crop in the JSON;
- recording `processed_maximum` and the WB coefficients where the plan asks for them.

**Write to:** `ports/fixtures/{rawprepare,temperature,highlights,demosaic-rcd,colorin}/` (git-ignored).

**Originals are read-only:** work on copies, and hash them before and after.

**Report as P4-04 did,** per module:
- captured / planned;
- not captured, with the reason (never fake outputs, and never change params to make a case capture);
- clamped fields;
- determinism (5 cases twice);
- the total size.

**Rules:**
- No git.
- Edit only `tools/module_oracle/`, and write only under those fixture folders.
- Prepend `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`, and use MSYS2 bash for `build.sh`, as P4-04 did.

**Deliverable.** `docs/tasks/P4-15-result.md`, at most 60 lines.
