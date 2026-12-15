# P4-33 result

Reviewed the five dossiers against darktable 5.6.2 source, checked selected arithmetic against the installed s4 DLLs, and extended the five fixture plans. Estimates below are engineering days for a faithful port and oracle integration, including backend checks where applicable. All five JSON plans parsed, with 36 unique fixture groups across the five modules. The entries describe future captures. The current module-oracle planner runs CPU-only and expects scalar module params or its supported synthetic directives. Callback traces, legacy blobs, gamma byte buffers, OpenCL cases and these descriptive sweeps require capture harness support (`tools/module_oracle/src/bin/plan.rs:1–13,766–794,884–949`).

## Flip — 1–2 days

Resolved EXIF and orientation enums, auto versus explicit commit, v1 composition and disabled-history repair. Traced scaled inclusive inverse ROI, unscaled continuous point maps, the CPU byte permutation, one-lane masks and the matching CL float4 permutation. The fixtures cover every orientation, legacy composition, fractional origins and extents, and edge tiles. Remaining work is to capture tiled ROI agreement, f32 specials and device payload bits, then choose the geometry API.

## Colorout — 6–9 days

Traced profile selection, the two profile metadata publications, v2/v3/v4 migrations and v1 rejection, LCMS fallback and proofing, Bradford D50 tag construction, f32 matrix inversion, reverse shaper sampling and unbounded fits. Verified the s4 padded inverse adds signed terms 2 and 3 before term 1. Recorded the active mixed-TRC divergence and lane-3 differences between CPU and CL. Fixtures cover the registered outputs, intent/pipe combinations, synthetic ICC and retry branches. Remaining work is to capture actual profile bytes and LCMS identity, native matrix/LUT bits (especially tabulated HDR), exceptional-value and backend behavior, and proof/gamut results with controlled ICCs. Output-profile API placement remains an integration choice.

## Gamma — 2–3 days

Reconciled colorout's profile conversion with gamma's BGR byte writer and LUMINEXIS's combined display twin. Verified s4's inlined half-step rounding, documented the untouched fourth byte, and traced the mask and false-color helpers. Fixtures cover all channel selectors, format and dimension guards, v1 and unsupported history, and stage-by-stage twin comparisons. Remaining work is to capture exact threshold and half-step bytes, exceptional values, and the twin's end-to-end differences on the same source pixels.

## Finalscale — 5–8 days

Traced export and nonexport origins, late-scaling ROI, the two preference defaults, all four tap kernels, the positive-integer `ceil_fast` rule, replicated edges, plan normalization and CPU/CL reduction order. Added mask clamping, unity copy/expansion behavior and CL workgroup fallback to the fixture plan. Remaining work is to capture tap bits, actual pipe tile phase and seam residuals, compiler lowering and device-dependent workgroup/fallback behavior.

## Crop — 2–3 days

Specified the two-step migration and all four orientation/sign repairs, independent edge clamps, the actual integer alignment used on export/thumb, scaled ROI offset and continuous point maps. Traced both pixel and mask copy, including unequal ROI handling, and expanded boundary and legacy fixture cases. Remaining work is to capture tiny, fractional and export-aligned pipe cases, CL copy status and tiled behavior, then choose the semantic and geometry entry points.
