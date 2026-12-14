# P3-10 result: exposure swapped in lx-pipe, swaps enabled in lx-app

Outcome: done. Exposure is registered next to sharpen, `LX_SWAP=all`/`exposure` install it, and every live case is
0 RGB bit diffs against stock on preview and export (1600 px and full resolution), alone and with sharpen.

## Files changed
- `ports/lx-op-exposure/src/lib.rs`: additive `Data::from_committed(black, exposure, percentile, target, deflicker)`, with
  a test proving it equals `commit_params` for the same params/image, both compensations included.
- `luminexis/crates/lx-pipe/{src/lib.rs,Cargo.toml}`: `EXPOSURE` registered; the adapter reads the committed
  `dt_iop_exposure_data_t` (`exposure.c:66-75,104-110`: `black`@4, `exposure`@8, percentile@12, target@16, `deflicker`@28)
  and scales `processed_maximum[0..3]` by `d->scale` (`:564-565`); deflicker pieces are declined.
- `luminexis/crates/lx-dtbridge/{c/dtbridge.h,c/dtbridge.c,src/engine.rs,src/ffi.rs,src/lib.rs}`: the swap callback now
  returns `int32_t` (non-zero declines the piece, so the module's own `process_plain` runs — a real stock fallback that
  also owns `processed_maximum`) and takes the new `float *pipe_state` argument; `ProcessOutcome::{Done,FallBackToStock}`
  in Rust, and a panicking callback declines. DLL rebuilt (54582 B), staged, manifest patched.
- `luminexis/crates/lx-pipe/tests/live.rs`: exposure cases, a combined case, a decline case; tests serialised.
- `luminexis/crates/lx-app/{Cargo.toml,src/worker.rs,src/controller.rs}`: `lx_pipe::apply_swap` once after the engine
  starts; the `loaded ...` latency header ends `swaps=none` / `swaps=sharpen,exposure`.

## Live test (release, `--nocapture`; every row rgb 0, alpha 0, preview = export hash)
| case | D750 | M10 |
|---|---|---|
| exposure EV −1, black −2⁻¹² (1600 px) | `439c23b84813865d73f18238f725a9a1b93e68fda587cffde6dd27c9532264f3` | `fcc18df1fd882281116558308c3ef982dab12034765d742ab9c3192c932388a6` |
| exposure EV +0.7, black −0.05 (1600 px) | `21824dafc90d0074967766bd245184ede638151cf9fdbb90dbb50200ae61fbff` | `0ccdcb644851f8416dad19d4db2b3bbde76b3118b81238e53ff6bdc285308b11` |
| exposure EV +2, black +0.02 / −0.2 (1600 px) | `83cb7b767d5461cf864080e7af60a0205d78c880346aa791da39c9da5c3b62d4` | `b02b66fe0866f783f33606b843003e71cd8f969de6077dd473062ce2e3ef77c2` |
| exposure + sharpen, EV +2 (1600 px) | `9ef119c678f7308dd575b4856251cedd1225d7d7c734a3f8ec1ee31fd2fb9486` | `a0c02deeb73ac33559232e2ca59277b439ab814dde91ebfc432ae284b262bb5f` |
| full export, EV +0.7, black −0.05 | `48d18e090344f6d1d8b47b3516aa85b5d91c370bc71fa7d5d38d662af5b2ca99` (6032×4032) | `24224ca2c20e0ebd9be3b7e6e56c2c8d02f9333f4af698c9b9b8800629cc300d` (5976×3984) |

Sharpen's ten P3-01 rows are unchanged. Also verified: an exposure sentinel changes the image and unswap restores stock;
EV −1 vs +2 differ (not inert); a declining callback reproduces stock. Originals hashed before/after: unchanged, no sidecar.

## Test results
All passed: `lx-pipe` live 2 (release, 41.7 s) and 6 lib; `lx-semantic` 2+3+9+11; `lx-app` 9 lib plus basic/photo/pointer/
rendering/screenshot; `lx-op-exposure` 4 lib (incl. `from_committed_matches_commit`) and oracle 42/42; `lx-dtbridge` 11+9.

## Bench (`--bench-latency`, offscreen, release, p50, n=20)
| swaps | live-drag frame | committed frame | var. 1st tile | var. all 5 |
|---|---:|---:|---:|---:|
| none | 90.0 ms | 90.1 ms | 41.5 ms | 191.4 ms |
| sharpen,exposure | 95.0 ms | 95.0 ms | 41.2 ms | 175.3 ms |

A second pair gave 89.6/92.0 ms and 193.7/193.7 ms; the ~5 ms gap is the Rust ops, as in P3-01.

## Problems
- Deflicker is not ported and `piece->data` is read-only, so a deflicker piece cannot be reproduced. Rather than the
  pass-through the task allowed, the ABI gained the decline return and such pieces run darktable's stock process. The app
  never commits `mode = DEFLICKER`; the live suite covers the decline with a sentinel.
- The adapter needs `processed_maximum`, which no swap argument exposed; hence `pipe_state`. These corpus pipes never
  reach it (no late WB correction), so it is unit-tested only. One debug `cargo test -p lx-pipe -p lx-semantic` also died
  once with STATUS_ACCESS_VIOLATION with both live tests started in parallel; four later runs were clean.
