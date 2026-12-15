# P5-08: mask schema and composition in Rust (Luna)

Read `docs/design/MASKS.md` and `docs/tasks/P5-07-greycard-masks-inventory.md`.

**Create the crate `luminexis/crates/lx-mask`.** Lift GreyCard's mask geometry and composition from
`spikes/s5_greycard/src/greycard-edit/src/mask.rs` and `brush.rs` (GPL-3.0-or-later). Add a credit line to
`docs/THIRD_PARTY.md` and a header comment naming the source files.

**Scope:**
- The serde types for the 13 mask kinds, components, Add/Subtract/Intersect, invert, opacity and refine-edge
  parameters.
- AI kinds hold a reference to a stored weight map (an id, width and height at full photo resolution); no inference.
- A pure CPU `weight(x, y)` evaluator for the analytic kinds (linear, radial, brush strokes, luminance, colour range)
  and the composition. This is the reference for a later WGSL twin; keep it matched to GreyCard's maths and order of
  operations.
- A `MaskLayer { id, name, mask, adjustments: lx_semantic-compatible placeholder struct, enabled }`, with a version
  field.

**Exclude:** sidecar code, UI, GPU, AI and GreyCard's Edit or Look types.

**Tests:** unit tests for every analytic kind and each composition operator (including invert and opacity), with values
cross-checked against GreyCard's own tests where they exist (cite them), and serde round-trip.

**Rules:**
- No git.
- Touch only `luminexis/crates/lx-mask/`, the workspace `Cargo.toml` members line and `docs/THIRD_PARTY.md`.
- You cannot run cargo; write the code and tests carefully. The tests will be run by another agent.

**Report** in `docs/tasks/P5-08-result.md`: the file list, what was lifted from where (file:line), and any departures.
