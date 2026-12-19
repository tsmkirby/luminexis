# P4-62 broken into steps: colorbalancergb to parity

One launch per step. Opus verifies each before the next starts. The model is Luna unless noted.

| # | Step | Worker | Acceptance (verified by Opus) |
|---|---|---|---|
| 1 | Capture bin `p462` in `tools/module_oracle` (one process per case, struct size/offset asserts against darktable's real alignment) and run it on the plan cases in `docs/ports/colorbalancergb-fixtures.json`. Hash the originals. | Luna (medium) | fixtures written; asserts pass; hashes equal |
| 2 | Add gate-1 (commit data) and gate-2 (pixels) tests at tolerance 0 over the new fixtures. **Don't fix anything**; report the residual per case. | Luna (medium) | tests compile and fail with a residual table |
| 3 | Fix departure: **forced FMA**. Remove `mul_add` where the shipped worker has none (dossier). Re-run and report. | Luna (low) | residual table; nothing regresses |
| 4 | Fix departure: **the serial UCS reduction order**, as the dossier describes. Re-run and report. | Luna (medium) | residual table |
| 5+ | One step per remaining dossier departure (the dossier lists them). Same pattern. | Luna | residual table |
| L | Only if a residual remains after the listed departures: shipped-object analysis (link the shipped TU, tap the stages, recover the lowering) and transcription. | Terra first; Sol (medium) if Terra fails | gate 2 at 0 |
| T | Thread invariance with `lx-par` banding on global coordinates; both thread modes. | Luna (low) | identical |
| G | Re-gate the `lx-pipe` colorbalancergb twin against the exact CPU port; report the timing against darktable's OpenCL (18 ms). | Luna (medium) | twin within its approved gate; timing table |
| R | Run every test suite (ports, lx-pipe twin, lx-app) and summarise. | Haiku | all green except known items |

The Luna patch `docs/tasks/patches/P4-60-luna-regressed.patch` is applied in the tree. Step 3 starts by keeping or
reverting each of its hunks on evidence.
