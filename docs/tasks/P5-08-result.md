# P5-08 result: mask schema and composition

## Files

- `luminexis/crates/lx-mask/Cargo.toml`
- `luminexis/crates/lx-mask/src/lib.rs`
- `luminexis/Cargo.toml` (workspace member)
- `docs/THIRD_PARTY.md`
- `docs/tasks/P5-08-result.md`

## Lifted source

- `mask.rs:167-283`: the 13 shape kinds, their geometry/range fields, and AI shape metadata concepts. The new schema gives
  learned shapes a `WeightMapRef { id, width, height }` and leaves all model inference out.
- `mask.rs:292-300, 331-339, 434-500`: Oklab sample hue/chroma, luminance and colour windows, smoothstep/open-window
  behavior. `mask.rs:1222-1263` supplies linear and radial geometry.
- `mask.rs:761-820, 838-851, 1306-1343`: Add/Subtract/Intersect, enabled and inverted components, mask invert, and
  composition order. The new mask also carries opacity and versioned layer data as LUMINEXIS requires.
- `brush.rs:78-131, 402-445`: stroke fields and paint/cut/erase model. The CPU evaluator evaluates stroke centerlines
  directly and composites them as an analytic brush instead of baking GreyCard's fixed-width raster.
- GreyCard source tests cross-referenced in `lib.rs`: `mask.rs:1747` linear; `1814` radial; `1842` composition;
  `2379` luminance; `2418` colour; `3013` depth; `brush.rs:653` brush strokes.

## Departures and limits

- Brush strokes are evaluated continuously along centerline segments. GreyCard stamps strokes into an 8-bit raster
  (`brush.rs:367-445`) and samples it bilinearly (`brush.rs:447-477`), so subpixel values can differ from GreyCard's
  raster oracle. This deliberate CPU reference representation avoids introducing a fixed reduced-resolution brush
  raster; stored LUMINEXIS maps remain full photo resolution.
- Learned shapes do not infer. They sample caller-provided maps by id, dimensions, and normalized coordinates. Depth
  windows use the caller-provided depth value and retain a map reference in the schema.
- `SemanticAdjustments` is a serializable placeholder (`schema_version` plus keyed numeric values); no `lx-semantic`
  types or GreyCard `Look` types are imported.
- Refine-edge strength is stored in the schema; the refine filter itself is out of scope.
- Tests were authored but not run, as required by the task's no-cargo rule.

## Opus review (2026-12-15)
- `linear_and_radial` failed: it asserted 0 exactly on the radial edge (e == 1, feather 0), which is a rounding
  coin-toss that GreyCard's own test avoids.
- Replaced with GreyCard's oracle points (`mask.rs:1814`): feathered interior, the short axis, a 90° rotation, and a
  hard edge at ±0.001. These are stricter than the original.
- Formatted with rustfmt. `cargo test -p lx-mask`: **6/6 pass**.
