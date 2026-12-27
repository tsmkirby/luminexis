# Local patch of i-slint-renderer-femtovg 1.19.1

Licence of the crate is unchanged: `GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0`. The `LICENSES/` directory is the upstream copy.

## Why this copy exists

A lost wgpu device during a FemtoVG draw panics. The observed sites are:

- `femtovg` 0.28.0 `src/renderer/wgpu.rs` staging-belt writes, which call
- `wgpu` 30.0.2 `src/util/belt.rs:164` `expect("Failed to get mapped range for staging belt buffer")`
- Slint `itemrenderer.rs:1095` `canvas.fill_glyph_run(...).unwrap()` after femtovg returns `"mapping an image upload: Buffer with 'femtovg image upload' label is invalid"`

Patching every unwrap would miss the wgpu `expect` unless femtovg and wgpu were patched too. One catch around the draw covers every panic on that path.

## Changed lines

- `lib.rs`: `GraphicsBackend::gpu_unusable` default; `internal_render_transformed` wraps the previous body in `catch_unwind`. On panic, if the device cannot map a 4-byte buffer, the frame is skipped; otherwise the panic is resumed.
- `wgpu.rs`: `wgpu_device_unusable`; `gpu_unusable` on the surface backend and the texture backend; `render_to_texture_view_impl` clears `render_output` in a drop guard; surface `Validation` from `get_current_texture` skips the frame instead of returning `PlatformError`.
- `images.rs` and `itemrenderer.rs`: GPU image and glyph uploads return or skip on error instead of unwrapping. A panic during Slint property evaluation can leave the dependency tracker inconsistent and abort on Drop of a panel such as Masks.

## Carry to a newer Slint

1. Copy the new `i-slint-renderer-femtovg` crate into this directory, keeping its licence files.
2. Re-apply the wrap around the draw entry that calls FemtoVG (`internal_render_transformed` or its successor).
3. Keep the mapped-buffer probe, or the equivalent lost-device check of that wgpu version.
4. Keep the `render_output` drop guard if that slot still exists.
5. Keep surface `Validation` as a skipped frame, not a `PlatformError`.
6. Keep image and glyph uploads non-panicking on a lost device.
7. Point `[patch.crates-io]` at this directory and re-run `tests/device_loss_paint.rs`.

## P8-75

The app calls `invalidate_gpu_draw` from the shared wgpu error callback.
The flag belongs to the calling thread. Clear it on entry to each draw.
Skip presentation on error, including a failed mapped upload on a device
that can still map the next buffer. Keep the loss probe for other panics.
