# P4-69: colorin/colorout ICC paths through lcms2, wrapped (owner decision, 2026-12-20)

**Superseded:** the moxcms plan. moxcms 0.8 lacks black-point compensation, soft proofing and gamut checking, which
the owner requires. A full lcms2 port is deferred: a later task for Grok and DeepSeek.

## Decision

LUMINEXIS uses **lcms2 2.20** (the version darktable 5.6.2 uses), behind **one wrapper crate**,
`luminexis/crates/lx-cms`. It is the only place C colour management is linked.

- Everything else calls `lx-cms`'s safe Rust API. No other crate depends on `lcms2`, `lcms2-sys` or the C library
  directly.
- That keeps a later native replacement (the full port) a drop-in swap behind the same API.
- **Source:** `lcms2-sys` 4.2.0 (cached) bundles lcms2 2.20. Prefer building it from that.
- **Exactness:** results must be **bit-exact** with darktable's lcms2 path. If the MSVC-built copy differs from
  darktable's GCC-built `liblcms2-2.dll` (in `luminexis/runtime`), show the difference. Then either match the build
  flags, or load that exact DLL behind the same wrapper, and report which.

## Scope

1. **`lx-cms` API:**
   - open profiles from bytes or file, untrusted input with a size cap (GreyCard caps at 16 MB);
   - create transforms with intent and flags;
   - float RGBA/Lab/XYZ formats as darktable uses them;
   - black-point compensation;
   - soft-proofing transforms (`cmsCreateProofingTransform` with darktable's proof intent and flags);
   - gamut checking (the gamut-check flag and alarm colour);
   - thread-safe use: contexts or per-thread transforms, with `lx-par` banding.
2. **colorin:** port the lcms2 pixel fallback (`process_lcms2_*`, the invalid-matrix and not-Lab case) using
   `lx-cms`, with exactly darktable's calls (read `spikes/s4_dt_build/src/src/iop/colorin.c`).
3. **colorout:** port darktable's lcms2 output path, including soft proofing and gamut check
   (`spikes/s4_dt_build/src/src/iop/colorout.c`, `common/colorspaces.c`), using `lx-cms`.
4. **Fixtures:**
   - capture darktable's outputs for the lcms2 paths (existing module_oracle capture pattern), covering LUT input
     profiles, LUT/printer-style output profiles, BPC on/off, soft proofing on, and gamut check on;
   - use the ICC profiles darktable bundles plus synthetic v2 and v4 LUT profiles.

## Acceptance

- The new fixtures are **bit-exact** (tolerance 0) in both thread modes.
- The existing colorin/colorout gates are unchanged.
- Thread invariance holds.
- Speed versus darktable's best for these paths, measured from pixel diffs.
- The README documents `lx-cms` as the single sanctioned C dependency.

## Rules

- No git.
- `cargo --offline`.
- Never loosen tests.
- `lcms2` only inside `lx-cms`.
- Python at `C:/msys64/ucrt64/bin/python.exe`.
- Report in `docs/tasks/P4-69-result.md`.
