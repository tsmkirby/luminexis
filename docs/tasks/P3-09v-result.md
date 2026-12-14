# P3-09 verification result

Verdict: **PASS**. Independent re-run of Sol's slice-1 commands: exporter exit 0, `cargo test -p lx-chroma` exit 0, all differential residuals exactly zero.

## ChromaScope untouched: yes
- `C:\Dev\ChromaScope` is a git repo (HEAD `c356449`, 2026-12-13). `git status --porcelain` before the run = 25 entries, after the run = the same 25 entries: `M docs/AGENTS.md` (mtime 2026-12-14 13:39:38, i.e. rewritten ~40 min *before* this run, by another agent) plus 24 pre-existing `M docs/ux/v3/*.png` (mtime 2026-12-13 11:33–11:34).
- `Get-ChildItem -Recurse` over `C:\Dev\ChromaScope\chromascope` for files newer than 6 h: none. No `__pycache__` created in the last 2 h. Only file in the whole tree touched within 2 h is the pre-existing `docs/AGENTS.md`.
- Corpus inputs unchanged (NEF mtimes 2026-12-13 17:05, `astronaut.png` 2026-12-13 08:26). `export.py` hashes every source before/after `load_image` and raises if it differs; it did not raise. Its only write target is `lx-chroma/tests/fixtures`; `sys.dont_write_bytecode` is set.

## Exporter (`tools/chroma_oracle/export.py`, numpy 2.5.5)
`Exported wheel, core and 8 preview fixtures to C:\Dev\LUMINEXIS\luminexis\crates\lx-chroma\tests\fixtures` — exit 0, 12 files (wheel/core/patches/ramps/gray/blue_fold/random/astronaut/nikon_d750/nikon_z6ii + manifest). Preview sizes: patches 29x4 (104 chromatic), ramps 96x32 (3028), gray 97x1 (0), blue_fold 81x1 (81), random 64x44 (2730), astronaut 74x74 (2271), d750 80x54 (3644), z6ii 80x54 (181). Probe weights sum to 1.0 per chromatic image, 0 for gray.

## Test result lines (verbatim)
- `test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s` (lib)
- `test result: ok. 5 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 0.05s` (tests/oracle.rs: preview_validation, core_matches_python, wheel_matches_python, preview_histograms_match_python, preview_cloud_and_metrics_match_python)
- `test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s` (doc-tests)
- `--locked` re-run of the documented command: identical, exit 0. 2 tests `ignored` are the opt-in `archived_s2_*`.
- Extra (not in the brief, run for completeness, `LX_CHROMA_S2_FIXTURES=spikes/s2_chroma_rs/fixtures --ignored`): `test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 0.04s`.

## Residuals vs targets (wheel 1e-5 deg, histogram L1 1e-6)
Wheel fixture (4366 forward, 7431 inverse, 4366 roundtrip samples): forward `0.000000000e0`, inverse `0.000000000e0`, roundtrip `0.000000000e0` deg. `ang_diff` (5 pairs) exact to 1e-12; 18 wheel names and 254 hue-channel boundaries string-identical. No failing comparison.
Preview histograms, all 8 fixtures x {Rec.2020, XYZ}: hue L1 `0.0`, wheel L1 `0.0`, probe L1 `0.0` (16/16 comparisons); `chroma_hist` and `wheel_hist_count` bin-for-bin equal. Cloud: max wheel residual `0.0` deg on every fixture; pixel_index, weight, chroma, lightness exact to 1e-6; metrics/tint/cast/cast_direction all exact.
Archived S2: wheel forward/inverse `0.0` deg; probe L1 astronaut `1.835401301e-8`, synthetic_random `2.273450527e-8`, synthetic_bands `1.921775780e-8` (target 1e-6).

## Mismatches vs Sol's claims
None that flatter the port, but two corrections:
1. Sol wrote "The new full-precision wheel and preview test residuals remain to be measured on the host". They are now measured and are exactly `0.0` — bit-identical, not merely within tolerance. I confirmed with an out-of-tree harness (copied sources, no edits) that the f64 map matches every fixture value to the last printed digit, so the zeroes are real bit-parity, not a truncated comparison or a fixture regenerated from the same wrong code (fixture values are indepenent Python/NumPy output; e.g. wheel 0 -> 29.227136611938477, 359.999 -> 29.226901044880).
2. Sol's note that the crate "uses std and serde" omits the `serde_json` dev-dependency needed by `tests/oracle.rs`.
Corroborated: S2 numbers Sol quoted reproduce exactly; exporter does hash sources and writes only under `tests/fixtures`; tolerances in `oracle.rs` are unmodified `1e-5` / `1e-6`.

## Caveats
- Another agent was concurrently editing the LUMINEXIS workspace during this run (`luminexis/Cargo.lock`, `crates/lx-pipe/tests/live.rs`, `docs/tasks/P3-10-live-run.log` changed at 14:20–14:22); the lockfile delta is `lx-op-exposure`, not `lx-chroma`. Results above are unaffected, but the tree was not quiescent.
- `gray.json` has 0 chromatic pixels, so its hue/wheel/probe comparison is trivially 0; it only exercises the no-cloud path.
- My temporary probe crate and logs live outside the repo (`$env:TEMP`, `docs/tasks/_p309v_*.log`); no source file was edited.
