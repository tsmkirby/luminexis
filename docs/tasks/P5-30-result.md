# P5-30 Colour mixer Auto engine

## Implementation

- `lx-chroma::solve::mixer` uses the wheel solver’s Cohen–Or target construction. It can use a selected relationship or resolve Auto from the reference render. The reference fixes the template rotation and ideal fit across the mixer-only and combined solves.
- A baseline and three rendered channel probes form a local Jacobian over the 24 controls. Chroma weights drive the bounded least-squares solve in OKLab. A second solve uses the residual from the best registered candidate render. A score-based refinement also proposes a bounded per-band adjustment in each channel. Candidate ranking and protection use the rendered pixels. The bounds respect semantic slider limits and the loaded native node values.
- Amount 100 selects the highest-scoring sampled candidate that passes the existing skin-only screen on the rendered pixels. Amount 0–100 interpolates the semantic values. Above 100, each selectable setting has a strictly higher measured ChromaScope fit than the preceding setting. The final retained setting is at 200. Between verified upper steps the API holds the previous setting. Amounts below 100 can be scored on demand.
- `lx_app::mixer_auto` exposes semantic states by Amount, the best-fit marker, reference and current fit, protected fit, reachable fit, and ideal fit. The combined solve replays the active or proposed wheel grade after the mixer and rendering character before each fit measurement. The release API retains stale advice and rejects a superseded result.
- GPU analysis uses the existing `colorequal`, Sigmoid, grade, and display shaders. Each candidate uploads native LUTs for hue, saturation and brightness plus the brightness-dependent filter constants. The GPU batch shares the saturation blur and UV prefilter and restores the two prefiltered work planes before each candidate. A registered-render callback accepts other pipeline tails. Production Auto adds no darktable bridge dependency.

## Verification

- `cargo test --offline -p lx-chroma` passed 14 tests per run at `LX_THREADS=1` and `8`. The synthetic mixer regression checks repeatability, preservation of the shared target, and scores of returned controls.
- `cargo test --offline -p lx-chroma --test oracle archived_s2 -- --ignored --nocapture` passed both archived S2 gates. Wheel conversion agreed exactly in both directions, and the largest probe histogram L1 difference was `2.273451e-8`. SHA-256 matched for all 26 archived files.
- `cargo test --offline -p lx-chroma --test solve fit_corpus -- --ignored --nocapture` passed the existing wheel corpus test at `LX_THREADS=8` with `LX_SOLVER_RAW_LIST` set to the four advice RAWs. It exercised six relationships per photo and returned in 187.88 s. Source SHA-256 lists matched.
- `cargo test --offline -p lx-semantic` passed 30 tests. The repeated run bracketed the source Nikon D750 RAW with matching SHA-256 hashes. The first combined crate invocation relied on the existing semantic tests’ source checks before the external SHA-256 wrapper was added.
- `cargo test --offline --manifest-path ports/lx-op-colorequal/Cargo.toml` passed all three port gates, including thread invariance. Separate `LX_THREADS=1` and `8` oracle runs passed both gates. Each reported 18/18 captures with zero field/LUT differences and zero differing pixel lanes. All 72 oracle files had matching before and after SHA-256 hashes.
- The staged `libcolorequal.dll` matched the shipped darktable 5.6.2 build under `spikes/s4_dt_build/build` with SHA-256 `03e8d789bafac3f971785666bb5685b2f549ddd8c6810ad8dc0e08d91b460443`. The shared bridge was neither rebuilt nor restaged.
- `cargo test --offline -p lx-app --lib mixer_auto_corpus -- --ignored --nocapture` passed on the four advice corpus RAWs. The test compares actual offscreen oracle renders, requires the combined fit to exceed both individual fits, checks increasing upper steps, and repeats both mixer solves on each image with exact solution equality. SHA-256 matched before and after every corpus run.
- Rerunning the same app test binary at `LX_THREADS=1` passed. Fingerprints of the bit patterns of all Amount settings and verified scores matched the `LX_THREADS=8` run on all four photos. The same binary passed the release lifecycle test `mixer_auto::tests::mixer_release_retracts_superseded_work`.
- `cargo test --offline -p lx-pipe --lib gpu::pipe::analysis::tests -- --include-ignored --nocapture` passed all three analysis tests. The new brightness test compares candidate batches to individual replays byte for byte, verifies increasing brightness and checks the padded checkpoint round trip.
- `cargo test --offline -p lx-pipe --test gpu_twin colorequal_twin_on_fixtures_and_corpus -- --nocapture` passed the existing gate across 18 captures and four RAW checkpoints. The maximum linear GPU/CPU error was `5.245209e-6` on the default RAW checkpoints and `1.118183e-4` across the parameter sweep. All 76 hashed files matched.

## Corpus fit and speed

The Fit bounds were 256 × 192 on an RTX 4090 (Vulkan), with `LX_THREADS=8`, `CARGO_BUILD_JOBS=4` and the optimized test profile (opt level 2). Fit scores are ChromaScope percentages from offscreen oracle renders. The three timings measure warm solves. Mixer after wheel takes the selected wheel grade as input, so computing both passes from scratch also takes the wheel solve time.

| Photo | Relationship | Current fit | Wheel only | Mixer only | Both | Wheel ms | Mixer ms | Mixer after wheel ms |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Nikon D750 | Square | 36.01189 | 45.22615 | 45.49552 | 47.70954 | 62.09 | 68.37 | 53.39 |
| Nikon Z6 II | Triadic | 34.22427 | 38.99641 | 36.14143 | 46.82118 | 61.97 | 70.40 | 63.44 |
| Leica M10 | Square | 25.53102 | 26.11589 | 27.04045 | 27.40425 | 79.58 | 79.36 | 80.31 |
| Canon R6 | Complementary | 47.31637 | 49.27921 | 48.95492 | 50.19441 | 44.39 | 73.48 | 86.59 |

The combined fit exceeded the better individual fit by 0.36–7.82 percentage points. GPU analysis fits differed from the corresponding oracle scores by less than 0.0002 percentage points at the printed precision. Reusing the exact prefilter preserved the solution fingerprints from the preceding run. An earlier eight-worker run took 46.92–97.14 ms per warm pass. The one-worker confirmation run took 52.24–105.77 ms per warm pass and reproduced all four eight-worker fingerprints. The first wheel call in the eight-worker processes took 863–931 ms. The timing logs are under `luminexis/target/p530-corpus-final*.log`.

## Remaining

- Connect Auto’s release API to the editor’s production checkpoint provider. The mapped Fit checkpoint used by wheel advice is already downstream of `colorequal`. Native mixer replay needs the Rec.2020 checkpoint before that operator, including the released white-balance, exposure and tone edits. The current native Sigmoid replay route accepts that checkpoint as an input.
- Extend the built-in batched replay to AgX, Filmic and BaseCurve. These mappers do not share the Sigmoid tail. The registered engine API can consume a caller-provided renderer for those characters.
- Qualify latency at the production Fit size and from cold device state. The sub-100 ms timings cover the warmed eight-worker individual solves at the tested 256 × 192 bounds. Single-worker spikes, startup and the two sequential passes together exceed that budget. Darktable offers the underlying colour equalizer render as an OpenCL baseline for the operator. P5-30 timings cover the fit solver and candidate verification.
- The inherited `colorequal` shader exceeds the `1e-5` linear pixel target on the parameter sweep. The worst case was the Leica q09 capture with hue shift +23° and hue smoothing 0.05. The existing tolerance stayed in force. The batching change retains the same shader and results.

## Proposed STATUS row

| Colour mixer and colour strip Auto | Deterministic 24-control solve at 1 and 8 workers on the four advice corpus photos | Batched Sigmoid replay. Production checkpoint hookup and other rendering characters are pending. | Warm eight-worker solves at 256 × 192 Fit took 44–97 ms on the RTX 4090. [P5-30 results](tasks/P5-30-result.md) |

## Proposed README text

The colour mixer Auto engine uses the Live wheel’s harmony target to solve hue, saturation and luminance for eight bands. It measures fit after the selected wheel grade and uses skin protection at 100%. Above 100%, each selectable step increases the measured ChromaScope fit.
