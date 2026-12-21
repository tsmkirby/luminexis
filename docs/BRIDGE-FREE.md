# Milestone: bridge-free

**Goal:** LUMINEXIS runs without darktable. Today the app loads darktable's libraries through `lx-dtbridge` for
decoding, image setup, the default edit stack, module settings and the Fit preview. When this milestone is reached,
darktable is used **only as the test reference** (the oracle every port is checked against), never inside the app.

**Order (owner decision, 2026-12-20):**
1. Close the RAW decoding gaps first:
   - lossy DNG (via the libjpeg-turbo port);
   - the rawspeed speed pass;
   - wiring rawspeed into the app;
   - LibRaw for Canon CR3 and Sigma X3F.
2. Then work through this milestone.

**Known pieces** (the audit replaces this list with an exact checklist):
- A native pipeline that orchestrates everything: module order, regions and cropping, preview and full renders,
  caching, and later blending and masks.
- Our own settings model, with darktable's default edit stack and auto-applied presets reproduced exactly.
- Camera data as data: colour matrices, white-balance presets, noise profiles (`cameras.xml` is done).
- Native metadata reading (exiv2's role).
- Non-RAW formats: JPEG (libjpeg-turbo port), TIFF, PNG, HEIF/AVIF, JPEG XL, WebP, EXR.
- Every module in darktable's default stack ported.

**Done when:** the app builds and passes every suite with `lx-dtbridge` removed from its dependencies; the bridge
remains only in test and oracle code.

## Checklist

*(filled by the bridge audit)*
