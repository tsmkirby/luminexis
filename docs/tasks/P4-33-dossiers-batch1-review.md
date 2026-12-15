# P4-33: review and deepen dossier batch 1 (Sol)

Luna's P4-32 dossiers (`docs/ports/{flip,colorout,gamma,finalscale,crop}.md`, about 3 KB each, with 16 "unverified"
items) are too thin to port bit-exact. The reference depth is `docs/ports/toneequal.md` (15 KB) and
`docs/ports/colorin.md`. darktable 5.6.2 source: `spikes/s4_dt_build/src` (read-only).

**For each module:**
- **Resolve every unverified item from source,** or state precisely why it cannot be resolved statically.
- **colorout:** follow the helpers it calls (`common/colorspaces.c`, the matrix/LUT builders, `dt_ioppr_*`, the lcms2
  calls) to the arithmetic. List the libm calls and the -ffast-math hazards. Specify what the Rust port can derive
  natively, as colorin's port does (Bradford in f64, the `mat3inv` lowering).
- **finalscale:** follow `common/interpolation.c` (`dt_interpolation_resample*`, the kernels, the ROI rounding, the
  preference default) to the arithmetic. This is the hard part.
- **gamma:** reconcile it with the `lx-pipe` display twin (`luminexis/crates/lx-pipe/src/gpu/display_ref.rs`). Where does
  the Rec.2020→sRGB step happen in darktable (colorout), and what is gamma's exact byte rounding?
- **flip and crop:** the exact integer/float ROI rules, `distort_transform`/`backtransform`, and the legacy migration.
- **Fixture plans** (`*-fixtures.json`): extend them to cover every mode, boundary and legacy version you identify.

**Rules:**
- No git; no code.
- Edit only those 10 files and write `docs/tasks/P4-33-result.md`: per module, what changed, the remaining open items,
  and the port difficulty in days.
