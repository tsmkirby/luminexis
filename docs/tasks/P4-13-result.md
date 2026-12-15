# P4-13 result — the bridge's full render now copies the pixels once, not twice

`Engine::render` used to copy the 380 MB float buffer twice per call: `dtb_render` memcpy'd darktable's pipe
output into the engine's persistent scratch `state.buf`, and then `to_vec()` copied that again into the frame the
caller receives. The second copy is gone. A full render now allocates the frame's buffer up front, darktable's
format `write_image` fills it in one memcpy, and the frame takes that allocation by move. **One copy, none of it
ours.** The public API is unchanged, so no caller needed touching.

The C shim did not change, so `dtbridge.dll` was not rebuilt and `dll-manifest.txt` is untouched.

## The change

One file, `luminexis/crates/lx-dtbridge/src/engine.rs` (+32 −14):

| | before | after |
|---|---|---|
| buffer | `state.buf`, kept across calls | allocated per call, owned by the frame |
| darktable → us | `memcpy` into `state.buf` | `memcpy` into the frame's own buffer |
| us → frame | `state.buf[..n].to_vec()` | `buf.truncate(n)`, then move |

- `render_image` allocates `vec![0.0; buf_floats(size)?]` and passes `&mut buf` to `Bridge::render_filter`, i.e.
  straight to the `f_write` memcpy in `c/dtbridge.c`. After the shim reports `(w, h)`, the buffer is truncated to
  `w*h*4` floats, `shrink_to_fit()` gives the upper bound's surplus back, and `ImageF32::new(.., buf)` takes the
  allocation. `ImageF32::new` checks the length and moves the `Vec`; it does not copy.
- `ensure_buf`, which sized the persistent scratch, is replaced by `buf_floats`, a pure sizing function. The
  `Fit` arm is the same arithmetic as before (the requested box, with the small-start rule for `Fit(0, 0)`, which
  the shim reads as full resolution); `Full` keeps `FULL_FLOATS` as the first attempt, because the export size is
  only known after the pipe has run.
- The `FfiError::TooSmall` retry path is unchanged: it grows the same buffer and re-renders once.
- `state.buf` stays, now used only by `preview_render`, whose scratch is genuinely worth keeping (see below).

### Why `shrink_to_fit` is not a second copy

The upper bound for a full render is `FULL_FLOATS` = 120 M floats (480 MB) while a D750 frame needs 97.3 M
(389 MB), so the buffer is handed back with 91 MB of unread capacity unless it is shrunk. `shrink_to_fit` is only
free if the allocator shrinks in place, so that was measured rather than assumed:

```
cap 120,000,000 -> len 97,315,584: shrink_to_fit p50 262 us, block moved in 0/8 runs
cap  10,240,000 -> len  6,843,000: shrink_to_fit p50  42 us, block moved in 0/8 runs
```

262 µs against the 20–60 ms a real copy of that buffer costs, and the block never moved, so the path holds at one
copy. If a future allocator did move it, that would be a second copy of a shrinking amount of work, not a
correctness issue; the frame would still be exact.

### What is left, and why it is not taken here

The remaining copy is the shim's `memcpy(g_ctx.out, in, nbytes)` in `f_write`, which is inside darktable's
export. Removing it means either handing darktable a caller buffer it can write into directly, or taking
ownership of `pipe.backbuf` — and `dt_imageio_export_with_flags` cleans up that pipe (`imageio.c:1531`) before it
returns, so the buffer cannot outlive the call. The ceiling was measured anyway, with a temporary scaffold (since
deleted) that timed the shim writing into an already-warm `state.buf`:

```
full    6032x4032: Engine::render p50 434.8 | warm-buffer write p50 414.4
fit1600 1600x1069: Engine::render p50 160.7 | warm-buffer write p50 164.6
```

So at full resolution ~20 ms (4.6 %) is still reachable by a zero-copy export path — that is the page faults and
the one memcpy on a fresh 389 MB allocation. At Fit 1600 the difference is inside the noise.

`preview_render` was left on its persistent scratch deliberately. The same transformation would apply (synthetic
A/B of the identical shape at 27 MB: warm write + `to_vec` 5.8 ms against fresh allocate + write 3.9 ms), so it
would remove ~2 ms from a ~40 ms cached preview frame, about 5 %. It is not done here because the task scopes the
copy removal to `render`, and because `preview_render`'s output is what every preview fixture in the repo compares
against `render` bit for bit — changing the preview allocator deserves its own before/after, not a ride along.

## Timings

`bench/bridge_bench` (`bridge-bench render <raw>`), exactly as the task specifies: one warm-up render per size,
then five timed renders, nearest-rank p50 of the five and their min. The two binaries were run **alternating**
(before, after, before, after, …) five times per raw so that machine drift hits both sides equally, and the table
reports all 25 samples per cell as well as the median of the five run-p50s. Corpus copies under
`bench/work/corpus/`. The bench itself never writes beside a raw (it loads through the bridge, which copies under
its own cache), and the suite's guards (`FileGuard`, `AdsGuard`, `Originals::verify`,
`fixture_hashes_unchanged_after_load`) hash the originals before and after and require identical bytes and no
sidecar — all green. The two raws used here still hash to the digests `BASELINE.md` recorded
(`d750.nef` F90DEB28…, `leica.dng` 26BE5E06…) and no `.xmp` appeared beside any corpus file.

| raw | size | | p50 (ms) | min (ms) | Δ p50 |
|---|---|---|---:|---:|---:|
| D750 | full 6032×4032 | before | 469.9 | 450.9 | |
| D750 | full | **after** | **442.4** | **429.9** | **−5.9 %** |
| D750 | Fit 1600 1600×1069 | before | 171.8 | 162.4 | |
| D750 | Fit 1600 | **after** | **171.1** | **160.9** | **−0.4 %** |
| M10 | full 5976×3984 | before | 475.4 | 465.6 | |
| M10 | full | **after** | **458.2** | **443.4** | **−3.6 %** |
| M10 | Fit 1600 1600×1066 | before | 190.3 | 181.2 | |
| M10 | Fit 1600 | **after** | **189.0** | **179.5** | **−0.7 %** |

Median of the five run-p50s instead of the pooled samples: D750 full 468.8 → 442.1, D750 1600 171.8 → 172.9,
M10 full 474.9 → 457.3, M10 1600 190.3 → 189.0. The 1600 change is noise in both directions, as expected: at that
size the copy being removed is 27 MB.

Reference points from `docs/bench/BASELINE.md` table A: D750 full 458 / 442 and M10 full 476 / 457. This machine
reads ~10 ms slower on the "before" side today — other agents were working in the tree during both baseline and
now, and `SoundID Reference` plus an editor were resident — which is exactly why the A/B is interleaved rather
than compared across sessions. The 1600 rows are unchanged within noise, and the full-resolution rows are the
ones the copy was in.

### Peak working set, same runs (`render`, sampled every 20 ms)

The old shape pinned 480 MB of scratch for the life of the engine while a 389 MB frame was alive; the new shape
gives the buffer to the frame and allocates a fresh one only while rendering. Peak actually fell:

| raw | before | after |
|---|---:|---:|
| D750 full + Fit 1600 | 1728.3 MB | **1631.6 MB** (−96.7) |
| M10 full + Fit 1600 | 1704.0 MB | **1510.1 MB** (−193.9) |

## Pixel values

Three independent checks, all with zero tolerance:

1. `oracle_leica_m10_stock_is_bit_identical` and `oracle_nikon_d750_stock_is_bit_identical` render at
   `RenderSize::Full` and compare against `darktable-cli`, asserting `max_abs == 0` over the RGB planes and
   `alpha == 0`. Both pass.
2. `preview_parity_leica` / `preview_parity_nikon` require `preview_render` to equal `render` at the same `Fit`
   size bit for bit, in every state. Both pass.
3. A direct A/B of the pixels themselves: the same hash example built against the new one-copy path and against a
   temporary restore of the old `to_vec()` shape, over `Full`, `Fit 1600`, `Fit 800` and `render_until("pre:exposure")`
   at `Fit 1200`, on both raws. Every FNV-1a hash and every float sum is identical:

```
D750  full 6032x4032x4 fnv 4c38e79a96b5f7be   fit1600 fnv f3bfc971c2976dd3
      fit800           fnv c348087f98c9d404   tap1200 fnv 6513f2c754f4c446
M10   full 5976x3984x4 fnv 49e1ffc6c3f30265   fit1600 fnv 47ff96e7e8bccdc1
      fit800           fnv a2acf0cbaa3d26bb   tap1200 fnv 14b0d551340294d8
```

The temporary restore and the hash example were both reverted; the delivered tree has neither.

## Tests

The exact commands from the task, on the delivered code:

```
cargo test -p lx-dtbridge -p lx-pipe -p lx-semantic -- --test-threads=1
cargo test -p lx-app -- --test-threads=1
```

```
lx-dtbridge  ffi::tests::parses_a_short_render_buffer ... ok                 1 passed
lx-dtbridge  bridge.rs: concurrent_calls_serialise, engine_is_send_sync,
             exposure_set_param_round_trip, fixture_hashes_unchanged_after_load,
             oracle_leica_m10_stock_is_bit_identical, oracle_nikon_d750_stock_is_bit_identical,
             pipe_tap_exposure_doubles, preview_parity_leica, preview_parity_nikon,
             sha256_known_vectors ... ok                                    11 passed
lx-pipe      lib.rs: 6 tests ... ok                                          6 passed
lx-pipe      live.rs: live_exposure_matches_stock, live_sharpen_matches_stock
             (0 bit diffs on every 1600 and full export)                     2 passed
lx-semantic  lib.rs (mixer) 6, bridge 2, engine_controls 3, semantic 12 ... ok 23 passed
lx-app       lib.rs 9, basic, colour_touch, photo, pointer, rendering,
             screenshot ... ok                                            15 passed
```

58 tests, 0 failures, nothing ignored, no tolerance changed, no test removed. `concurrent_calls_serialise` is
worth naming: it fires four threads at `render` at once and requires bit-identical images, which exercises the new
per-call allocation from four callers.

Callers checked: `lx-app` (`worker.rs` uses `preview_render` only; `headless.rs` and the integration tests go
through `Headless`), `lx-pipe/tests/live.rs`, `lx-semantic/tests/{bridge,engine_controls}.rs`,
`lx-dtbridge/tests/bridge.rs`, `examples/{bench_preview,bench_slider}.rs` and `bench/bridge_bench`. All use the
unchanged `Engine::render` / `render_until` signature and all compile and pass; no caller was edited.

Two build notes: `cargo build -p lx-dtbridge --release` is warning-free. `cargo clippy` still reports the five
lints that were already there before this change (a complex `Arc<dyn Fn..>` type in `Engine`'s `Hook`
(`engine.rs:218`), collapsible `if`s in `Inner::drop` (`engine.rs:229`) and `Bridge::fail` (`ffi.rs:248`), and two
manual slice-size expressions in `ffi.rs`); none are in the changed lines and none were introduced here.

### State of the tree when these tests ran

All of the above was green on the tree that contained this change. After the last run, another agent began adding
a GPU pipeline to `lx-pipe` (`src/gpu/`, first file created 19:20, `pub mod gpu;` added to `lx-pipe/src/lib.rs`,
`wgpu = "24"` added to its `Cargo.toml`). At the time of writing that module does not compile
(`crates/lx-pipe/src/gpu/device.rs:23` passes `wgpu::InstanceDescriptor` by value to `wgpu 24`'s
`Instance::new(&..)`, and `metrics.rs` reads a `total_allocated` field that no longer exists), which makes
`cargo build --workspace` and `cargo test -p lx-pipe` fail. That is not this task's code and not this task's to
fix: `lx-dtbridge` builds clean and its whole suite still passes on the current tree
(`cargo test -p lx-dtbridge -- --test-threads=1` → 12 passed, re-run after the GPU files appeared). The
`lx-pipe` and `lx-app` results above are from the run before those files existed; the only `lx-pipe` surfaces this
change touches are `Engine::render`/`render_until`, whose signatures and outputs are unchanged, which the
`lx-dtbridge` oracle and preview-parity tests prove directly.

Running the `lx-app` suite rewrites `docs/ui/shots/*.png`, and the only differing pixels are rows 12–19 of the
header, i.e. the `latency-text` line whose milliseconds change run to run. Those files were restored to their
committed bytes, so the working tree carries only the intended change.

## Not done

- The last copy (darktable → us) is still there, at ~20 ms full-res / ~0 at 1600. Removing it needs an export
  path that writes into a caller buffer or a pipe buffer that outlives `dt_imageio_export_with_flags`; that is a
  shim change and a different task.
- The pipe is still rebuilt on every `render` (`BASELINE.md`'s other bridge overhead). Untouched here: this task
  was the copies only.
- `preview_render` keeps its scratch buffer and its `to_vec`, deliberately, on the measured evidence above.
