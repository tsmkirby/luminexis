# P5-27 Solved advice card

## Reproduction

Run from the worktree root. The offscreen test copies and checksums each RAW around its run and writes both screenshots from Slint's memory renderer.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:LX_THREADS = '8'
$env:LX_QUIET_CRASH = '1'
$env:CARGO_TARGET_DIR = "$PWD\luminexis\target"
$env:LX_DEFAULT_RAW = (Get-ChildItem bench/work/fullcorpus/nikon -Filter 'Nikon_-_D750*.NEF' | Select-Object -First 1).FullName
$env:LX_DATA = "$env:CARGO_TARGET_DIR\p527-suite-data"
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app -p lx-chroma --no-fail-fast -- --test-threads=1

$env:LX_DATA = "$env:CARGO_TARGET_DIR\p527-data"
$env:LX_SOLVED_ADVICE_RAW = (Get-ChildItem bench/work/fullcorpus/nikon -Filter 'Nikon_-_D850*.NEF' | Select-Object -First 1).FullName
$env:LX_SOLVED_ADVICE_SHOTS = "$PWD\docs\readme"
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app --test solved_advice -- --ignored --nocapture --test-threads=1
```

## Done

- Current and the left side of the arrow use the measured fit of the photo's current edit. The right side uses the confirmed fit for the selected Amount and shows a pending indicator while measuring.
- The description uses the displacement from the current grade to the confirmed target in each tonal zone. The closest of twelve wheel hues names its direction. Moves below half a point on the 0–100 wheel radius scale are omitted. Gentle moves are below 20 points, moderate moves are below 50 points, and strong moves start at 50 points. Balance and Blending wording follows changes at the controls' displayed whole-point precision.
- The card keeps the last confirmed description while an Amount render is pending and only replaces the text when the wording changes. The card reserves room for two wrapped sentences so the slider remains stationary. The Amount pointer test uses the rendered marker position, and the panel test scrolls the Optics header into view. Both keep their original checks.
- When the 100% grade falls below the existing Apply threshold, the card still shows “No further grading recommended.”
- Generated both 1920×1080 captures offscreen at the requested paths. The original PNGs were absent from the worktree. [D850 at 100%](../readme/advice-solved.png) and [D850 at 200%](../readme/advice-solved-200.png).

## Measured

- Both offline release suites passed. `lx-app` reported 61 passes and 16 existing ignores, and `lx-chroma` reported 13 passes and 3 existing ignores. Counts exclude subprocess reports. The explicit offscreen solved-advice test also passed.
- D850 Square shows 51.9% → 55.3% at 100% and 51.9% → 56.2% at 200%. Both show Ideal 75.0%, Reachable 56.2% and Current 51.9%. The 200% capture shows the skin protection note.
- The offscreen regression also confirmed Canon CR3 Complementary at 47.3% → 49.1%, D750 Square at 36.5% → 45.9%, Z 6 II Triadic at 55.5% → 61.4% and Z 6 II Square at 44.6% → 59.7%, all at 200%. It exercises the description at 0%, while 199% is pending, after 199% confirmation, and when returning to the cached 200% grade. It also checks the existing edit-release paths.
- An intermediate layout run exposed the offscreen Optics click, and a second run was stopped while the V2 test waited for the no-recommendation status. No command reached the ten-minute limit. No GUI windows or junctions were created, and no Git commands were run.
- Run logs are in `luminexis/target/p527-offscreen.log` and `luminexis/target/p527-suites.log`.

## Open

- No outstanding P5-27 work.
