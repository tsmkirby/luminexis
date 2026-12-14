# P4-07 — RAW-side track, broken down by agent tier (supersedes the single-Sol batch in `P4-07-raw-side-dossiers.md`)

The scope is unchanged: rawprepare, temperature, highlights, demosaic (RCD first) and colorin, plus a decode and
camera-data plan. The owner (2026-12-14) asked for the work to be split so each tier does what it is cheapest at.

| Step | Agent | Output | Depends on |
|---|---|---|---|
| **07a source map** | **Haiku** (Claude) | `docs/ports/raw-side-map.md`: facts only, for all five modules | — |
| **07b simple dossiers** | **Luna** (one Codex call) | `docs/ports/{rawprepare,temperature}.md` plus `-fixtures.json` | 07a |
| **07c colorin dossier** | **Luna** (same call as 07b) | `docs/ports/colorin.md` (matrix path first; the ICC/lcms2 fallback scoped) plus `-fixtures.json` | 07a |
| **07d hard numerics** | **Sol** (one Codex call) | `docs/ports/{highlights,demosaic-rcd}.md` plus `-fixtures.json`; **a review section appended to Luna's three dossiers** | 07a, 07b, 07c |
| **07e decode and camera data** | **Haiku** gathers facts → **Opus** writes `docs/ports/raw-side-plan.md` (one page) | rawler camera coverage vs our corpus and the P1-02 matrix; where darktable, rawler and GreyCard get matrices and white levels | — |
| **capture** | **DeepSeek** | the `plan.rs` capture for each fixture plan (as in P4-04), including the camera-RGB and working-RGB taps | each plan |
| **visual QA** | **DeepSeek** builds blind crop sheets → **Terra** scores them | demosaic (maze, zipper, false colour on fine detail) and highlights (casts, banding, texture in blown skies and speculars): ours vs darktable vs GreyCard (RCD, AMaZE); the visibility of any non-exact or GPU residual; input to the choice of default modes | ports and captures |
| **later** | the same split | the other demosaic algorithms (PPG, AMaZE, VNG4, dual, Markesteijn) | RCD done |

The requirements for each dossier (call graph, every mode, layout and versions, numerics with compiler lowering, ROI and
tiling, CFA phase after crop, OpenCL differences, ranked hazards, and fixture plans with both taps, the corpus cameras,
CFA phase ramps and odd crops) are unchanged from `P4-07-raw-side-dossiers.md`.
