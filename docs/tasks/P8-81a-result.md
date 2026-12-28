# P8-81a - Tone Curve engine and saved edit

## What changed

The global user curve runs directly before the live Grade in display-linear Rec.2020.
The CPU Rec.2020 and Lab colour-output routes and the GPU Grade and analysis passes
use the same baked f32 tables. The default skips the operation. An active curve does
not enable wheel gamut compression. Imported darktable rgbcurve is unchanged.

The axis is the square root of linear intensity. The table has 8,193 entries per
active channel with linear interpolation, followed by squaring for tone curves.
Parametric offsets precede RGB master, then R/G/B independently, then GreyCard
Oklab a/b offsets by L. The three master modes are Natural (shared camera-profile
extrema interpolation), Per channel and Luminance only. Max, the rgbcurve peak
norm, scales saturated primaries without the large boost a low weighted luminance
can produce. A raised black is an additive pedestal. Outside the tone range the
curve is mirrored below zero (slope one with a raised black) and continues with its end slope above one.
Individual channel and opponent controls intentionally change colour.

GreyCard maths and licence are documented in THIRD_PARTY.md and
ports/user-tone-curve.md. This operator has no equivalent shipped darktable
object. Its reference is the GreyCard source plus the specified order, encoding
and handling, with separately written f64 test polynomials and colour transforms.
There are no new platform-specific dependencies, bridge calls or Slint changes.
The shader uses f32 WGSL. Metal has not been exercised.

## P8-81b interface

- Copy `*SemanticState::tone_curve()`, change it and call `set_tone_curve`.
  Reset with `Curves::default()`. The optional saved field is `tone_curve_v1`.
  Use the dedicated setter even though `live_grade()` also carries the curve to
  renderers. The grading setter deliberately ignores the transport field.
- In `lx_grade::curve`, use `Parametric::at`, `region` (0 Shadows through 3
  Highlights), `set_split`, `nearest_split`, and the four amounts in -100..100.
- `Channel::ALL`, `Curves::channel[_mut]`, `Points::as_slice`, `evaluate`,
  `add`, `move_point`, `remove`, and `nearest_point` work in normalized units.
  Invalid moves return false. At most 16 anchors, minimum gap 0.01.
- `encode` is the shared tone axis. `histogram` takes pre-curve linear RGBA
  and returns three 256-bin arrays. `Document::tone_curve_histogram` renders
  that input at requested Fit bounds with a temporary cache. Request it when
  upstream settings change. The colour curves use Oklab L.

## Stored pictures and invalidation

- `controller::same_edit` now compares the complete curve, covering `same_frame`,
  both native and hybrid `mask_base`, history and `Document::auto_result`.
  The edit version increments. Transfer selection appends a Tone Curve bit and
  row, preserving existing indices and independent grading sync.
- `FitKey` and `FitKey::full` compare `NativeGpuDisplay.grade.curve`.
  The resident graph uses `GpuPipe::set_grade` equality and dirties the mapper
  suffix. The persistent Grade buffer gets new curve data on a curve change.
- `MappedKey` (mapped, fit_source, sharpen_full), `CheckpointKey` (presence and
  local masks), raw_prefix hash, fast cache render_keys and cmte camera/stage
  keys describe inputs before the user curve. They deliberately stay reusable.
  `render_window_adjusted` clears adjusted stock. The no-sharpen Fit callback
  bypasses cached final output. The stock strip walks and band interiors reach
  the user operation through their caller's Grade suffix.

## Verification

Commands run from luminexis with the redirected target and a 64 MiB test stack.
All image tests are offscreen. The D750 SHA-256 before and after was
`F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665`.

- `cargo test --offline --release -p lx-grade -p lx-semantic --lib` passed
  13 + 45 tests. Includes all 65,536 gradient codes, independent references,
  point editing, neutral bits, saved edit, transfer isolation, sync and reset.
- `cargo test --offline --release -p lx-pipe --test grade_twin -- --nocapture`
  passed 2 tests, with 2 pre-existing opt-in probes ignored. WGSL validated.
  Maximum linear errors for Natural, Per channel and Luminance only were
  1.192093e-6, 1.192093e-6 and 1.370907e-6.
- `cargo test --offline --release -p lx-pipe --lib user_tone_curve -- --nocapture --test-threads=1`
  passed 2 tests each at LX_THREADS=1 and 8. Synthetic Bayer and X-Trans,
  145 by 193 bounds, all four mappers and profile curve, creative look, LCP,
  rotation and crop. Worst error 4.887581e-6. GPU bands matched whole exactly.
- `cargo test --offline --release -p lx-app --lib tone_curve_ -- --nocapture --test-threads=1`
  passed 4 tests each at LX_THREADS=1 and 8, with the opt-in timing test separate.
  D750 CPU and shared Vulkan device, changed and restored edits, Auto answer
  and cache, input histogram, radial mask, original and 50% float Rec.2020 export
  before encoding. The unmasked Fit was 958 by 641 from 961 by 641 bounds.
  Detail and Loupe compare the same 128 by 128 sensor coordinates inside
  different published margins. The initial masked comparison paired the CPU
  overlay with the GPU input to that overlay (0.398). Calling the complete
  canvas path on the GPU fixed the test. No tolerance changed.

| D750 route | Maximum absolute linear difference | Maximum 16-bit codes |
| --- | ---: | ---: |
| Fit | 1.192093e-6 | 1 |
| 100% | 7.003546e-7 | 1 |
| Loupe | 4.768372e-7 | 1 |
| Radial Fit, 801 by 535 | 2.741814e-6 | 1 |
| Original, 6032 by 4032 | 1.668930e-6 | 1 |
| Half, 3016 by 2016 | 7.748604e-7 | 1 |

## Speed

Run outside the sandbox from luminexis with the D750 fixture available and
LX_CURVE_CPU_ONLY unset. This one command runs CPU and shared GPU rows.

```powershell
cargo test --offline --release -p lx-app --lib tone_curve_drag_benchmark -- --ignored --nocapture
```

Offscreen Document worker, default capture sharpening, 2880 by 1620 canvas,
one warm-up plus seven alternating pairs. Each timed step follows a priming
step on the same slider. GPU rows wait for the queue. The CPU-only command
uses the same test with LX_CURVE_CPU_ONLY=1. This is a worker measurement,
excluding UI event processing. The GPU rows were measured outside the sandbox.

The first run at 32 workers measured 56.89 ms for a curve drag at 100%
versus 53.86 for Exposure. The CPU detail route repeated capture sharpening.
The revised path keeps its input to the curve in the existing detail_sharp
plane, then applies the point operation to the published rectangle. Its
detail_curve_input key compares the work window, resolved profiles, preview
mode and same_edit with just the curve cleared. Masks and Presence bypass
this optimization.

After this optimization, `cargo test --offline --release -p lx-app --lib tone_curve_pictures -- --nocapture`
passed at 1 and 8 workers including active-to-active changes, restoration and
return to neutral. The six CPU and device hashes agreed across worker counts.

| CPU workers and view | Exposure ms | Curve ms | Exposure with curve ms |
| --- | ---: | ---: | ---: |
| 32 Fit | 38.86 (37.34-41.31) | 31.16 (27.48-32.83) | 42.04 (40.25-43.24) |
| 32 at 100% | 53.98 (52.71-59.04) | 6.82 (6.66-7.18) | 54.74 (54.27-60.01) |
| 1 Fit | 289.07 (285.81-290.41) | 195.70 (192.12-197.89) | 300.16 (297.19-315.79) |
| 1 at 100% | 485.57 (483.53-492.63) | 23.60 (22.81-24.08) | 501.71 (498.81-502.46) |
| GPU Fit | 4.00 (3.90-5.66) | 4.08 (3.95-5.66) | 4.95 (4.79-6.72) |
| GPU at 100% | 8.13 (7.31-9.00) | 7.20 (6.33-8.24) | 9.21 (8.27-10.14) |

## Performance guide section 9

- [x] Targeted parity before and after optimization, unchanged tolerances, 1 and 8 workers.
- [x] lx-vmath lanes match scalar tone processing, including negative zero and NaN alpha. Opponent shifts still use scalar Oklab.
- [x] `cargo rustc --offline --release --lib -p lx-grade -- --emit=asm=<target>/curve.s -C codegen-units=1` found 18 vgatherdps and zero calls matching `call.*__mm256_`.
- [x] No new full-frame curve allocation. Reuse the sharpened picture, 1,024-pixel strips, and the existing Grade buffer with up to 196,656 additional bytes. The existing Lab path still allocates its Grade output.
- [x] Parallel pixel work at 1 and 32 workers. Panel histogram is a separate serial reduction on a small Fit.
- [x] Neutral bypass with bit checks.
- [x] Point operation joined to Grade. No new halo. Band seams tested.
- [x] Final keys and invalidation covered above. Input checkpoints intentionally exclude the curve.
- [x] Fit, 100%, Loupe, full and half export, bands, crop and rotation covered across the fixtures above. No claim of a full Cartesian matrix.
- [x] f32 GPU twin uses the existing prewarmed Grade pipeline and persistent parameter buffer. No new pixel readback.
- [ ] Peak RAM/VRAM not measured. There is no equivalent display-referred darktable operator for an equal-work module comparison.

## Remaining verification and proposed guide addition

- An active curve adds about 1 ms to other drags on the GPU, because the Grade pass then runs. Peak memory was not measured.
- Real noisy pixels: Nikon D750 and Fujifilm X-T5, full and half export, also without sharpening and with a color curve. Lens, profile
  and look coverage uses synthetic inputs. Complex masks and the undo command belong to P8-81b.
- The proposed guide addition is to keep the sharpened detail plane before point operations and apply them only to the published area. On D750 the 32-worker curve median fell from 56.89 to 6.82 ms. No extra picture was allocated.
