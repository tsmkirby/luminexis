# Port focus (owner, 2026-12-15)
**Resources go to getting every darktable module ported and up to spec before any new feature.**

**Up to spec** means:
- bit-exact (or a proven undefined residual) against darktable 5.6.2 fixtures;
- identical serial and threaded;
- a GPU twin inside its approved gate;
- at or better than darktable's best (OpenCL) time (ADR-002).

**Paused** until the board below is green:
- masks steps 2–4 (`lx-mask` schema stays as committed);
- UI stage 3;
- the AI runner;
- rendering profiles;
- Live wheel calibration.

Small owner-requested UI fixes are the exception.

## Board
| Module | Port | Threaded | GPU twin | Speed vs dt best | Next |
|---|---|---|---|---|---|
| exposure, sharpen, sigmoid | exact | ✔ | ✔ | ✔ | — |
| rawprepare, temperature | exact | ✔ | — | measure | GPU twins |
| colorin | exact (matrix) | ✔ | — | measure | GPU twin; lcms2 fallback |
| AgX | exact | ✔ | gate met, **slow** | ✘ | P4-27 (Grok) |
| colorequal | commit exact; pixel residual | — | ✔ | Fit ✔, full ✘ | pixel residual; full 40 ms |
| colorbalancergb, rgbcurve | ~1e-5 | — | ✔ | ✔ | exact residuals |
| Base curve | 55/74 | — | ✔ | — | fusion residual |
| Filmic rgb | 28/197 | ✔ | — | — | residual; GPU twin |
| highlights | opposed / linear / clip exact | ✔ | — | — | remaining modes; GPU twin |
| toneequal | fixtures ✔ | — | — | — | **P4-28 port** |
| channelmixerrgb | fixtures ✔ | — | — | — | **P4-29 port** |
| RCD demosaic | fixtures ✔ | — | — | — | **P4-30 port** |
| remaining modules | — | — | — | — | **P4-31 census** (Haiku) |
| **AI denoise** (owner, 2026-12-15) | — | — | — | — | port **both** darktable's (identified by P4-31) and GreyCard's learned denoisers |

## AI denoise: in port scope (owner, 2026-12-15)
- **darktable:** its learned denoise path, if 5.6.2 has one (P4-31 identifies the file, model and runtime). Port it
  faithfully against the oracle, like any other module.
- **GreyCard:** its own denoisers (v15, v19, v20, X-Trans; GPL-3.0-or-later weights, `greycard-ai/src/denoise.rs`,
  4.9–20.3 MB). These were REFERENCE-GC and are now BORROW-GC, run through the same `ort` runtime as the mask models.
- Both are offered as explicit, versioned denoise options alongside denoiseprofile, with their quality measured.
- The same model rules as masks apply: downloaded on first use, licence shown, local only.

## Order from the census (P4-31, Opus decision)
1. **Default-on gaps:** flip, colorout, gamma, finalscale. Then crop. Dossiers: P4-32 (Luna).
2. shadhi, bilat (local contrast), atrous.
3. **denoiseprofile and lens:** Sol dossiers. denoiseprofile is ported faithfully *and* AI denoise is added; they are
   separate options, not either/or.
4. **darktable AI denoise** (`src/common/ai/restore*.c`, `src/ai/backend_onnx.c`, NIND/RawNIND models).
   - **Blocker:** our oracle build has `USE_AI=OFF`. It needs a darktable rebuild with ONNX Runtime and the models
     before fixtures can be captured.
   - Check the model package licences (manifest `license` / `training_data_license`) at that point.
5. darktable's AI segmentation (`src/common/ai/segmentation.c`) is noted. Masks come from GreyCard (owner), so it is
   not ported.
6. Then the remaining P1 modules in census order. P2 modules last. Deprecated modules (X) are skipped.

## Lens dependency (Sol P4-49, Opus)
Lensfun stays a separately replaceable **LGPL-3.0 DLL** (pinned 0.3.4), called rather than ported.
- darktable's own lens.cc logic, embedded-metadata corrections, manual vignette and the interpolators are ported
  natively.
- Before release, verify the provenance and licence of the lensfun **database** (XML) and ship its notices.
