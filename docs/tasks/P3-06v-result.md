# P3-06v result — verification of Sol's slice 3 build

**Verdict: PASS.** Build clean (0 warnings), every test green, benchmark within a few ms of the claims, all four
screenshots present, and no reduced-resolution render or RAW/sidecar write in `lx-app/src`. Only mismatches are
benchmark numbers (±0.2–5 ms, noise) and the fact that all new interactions sit in one test, not per-feature tests (§6).

## 1. Build — `cargo build -p lx-app --release`
No errors. `Finished \`release\` profile [optimized] target(s) in 12.65s`. **Warnings: 0.**

## 2. Tests (both exit 0)
`cargo test -p lx-app -- --nocapture`: `ok. 8 passed; 0 failed` (lib); `ok. 0 passed` (main);
`ok. 1 passed; 0 failed` (basic.rs, 5.11s); `ok. 1 passed; 0 failed` (photo.rs, 6.08s);
`ok. 1 passed; 0 failed` (pointer.rs, 3.01s); `ok. 1 passed; 0 failed` (screenshot.rs, 2.21s); `ok. 0 passed` (trailing).
`cargo test -p lx-semantic`: `ok. 0 passed` (lib); `ok. 2 passed; 0 failed` (bridge.rs, 1.08s);
`ok. 3 passed; 0 failed` (engine_controls.rs, 15.25s); `ok. 9 passed; 0 failed` (semantic.rs); `ok. 0 passed` (trailing).
Failing tests: **none.**

Test names for the new interactions — all one test, `tests/photo.rs:59` `photo_interactions_use_the_full_fit_preview`:
inspector loupe/probe/mini rows `photo.rs:73-117`; tone touch `photo.rs:119-160`; variation strip `photo.rs:171-217`;
Esc/cancel `photo.rs:116` (mini) and `photo.rs:186-189` (strip). No separately named tests exist.

## 3. Benchmark — `cargo run --release -p lx-app -- --bench-latency` (verbatim)
```
slider input -> first visible frame (live drag frame 1600x1069, full-window software render, n=20): p50=60.5 ms p95=62.4 ms min=58.9 max=69.8
         release -> committed visible frame: p50=0.0 ms p95=0.0 ms min=0.0 max=0.0
         variation open -> first visible tile (n=5): p50=38.8 ms p95=39.6 ms min=38.4 max=39.6
         variation open -> all five visible tiles (n=5): p50=165.4 ms p95=230.0 ms min=164.1 max=230.0
```
Frames at `1600x1069`; the documented Lensfun warning appeared; exit 0.

## 4. Screenshots
| file | bytes | modified | pixels |
|---|---|---|---|
| `docs/ui/shots/p3-06-inspector.png` | 1 471 224 | 2026-12-14 14:04:32 | 1920x1080 |
| `docs/ui/shots/p3-06-tonetouch.png` | 1 514 523 | 2026-12-14 14:04:32 | 1920x1080 |
| `docs/ui/shots/p3-06-variation.png` | 1 651 230 | 2026-12-14 14:04:34 | 1920x1080 |
| `docs/ui/shots/p3-06-basic.png` | 1 590 829 | 2026-12-14 14:04:35 | 1920x1080 |

All present; nothing regenerated. Their timestamps are from my own `cargo test -p lx-app`, which rewrites them
offscreen through `photo.rs` `capture()` → `headless::write_png`; no window was opened.

## 5. Rule checks (grep only)
Reduced-resolution previews — **clean**:
- `interactive_px`, `LX_INTERACTIVE`, `downscale`, `thumbnail`: 0 hits in `lx-app/src`.
- `/ 2`: only `src/display.rs:17` (`1.0 / 2.4`, sRGB TRC) and `src/controller/photo_controls.rs:80,100,115`
  (`frame.w / 2, frame.h / 2` = frame centre). Not resampling.
- `half`: comments only — `src/photo.rs:9` ("halfway in EV"), `src/worker.rs:20-26` ("no reduced-resolution previews").
- `render_pipe(`: defined `src/worker.rs:103-106` as `RenderSize::Fit(fit_px(), fit_px())`; callers only
  `src/worker.rs:150` and `:210`, neither passes a size. No non-`fit_px()` size argument.

File writes in `lx-app/src` — **no RAW/sidecar writes**:
- `src/headless.rs:143` `File::create` inside `write_png`: writes a PNG to the caller's path (tests → `docs/ui/shots/*.png`;
  `headless::run_screenshots` outputs).
- `src/controller.rs:152` `OpenOptions::create+append`: the latency log at `target/lx-app/latency.log`
  (`src/main.rs:42`; same path in tests via `src/headless.rs:49`).
- No `fs::write`; no path derived from the RAW or beside it.

## 6. Claim vs measurement
- Drag: claimed 61.2/65.9 ms → 60.5/62.4 ms — **mismatch** (−0.7 / −3.5 ms, noise).
- Release: claimed 0.0/0.0 ms → 0.0/0.0 ms — match.
- Strip first tile: claimed 38.6/39.0 ms → 38.8/39.6 ms — **mismatch** (+0.2 / +0.6 ms).
- Strip five tiles: claimed 163.0/225.0 ms → 165.4/230.0 ms — **mismatch** (+2.4 / +5.0 ms).
- "`cargo test -p lx-app -p lx-semantic` passed": match (25 passed, 0 failed).
- Four screenshots, no reduced-res preview, no RAW write: match.
- Tests "check the inspector, tone touch, strip, Esc": match functionally, but all in one test — no per-feature names.
