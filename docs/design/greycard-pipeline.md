# GreyCard pipeline dossier (P8-31)

Read-only inspection of GreyCard at `C:\Dev\LUMINEXIS\spikes\s5_greycard\src` (CLI `greycard 0.14.1`). Every claim cites file:line. GreyCard’s develop maths are not LUMINEXIS’s oracle; darktable 5.6.2 remains the pixel oracle. This dossier records how GreyCard schedules, caches, and presents work so LUMINEXIS can adopt the scheduling lessons that keep our output parity.

## 1. Render graph and stage order

One list of steps is derived from the edit and a `Purpose` (`Viewport`, `Export`, `Reduced`, `ModelsSee`, `Held`, `Prefetch`, `MergeInput`). Two lists compare by `==`, so a later walk can resume from the last point an earlier list kept.

- Purpose enum: `crates/greycard-engine/src/stages.rs:40-73`
- `stages()` builder: `crates/greycard-engine/src/stages.rs:1423-1428`
- Stage enum: `crates/greycard-engine/src/stages.rs:603-712`

RAW viewport order (`stages.rs:1460-1814`):

1. `Prepare` — levels, noise, hot pixels, gains, highlights (`1521-1543`)
2. `Ca` — lateral chromatic aberration on the mosaic (`1544`)
3. `Demosaic` / `Bin` / `Learned` (`1545-1556`)
4. `Denoise` on camera RGB (`1557-1561`)
5. `HighlightFill` (`1565`)
6. File warp (`1569`)
7. `IntoWorking` — matrix, profile, orientation (`1570-1576`)
8. Optional learned-pair `Blend` (`1577-1583`)
9. `Lens` (`1634-1636`)
10. Negative conversion and picture white (`1644-1646`)
11. `Defringe` (`1648-1656`)
12. `Keep::Base` (`1666`)
13. `Retouch` (`1670-1694`)
14. `Keep::Patched` (`1698`)
15. `LensBlur` then `Keep::Blurred` (`1720-1728`)
16. Held reduce (`1732-1735`)
17. `LocalContrast`, `Dehaze`, `Effects` (`1756-1776`)
18. `Keep::PreSharpen` (`1777`)
19. `Sharpen` (`1789-1797`)
20. `Keep::Developed` (`1798`)
21. `Film` (`1803-1805`)
22. `Finish` — viewport shader, or CPU finish for export (`1806-1814`)

The walk runs that list from the last kept point (`crates/greycard-engine/src/walk.rs:1-10`). CPU vs GPU placement is a plan: in-memory device stages (CA, demosaic, profiled denoise, lens, defringe) plus Detail/dehaze/sharpen on the viewport and export (`walk.rs:94-115`, `123-141`). Reduced pictures, model pictures, and merge frames stay on the CPU (`walk.rs:105-106`).

Viewport finish is a shader, not another develop pass: exposure, contrast, highlights, shadows and the rest of the look live in `crates/greycard-viewport/src/viewport.wgsl:62-72` and `613-626`. The CPU reference is `crates/greycard-render/src/finish.rs:1-5`.

## 2. Cache: what, keys, invalidation

Kept points (`stages.rs:1035-1057`):

| Keep | What it holds |
| --- | --- |
| `Camera` | Camera RGB before highlight fill, first window round only |
| `Pair` | Learned denoiser pair before blend |
| `Base` | Everything before retouch |
| `Patched` | Base with retouch |
| `Blurred` | Patched picture with lens blur |
| `Held` | Reduced picture a held Detail/Dehaze slider starts from |
| `PreSharpen` | Picture before capture sharpen |
| `Developed` | Developed picture before finish |

A walk stores the picture, measurements, taps, steps, and places at each Keep (`walk.rs:5-8`). The next walk starts from the last kept point whose steps match and whose places the plan allows (`walk.rs:1072-1108`). `would_resume` is the same test used to decide whether in-flight work is still useful (`walk.rs:996-1017`).

Invalidation is list equality, not a separate hash of UI fields. A change that alters an earlier `Stage` value makes every later Keep miss; earlier Keeps whose steps are still a prefix survive (`walk.rs:1078-1095`). Kept points are bound to one input; another frame drops them (`walk.rs:1027-1038`).

Export fingerprints are a separate content hash of edit JSON, sheet settings, source stat, lens database, ICC, watermark and build (`crates/greycard-engine/src/fingerprint.rs:1-26`, `56-83`).

## 3. Incremental re-render after an edit

Because Light (exposure, contrast, highlights, shadows) is finish/shader work (`finish.rs:1-5`, `viewport.wgsl:62-72`), a Light slider does not rebuild the developed picture. The viewport redraws the resident texture with new uniforms.

A Detail, dehaze, or sharpen edit resumes from `Keep::Patched` / `Blurred` / `PreSharpen` (`stages.rs:1698`, `1727`, `1777`). A white-balance or demosaic change misses `Keep::Base` and rebuilds from the mosaic.

The window’s first round delivers a picture with fills kept in place and none made (`develop.rs:125-139`). Later rounds fill. A first round may sharpen only the tiles on screen (`crates/greycard-engine/src/worker/seen.rs:1-16`); a settle round then sharpens the whole frame.

`Purpose::Held` reduces the picture to about the size the window shows while Texture, Clarity, Structure, or Dehaze is held at Fit (`crates/greycard-engine/src/worker/held.rs:1-18`, `stages.rs:57-62`, `1732-1735`). That path is a GreyCard preview shortcut. LUMINEXIS’s owner rule is that every frame, including a drag, is rendered at the full Fit size (`luminexis/crates/lx-app/src/worker.rs:58-59`), so Held is recorded here and not adopted.

## 4. Fit, zoom, Loupe, viewport

GreyCard develops the open frame at the develop’s own size (full, or Held-reduced). The viewport uploads that picture as `Rgba16Float` and draws it through `viewport.wgsl` into a display-sized texture (`crates/greycard-viewport/src/render/mod.rs:1-3`). Fit is therefore a minify in the viewport shader, not a smaller develop. Zoom is `View.zoom` in target pixels per frame pixel (`render/mod.rs:116-121`). Past 1:1 the magnify path can snap each target pixel to the picture pixel under it (`crates/greycard-viewport/src/render/magnify.rs:1-9`, `33-39`).

There is no Fit-sized demosaic for the open frame. Reduced develops exist for frames that are not open: mosaic binned 2×2 (Bayer) or 3×3 (X-Trans) toward a 2048 picture (`crates/greycard-engine/src/reduced.rs:1-16`).

Loupe/magnify reads the same developed texture (`render/mod.rs:31`, `magnify.rs`). Pan and zoom after the picture is resident are shader draws.

DPI: zoom is in physical pixels, so 100% is one picture pixel per physical pixel at any UI scale (`magnify.rs:33-36`).

## 5. CPU threading, partitioning, SIMD

GreyCard uses the process rayon pool (`RAYON_NUM_THREADS` in timings: `crates/greycard-core/src/develop/timing.rs:14`). Kernels partition by rows: RCD `par_chunks_mut(width)` (`crates/greycard-core/src/develop/rcd.rs:92-102`), warp `par_chunks_mut(width * 3)` (`develop/warp.rs:207`), reduced bin by output rows (`develop/reduced.rs:283`). NLM tiles (`develop/nlm.rs:270-293`). No `std::simd` / `wide` usage was found in `greycard-core`.

The develop worker is one thread, one job at a time (`crates/greycard-engine/src/worker/mod.rs:1-3`). Thumbnails run on a separate pool (`crates/greycard-engine/src/thumbpool.rs:1-4`). Reduced develops share the develops’ threads and run at most one at a time while a frame is open (`reduced.rs:82-90`).

## 6. Memory layout and allocation reuse

CPU working pictures are interleaved RGB `f32`, row-major (`crates/greycard-core/src/image.rs:6-14`). GPU full-float pictures are three `R32Float` array layers, not RGBA (`crates/greycard-gpu/src/plumbing.rs:23-33`, `43-64`). Upload and readback use two ~16 MiB staging bands; the CPU fills or unpacks the next band while the device copies the last (`crates/greycard-gpu/src/transfer.rs:1-12`, `23`).

Walk buffers are `Mosaic`, `Camera`, `Working(Arc<WorkingImage>)`, `Device`, or `Texture` (`walk.rs:144-168`). Arc sharing avoids copying a working picture between keeps.

## 7. GPU residency, upload, readback, submission

A `Context` holds the device, queue, and per-op pipelines (`crates/greycard-gpu/src/lib.rs:359-404`). The editor lends its device so an op’s texture is the viewport’s without a copy (`lib.rs:476-483`, `worker/mod.rs:940-943`). Export may build its own context (`lib.rs:495-510`). Pipelines that an edit may never use (defringe, effects, lens blur, demosaic) are built on first use (`lib.rs:369-404`).

Viewport develops end at a half-float texture (`walk.rs:167-168`, `stages.rs:42-44`). Export runs device stages then reads back full floats for the CPU finish (`stages.rs:45-48`). `read_viewport_shrunk` shrinks before readback (`lib.rs:31-32`).

Submission is per op: encode, `queue.submit`, wait as needed (`transfer.rs:273`, `sharpen.rs:1369`). Long ops pace submissions to a time budget so a driver does not reset the GPU (`crates/greycard-gpu/src/pace.rs:1-20`). Out-of-memory declines a size for a while and falls back to CPU (`crates/greycard-gpu/src/memory.rs:1-14`).

Thirty-four WGSL shaders: viewport, scope, peaking, osharp; GPU amaze, rcd, vng4, demosaic, xtrans, mimizan, mimizan_fft, mimizan_solve, ca, ca_xtrans, lens, defringe, denoise, local_contrast, local_contrast_box, local_contrast_fused_box, local_contrast_fused_moments, dehaze, dehaze_sums, effects, lens_blur, film, film_frame, sharpen_iterate, sharpen_planes, sharpen_tiles, sharpen_apply, dual, half, shrink.

## 8. Input coalescing

The engine worker keeps one develop slot: “The newest open or develop; an older one still queued is dropped” (`worker/mod.rs:963-964`). `send` folds a develop into a waiting open of the same frame (`worker/handle.rs:652-663`, `1254-1276`). The window’s first round gives way to a newer generation when the rest of the walk would not serve that newer request (`worker/supersede.rs:1-12`). The UI shows only the newest generation’s picture (`supersede.rs:1-4`).

## 9. Background and preview work

- Thumbnail pool, beside the develop worker (`thumbpool.rs:1-4`, `worker/mod.rs:1-3`).
- Neighbor base prefetch onto a shelf after the open frame is quiet (`worker/prefetch.rs:1-18`).
- Reduced develops of unopened frames, idle 1500 ms while editing (`reduced.rs:93-96`).
- First-round highlight fill deferred (`develop.rs:42-48`).
- Seen-region sharpen, then settle (`seen.rs:1-16`).

## Lessons that can keep LUMINEXIS parity

Adoptable without changing darktable-ported maths:

1. Resume from the last matching later-stage checkpoint (GreyCard Keep / walk resume). LUMINEXIS CPU already stores later stages; GPU currently restores only camera RGB and the pre-colour-in prefix.
2. Do not clone a cached frame on every hit; share or move the buffer.
3. Give way / drop in-flight work that a newer edit will not use. LUMINEXIS already coalesces queued renders to the newest revision; an in-flight render still runs to completion.
4. Keep GPU pictures resident and present them; avoid a full readback on the interactive path.
5. Persistent thread pool and row partitioning (already `lx-par`).
6. Prefetch the full-resolution frame while Fit is idle, so first zoom does not start from a cold graph.

Not adoptable without breaking parity or an owner rule:

- Moving exposure/contrast into a display shader (GreyCard look ≠ darktable modules).
- Held reduced-resolution Detail drags (owner rule: full Fit size during a drag).
- Developing the open frame at full sensor size for Fit (LUMINEXIS Fit is canvas-sized, matching darktable’s preview pipe).
