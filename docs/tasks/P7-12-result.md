# P7-12 result: Bridge-free WP6

## Done

The production app no longer links `lx-dtbridge`. Native remains the default renderer. darktable stays available as the test oracle.

- `lx-app`, `lx-library`, `lx-pipe`, `lx-semantic` and `lx-chroma` have no normal dependency on `lx-dtbridge`. The crate remains a workspace member and a development dependency of those packages.
- Runtime Bridge routes were removed from the worker, hybrid GPU path, library thumbnails, export dispatch and pipeline probe. Library thumbnails go through the Native worker. Native GPU uses the Native CPU path as its reference.
- Process-swap adapters moved to `lx-pipe/src/bridge_swap.rs` and are compiled only from unit tests, `tests/live.rs` and oracle examples.
- The Bridge thumbnail renderer lives in `lx-library/tests/engine.rs` behind a local `BridgeRenderer` wrapper.
- `LX_PIPELINE=bridge` and `LX_TEST_RENDER_ENGINE=bridge` no longer select a renderer. The app probe accepts `native`, `native-gpu` and `native-vulkan`.
- `GpuPipe::supports_fdc_hybrid_gpu` and `eval_xtrans_into_configured` are public so the X-Trans oracle example can install the same hook without putting `lx-dtbridge` back on the production crate.
- Release `lx-app.exe` builds with darktable absent from the normal dependency tree and from the PE import table.
- `docs/BRIDGE-FREE.md` checks off WP6.

No Native module graph was restructured. No numerical tolerance was changed. No test was deleted or skipped.

## Verification

Commands ran from `C:\Dev\LUMINEXIS-wp6\luminexis` with `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P7-12\target`, `CARGO_BUILD_JOBS=4`, `LX_THREADS=8`, `QT_QPA_PLATFORM=offscreen` and Cargo `--offline`. Parity tests used `P534_ORACLE_DIR=D:\Dev-temp\luminexis\P5-34\target\oracle`. Rotatepixels captures were copied to `D:\Dev-temp\luminexis\P7-12\p704` for the suite and removed afterwards. Highlights active-input dumps were regenerated under the ignored `ports/lx-op-highlights/cref` path. The RawSpeed stream probes were copied into the ignored `ports/lx-rawspeed/target/p532` location those tests expect. The Natural Earth map asset was copied into ignored `bench/work/map-review/`.

```powershell
cargo tree --offline -e normal -p lx-app -i lx-dtbridge
cargo tree --offline -e normal -p lx-library -i lx-dtbridge
cargo tree --offline -e normal -p lx-pipe -i lx-dtbridge
cargo tree --offline -e normal -p lx-semantic -i lx-dtbridge
cargo tree --offline -e normal -p lx-chroma -i lx-dtbridge
cargo build --offline --release -p lx-app
dumpbin /dependents D:\Dev-temp\luminexis\P7-12\target\release\lx-app.exe
$env:P534_ORACLE_DIR = 'D:\Dev-temp\luminexis\P5-34\target\oracle'
$env:LX_ROTATEPIXELS_CAPTURES = 'D:\Dev-temp\luminexis\P7-12\p704'
$env:QT_QPA_PLATFORM = 'offscreen'
cargo test --offline --release -p lx-app --test no_darktable_import -- --test-threads=1
cargo test --offline --release -p lx-library --no-fail-fast -- --test-threads=1
cargo test --offline --release -p lx-semantic --no-fail-fast -- --test-threads=1
cargo test --offline --release -p lx-chroma --no-fail-fast -- --test-threads=1
cargo test --offline --release -p lx-pipe --no-fail-fast -- --test-threads=1
cargo test --offline --release -p lx-app --no-fail-fast -- --test-threads=1
```

| Package | Passed | Failed | Ignored | Targets including doctests |
| --- | ---: | ---: | ---: | ---: |
| lx-library | 31 | 0 | 0 | 5 |
| lx-semantic | 37 | 0 | 0 | 6 |
| lx-chroma | 14 | 0 | 3 | 5 |
| lx-pipe | 117 | 0 | 22 | 26 |
| lx-app | 121 | 0 | 17 | 54 |

`cargo tree -e normal -i lx-dtbridge` printed nothing for all five packages. `dumpbin /dependents` listed Windows system and CRT DLLs only. `release_binary_has_no_darktable_dll_import` passed.

The Nikon D750 SHA-256 remained `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665` for both the corpus original and `bench/work/corpus/d750.nef`. The shared `dtbridge.dll` SHA-256 remained `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d` and was not rebuilt.

Logs are under `D:\Dev-temp\luminexis\P7-12\logs\`.

## Speed

This task removed Bridge runtime routes. It did not change Native kernels or remeasure darktable OpenCL. Native remains the default renderer whose earlier timings are recorded in P7-05.

| Workload | Notes |
| --- | --- |
| WP6 dependency split | No new speed campaign. Production rendering stays on the Native CPU and optional Native Vulkan paths already measured in P7-05. |

## Remaining

- **P7-05 oracle scripts.** `tools/p705_oracle.py` still sets `LX_PIPELINE=bridge`. `lx-app --pipeline-probe` now rejects that backend. Blocker: those scripts sit outside the app binary and still request the removed Bridge diagnostic.
- **Full-corpus Native route and TIFF parity.** P7-05 left corpus route coverage, the Nikon E5700 four-colour Bayer path and two resized TIFF exports open. Blocker: that work belongs to the Native pipeline job in `LUMINEXIS-bf5`, which this task was told not to restructure.
- **Milestone exactness.** WP6 removed the production Bridge dependency. The milestone Done-when still asks for full-corpus Native parity against darktable 5.6.2. Blocker: remaining Native corpus and export gaps above.

No Windows-only dependency was added. The Bridge crate remains Windows-only, and that restriction now applies only to test and oracle builds.

## Disk

Stale `target/test-tmp`, `luminexis/target`, rotatepixels capture copies and the GCC temp folder were deleted. `D:\Dev-temp\luminexis\P7-12\target` finished at **11,251,113,916 bytes (10.48 GiB)**.

## Proposed STATUS row

| P7-12 | Bridge-free WP6 | Done | The production crates no longer depend on `lx-dtbridge`. Native is the only app renderer. Release suites passed, and the shipped binary has no darktable DLL import. darktable remains the test oracle. |

## Proposed README text

LUMINEXIS Develop and Export run on the Native renderer. The Windows release binary does not load darktable. GPU acceleration is used where the Native Vulkan path is available, with Native CPU as the fallback. darktable 5.6.2 remains the reference used by the test suites.
