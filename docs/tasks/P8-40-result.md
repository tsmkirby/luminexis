# P8-40 result — losing the graphics card during a window draw or a worker job

A lost wgpu device no longer closes the process or kills the engine worker. The lost paint is dropped, the next paint is on the CPU, a worker job that panics on the dead device is replayed on the CPU, the live edit and the saved history stay intact, and a later edit still renders and is written to the catalogue. An export that meets the loss finishes as a correct file or as a clear error with no partial file at the destination.

Worktree `C:\Dev\LUMINEXIS-midpaint`, branch `p840-midpaint-loss`, from main `2c28412`. Shared target `D:\Dev-temp\luminexis\P8-40\target`, `--offline`. Adapter: NVIDIA GeForce RTX 4090, Vulkan. All tests ran offscreen through `GpuHeadless`; no window was opened. Original `C:\Dev\LUMINEXIS_data\corpus\nikon\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF` SHA-256 `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` before and after. The shared `luminexis/runtime/dtbridge.dll` was not rebuilt. Final size of `D:\Dev-temp\luminexis\P8-40\target`: **18.86 GB**.

Part 1 covered the FemtoVG draw and `Document::canvas`. Part 2 covers every other shared-device job, the other threads that use that device, export publication, poisoned mutexes, half-updated GPU caches, and a surface `Validation` error.

## What was found

Main already polls the shared device before each paint (`library_viewport.rs` `poll_shared_device`, `software_present.rs` `lost()`, `main.rs` `on_winit_window_event`, `headless.rs`) and switches to CPU painting. A loss **inside** the draw still panics. The GUI draw runs after `on_winit_window_event` returns (`i-slint-backend-winit-1.19.1` `event_loop.rs:158` then `winitwindowadapter.rs:1015`). A `PlatformError` from that draw is stored and the event loop exits (`event_loop.rs:164-166`).

Places on the draw path that can panic or abort when the device is lost:

| Site | What happens on a lost device |
| --- | --- |
| `femtovg-0.28.0` `src/renderer/wgpu.rs:1201` | `staging_belt.write_buffer(...).copy_from_slice` |
| `wgpu-30.0.2` `src/util/belt.rs:164` | `expect("Failed to get mapped range for staging belt buffer")` |
| `femtovg-0.28.0` `src/renderer/wgpu.rs:1645-1646` | mapped image upload fails with `"mapping an image upload: Buffer with 'femtovg image upload' label is invalid"` |
| patched/upstream `i-slint-renderer-femtovg` `itemrenderer.rs` | `fill_glyph_run` / `stroke_glyph_run` previously `.unwrap()` |
| `images.rs` | `create_image` / `create_image_empty` / `create_image_from_native_texture` previously `.unwrap()` |
| `itemrenderer.rs` | temporary GPU image previously `.expect(...)` |
| `wgpu-30.0.2` `src/util/device.rs:72` | `create_buffer_init` `expect("Failed to get mapped range for buffer created with mapped_at_creation")` — this killed `lx-app-worker` (`sharpening USM parameters`) |
| `wgpu-core-30.0.2` `src/storage.rs:143` | `Cannot get non-existent resource` after the device is destroyed mid-job (seen on `native-vulkan` export) |
| `i-slint-renderer-femtovg` `wgpu.rs` | `get_current_texture` `Validation` previously became a `PlatformError`, which tears down the winit loop |
| Slint `i-slint-core` `properties.rs:259` | a caught panic during property evaluation can leave the dependency tracker inconsistent; Drop of MasksPanel then aborted (`0xc0000409`) |

`wgpu-hal` `device_lost_panic` is not enabled in this tree. Surface acquire itself returns `Lost` / `Outdated` / `Timeout`. The crash that closed the app was the mapped-buffer panic during glyph and vertex upload. The crash that killed later edits was the same mapped-buffer panic on the worker, outside `Document::canvas`.

## What was chosen, and why the others are worse

**Chosen:** a patched copy of `i-slint-renderer-femtovg` 1.19.1 through `[patch.crates-io]`, one `catch_unwind` at the worker job boundary, and `catch_shared_gpu` on every other thread that submits to the shared device.

The renderer wrap is in `internal_render_transformed`. Both the GUI (`render_transformed`) and the offscreen texture path (`render_to_texture`) enter that function. On panic, `gpu_unusable` tries the same 4-byte mapped upload Slint uses for glyphs. If the map fails, the draw returns `DrawOutcome::Skipped`. If the device still maps, the panic is resumed. `WinitWindowAdapter::draw` re-arms a redraw when the outcome is not `Success`. The next `RedrawRequested` sees `software_present::lost()` and paints with `SoftwarePaint` (`main.rs:154-158`).

`GpuHeadless::repaint_timed_with_layout` (`headless.rs:306-331`) also wraps `render_to_texture`, polls the device, and falls through to the software draw.

Surface `Validation` from `get_current_texture` now returns `BeginRendering::Skipped` (`vendor/i-slint-renderer-femtovg/wgpu.rs:257-260`) instead of `PlatformError`.

Image and glyph uploads in the vendored renderer return or skip on error (`images.rs`, `itemrenderer.rs`) so a lost-device upload does not unwind through Slint property evaluation. The draw-level `catch_unwind` still covers femtovg's staging-belt `expect`.

The worker guard is `gpu_job!` (`worker.rs:445-468`). Every GPU job on `lx-app-worker` runs inside it: Export, Slideshow, ToneMask, ColourMask, Amount, Harmony, Variants, Before, Loupe, Render, and MaskThumbnails. `Req::Load` uses the same catch/replay loop around the first `canvas` (`worker.rs:1217-1234`) because the document is still local. A panic with an unusable device latches the loss, drops GPU caches, and replays that job on the CPU. A panic with a healthy device is resumed.

`Document::canvas` (`worker/native.rs:257-287`) still wraps `canvas_on_device` as the inner Fit path.

Why the other candidates are worse:

- **Wrap every `create_buffer_init` call site.** The spec asked for one guard at the job boundary. New GPU work would miss a per-site wrap. `mask_fit.rs:415` and `mask_thumbnails.rs:180` still call `create_buffer_init`; the job guard covers them.
- **Patch only the Slint `.unwrap()` calls.** femtovg's staging-belt write still hits wgpu `belt.rs:164` `expect`.
- **Take over `RedrawRequested`.** `on_winit_window_event` runs before Slint draws and cannot wrap `WinitWindowAdapter::draw`.
- **Catch only in `GpuHeadless`.** That keeps the offscreen test alive and leaves the real window on the unpatched renderer.
- **Recreate the wgpu device after loss.** Heavier, needs a new Slint surface, and is unnecessary: CPU painting and CPU replay already exist.

Licence of the vendored crate is unchanged: `GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0`. Recorded in `docs/THIRD_PARTY.md`. Changed lines and how to carry the patch are in `luminexis/vendor/i-slint-renderer-femtovg/PATCH.md`.

## Threads that use the shared device

The shared device is installed in `library_viewport.rs` (`GUI_DEVICE`, `:31`, `:190`). `engine_core()` (`:248-257`) clones that device for the pipe.

| Thread | Spawn / entry | GPU use | Cover |
| --- | --- | --- | --- |
| GUI / winit main | Slint `WinitWindowAdapter::draw`; `main.rs:154-158` | FemtoVG surface draw | Patched `internal_render_transformed`; after loss, `SoftwarePaint` |
| Offscreen `GpuHeadless` | test harness `headless.rs:306-331` | `render_to_texture` | Same renderer wrap plus headless `catch_unwind` |
| `lx-app-worker` | `worker.rs:384-389` | Fit, Presence, masks, Loupe, zoom, export, thumbnails | `gpu_job!` `:445-468`; Load catch `:1217-1234` |
| GPU preparation | `native_gpu.rs:48-51`, `:54-61` | `PreparedGpu::open` on the shared core | `catch_shared_gpu`; join maps a lost-device error to CPU fallback (`worker.rs:1201-1206`) |
| Grade / Loupe prepare | `hybrid.rs:893-895`; `worker.rs:404-411` | pipeline warm-up and `loupe::prepare_renderers` | `catch_shared_gpu` |
| Bayer / mask prewarm | `lx-pipe` `gpu/pipe/rcd.rs:67` | pipeline compile on the shared device | Joined on `PreparedGpu` Drop (`native_gpu.rs:64-68`); a panic is logged and does not kill the worker |
| Library viewport | `library_viewport.rs:333-353` | card renderer | `catch_shared_gpu`; poison-safe mailbox |
| Loupe / zoom present | UI thread `controller/loupe.rs:409`, `:418`, `:456`, `:512` | zoom and lens textures | `catch_shared_gpu` |
| Color wheel | UI thread `controller/color.rs:515`, `:524` | Color viewport | `catch_shared_gpu`; software wheel if the device is gone |
| Map | UI thread `controller/map.rs:255`, `:447` (`map-workspace`) | globe / map viewport | `catch_shared_gpu` |
| Slideshow | UI thread `controller/slideshow.rs:287`, `:406` | compositor | `catch_shared_gpu` |
| Export queue | `export/queue.rs:56-66` | none on this thread; it sends `Req::ExportFrame` to the worker (`:160-167`) | Worker `gpu_job!` on `ExportFrame` (`worker.rs:1042-1058`) |
| Instruments | `instruments.rs:179` | CPU measure of an already rendered frame | No shared-device submit |
| Library thumbnails | `controller/library.rs:244`, `:305` | CPU `Document::frame` / decode | No shared-device submit |
| Mask AI | `worker.rs:1292` | CPU | No shared-device submit |
| Color reference measure | `controller/color.rs:323` | CPU encode of a worker frame | No shared-device submit |
| Print | `controller/print.rs:253` | own `GpuPipe::new()` when a printer ICC preview asks for it; otherwise CPU | Not the shared GUI device |

`has_shared_device()` (`library_viewport.rs:224-226`) is true only while `check()` succeeds, so a latched loss stops new GPU work from treating the dead device as live.

## Export

`lx-export` asks the worker for pixels, then `publish` (`export/mod.rs:44-128`) encodes into `.luminexis-export-*` in the destination folder and `persist_noclobber`s the finished file. A failure before persist leaves no destination PNG; the tempfile is dropped. If the worker panics on a lost device during `ExportFrame`, `gpu_job!` abandons GPU caches and replays `export_opened`. `export_opened` (`native.rs:781-785`) drops the GPU pipe when `check_shared_device()` fails, so the replay is the CPU path. The test accepts a saved PNG whose pixels are not flat, or a non-empty error status with no PNG and no leftover tempfile.

In the 20 passing runs the export child logged `Native Export: backend=gpu 6032x4032` and then the later Fit saw `Device lost`. The destroy was scheduled 2 ms after enqueue; the GPU export finished and published a correct file. The CPU-replay and error-without-partial-file paths are the ones `gpu_job!` and `publish` take when the panic lands inside the export job.

## Mutexes and caches

The shared fault flag is `std::sync::Mutex<Option<String>>` (`library_viewport.rs:88`). A panic on a GPU thread poisons a `std` mutex if that thread held the guard. `lock_fault` (`:17-21`) recovers the guard with `into_inner`, so later paints and worker jobs still see the latched loss. The library mailbox uses the same recovery (`:244-246`, `:346`). `PhotoFrame::linear` recovers a poisoned `gpu_fill` mutex (`hybrid.rs:191-194`). `lx-pipe` `Core::try_wait` recovers the same fault mutex (`gpu/device.rs:159-164`). wgpu 30 uses `parking_lot`, which does not poison.

A half-updated GPU cache after unwind would still hold buffers and textures of the dead device. The next job would panic again or read stale GPU memory. After a classified loss the worker calls `abandon_lost_gpu` (`worker.rs:426-440`):

- `PreparedGpu` is dropped (`gpu = None`);
- `Hybrid::abandon_gpu` (`hybrid.rs:390-403`) sets `gpu_fault`, joins any grade-prepare thread, and clears `pipe`, `analysis`, `prefix`, `mask_gpu`, `sharpen_full_pipe`, `present_texture`, and `mapped`;
- `Document::abandon_gpu` (`native.rs:45-48`) clears `gpu_cache` and `mask_base`;
- `Thumbnails::abandon_gpu` (`mask_thumbnails.rs:44-46`) drops the GPU thumbnail pipe.

CPU Fit caches stay, so the replayed job can finish without the dead mosaic buffer. `Hybrid::ensure_pipe` (`hybrid.rs:934-936`) returns false once `gpu_fault` is set or the shared device check fails.

## Unwind safety

`catch_unwind` is sound here for these reasons, from the source:

- FemtoVG renderer state is `RefCell` / `Cell`. `RefMut`/`Ref` release the borrow in `Drop` during unwind. The `render_output` slot is cleared by `ClearOutput` even if `render` panics.
- wgpu 30 mutexes do not poison. Guards unlock in `Drop` during unwind.
- The app fault mutex and the caches named above are recovered or cleared after the catch returns.
- After a classified loss, the GUI never calls the FemtoVG renderer again while `lost()` is true. `GpuHeadless` likewise skips `render_to_texture`.
- Image uploads that used to unwrap now return `None`, so a mask overlay upload does not unwind through Slint's property tracker.

`catch_unwind` still runs the panic hook, so the test log prints the caught FemtoVG/wgpu panic. The process continues.

A panic whose probe still maps is resumed. That keeps unrelated bugs visible.

## Test

`tests/device_loss_paint.rs` keeps `paint_through_loss_and_subsequent_edits` and `paint_when_device_lost_inside_draw`. New test `worker_survives_loss_during_gpu_jobs` starts a child process per case, because Slint's platform and the shared device are process-wide. Cases: `zoom` (100 % zoom render), `mask` (Masks panel open, brush drag), `texture` (Texture live edit), `export` (PNG export while the device is destroyed). Each child then commits Exposure `-1.0`, waits for a CPU settle, checks the catalogue history, and for export checks the destination file or the error.

```text
LX_TEST_RENDER_ENGINE=native
cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app --test device_loss_paint -- --nocapture
```

After the part-2 patch, 10 consecutive runs passed on `native` (3 tests each, about 83 s per run) and 10 consecutive runs passed on `native-vulkan` (3 tests each, about 79 s per run). Logs: `D:\Dev-temp\luminexis\P8-40\runs\`. Each passing job-loss run still prints the caught worker panic on the cases that hit a mapped upload (`sharpening USM parameters` on `native`; `rcd tile params` / `storage.rs:143` on some `native-vulkan` exports). The child then reports `test worker_survives_loss_during_gpu_jobs ... ok`.

Gate: `bench_gate.py bench P8-40` before every run; free RAM stayed above 44 GB.

## Speed

This task is a crash fix. No pipeline speed change was intended. Wall time of the full `device_loss_paint` binary:

| Engine | Runs | Tests per run | Wall time |
| --- | --- | --- | --- |
| `native` | 10 | 3 passed | 82.3–83.6 s |
| `native-vulkan` | 10 | 3 passed | 78.3–80.0 s |

## What stays uncovered

- Linux and macOS (including Metal) were not run on this Windows machine. The code is ordinary Rust (`catch_unwind`, wgpu buffer map, Slint FemtoVG) with no `cfg(windows)` path.
- The real GUI window was not opened, by the no-desktop-window rule. The GUI uses the same patched renderer, the same `SoftwarePaint` takeover, and the same worker guard; the tester still has to confirm that on a visible window.
- `panic = "abort"` would not unwind. The workspace does not set that.
- `gpu_unusable` returning false after a panic resumes the panic. A device that is lost but still maps a 4-byte buffer would still abort.
- Print preview can open its own `GpuPipe`, which is not the shared GUI device.
- OpenGL / Skia / software Slint backends are unused by this app's wgpu window.
- The panic hook still prints a caught panic to stderr.
- In these runs the export destroy landed after the GPU export had already published. A destroy that hits inside `create_buffer_init` during export is covered by `gpu_job!` and `publish`, and was not the timing these 20 runs produced.

## What the tester must check

1. `LX_TEST_RENDER_ENGINE=native` and `native-vulkan`: `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app --test device_loss_paint -- --nocapture` passes, including `paint_through_loss_and_subsequent_edits` and `worker_survives_loss_during_gpu_jobs`.
2. Repeat that test 10 times on each engine.
3. On a real window (tester's desktop, not this run): open a photo, start an Exposure drag, a 100 % zoom, a mask drag, a Texture edit, and an export; destroy or reset the GPU during each; confirm the window stays open, later edits render on the CPU, the history is saved, and the export file is correct or absent with an error.
4. Confirm originals are unchanged.
5. When Slint is upgraded, re-apply `vendor/i-slint-renderer-femtovg/PATCH.md` and re-run the test.

## Remaining items

- Carry the vendor wrap when Slint moves past 1.19.1. Blocker: none until that upgrade.
- Linux/macOS confirmation. Blocker: this run is Windows-only hardware.
- Visible-window confirmation of zoom, mask, Texture, and export under device loss. Blocker: this run must not open a GUI window.
- Force the export child to lose the device inside the GPU export upload, so the CPU replay or the error-without-file path is the observed outcome rather than a GPU file that finished first. Blocker: the 2 ms destroy currently races a full-frame GPU export that often wins; a later test can destroy from a worker-side hook.

## Proposed STATUS row

Losing the graphics card during a window draw or during a worker GPU job no longer closes the app or kills later edits. The FemtoVG wgpu renderer catches the mapped-buffer panic, drops that frame, and the next paint is on the CPU. The worker catches the same class of panic at the job boundary, drops GPU caches, and replays the job on the CPU. A live edit and the saved history stay intact. An export that meets the loss writes a correct file or reports an error with no partial destination file. `tests/device_loss_paint.rs` passed 10 of 10 runs on `native` and on `native-vulkan`. [P8-40](tasks/P8-40-result.md)

Replace the open-gap sentence about a graphics-card failure inside a running draw or worker job with: "A graphics card failure is survived before a paint, during a paint, and during a worker GPU job; the lost frame is dropped, the job is replayed on the CPU, and the window continues."

## Proposed README text

If the graphics card fails while you are editing, including in the middle of a window redraw, a zoom, a mask drag, or an export, LUMINEXIS keeps the window open. That frame may be skipped. The next frame is painted on the CPU, the edit you were making stays on screen, later edits still save, and an export either finishes as a correct file or stops with an error and no partial file.
