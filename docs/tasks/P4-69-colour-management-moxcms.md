# P4-69: colorin/colorout ICC fallback through moxcms, gated against lcms2 (owner decision, 2026-12-20)

## Decision

The owner chose this over a full lcms2 port.

- **Shipping code:** pure-Rust **moxcms**, already in the offline cache (0.8.x) and used by the `image` crate.
- **Test-only reference:** **lcms2** (`lcms2` 6.3 / `lcms2-sys` 4.2 crates, cached), as darktable's C was in earlier
  ports. It never ships.
- **Parity exception, approved by the owner:** the non-matrix ICC path (LUT and curve profiles that darktable sends to
  lcms2) is **within tolerance** of darktable rather than bit-exact. Tolerance: **ΔE00 ≤ 0.1, and max abs ≤ 1e-4 per
  channel** in linear float, against lcms2 with the same intent and flags darktable uses.
- **Matrix paths:** the existing exact matrix/TRC paths stay exactly as they are (bit-exact against darktable).

## Scope

- **colorin:** the lcms2 pixel fallback (`process_lcms2_*`, the "invalid matrix and not Lab" case,
  `ports/lx-op-colorin/src/lib.rs` ~139) goes through moxcms.
- **colorout:** the equivalent lcms2 output path goes through moxcms: non-matrix output profiles, plus soft proofing
  if darktable's colorout uses lcms2 for it.
  - Read darktable's `colorin.c` / `colorout.c` to list every lcms2 call:
    - the transform creation flags (`cmsFLAGS_*`);
    - rendering intent;
    - black-point compensation;
    - float vs 16-bit formats.
  - Mirror them in moxcms.
  - Where moxcms lacks an option, report it. Do not silently change behaviour.
- **Profile corpus for the gate:**
  - darktable's bundled ICC profiles;
  - lcms2-generated synthetic LUT profiles (AToB/BToA, v2 and v4);
  - camera input profiles if available locally;
  - printer-style CMYK profiles if any are available (output only);
  - ICC profiles embedded in the corpus JPEG/TIFF files.
- **Inputs:** a dense RGB cube plus the existing colorin/colorout fixtures.
- **Report:** worst ΔE00 and max abs per profile and intent.

## Acceptance

- Every profile and intent passes the tolerance; otherwise the failure is reported with a fix or an upstream issue
  draft. Never loosen the tolerance.
- Existing colorin/colorout gates are unchanged and pass (bit-exact matrix paths) in both thread modes.
- Threaded with lx-par, with bit-pattern thread invariance.
- Speed vs darktable's best for these paths, measured by pixel diffs (`bench/p467_*` pattern). A GPU twin for the
  common LUT case if speed requires it.

## Rules

- No git.
- `cargo --offline`.
- No lcms2 in the shipping dependency graph: dev-dependency or test-only crate only.
- Never loosen tests.
- Python at `C:/msys64/ucrt64/bin/python.exe`.

**Report** in `docs/tasks/P4-69-result.md`.
