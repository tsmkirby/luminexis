# P8-15 result: Harmony chip hover preview

**Closed.** Hovering Auto, Complementary, Analogous, Split-complementary, Triadic, Tetradic, or Square in Develop advice or the Color workspace now live-previews that relationship’s solved advice on the photo. Auto uses the best-fit result. The preview uses the same cached render path and Amount as hovering the advice card. Leaving the chip restores the committed photo. Hover never commits an edit.

Worktree `C:\Dev\LUMINEXIS-harmonyhover`, branch `p815-harmony-hover`. Cargo used `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P8-15\target`, `--offline`, `CARGO_BUILD_JOBS=3`, and `LX_THREADS=6`. Rendering was offscreen. The shared `dtbridge.dll` was not rebuilt. No Windows-only code or dependency was added.

## Cause

The relationship chips only selected a relationship on click. Live preview was wired only to the advice card (`harmony-hover`) and the Amount slider. Moving the pointer across Auto / Complementary / Analogous / Split-complementary / Triadic / Tetradic / Square therefore left the committed photo on screen.

## Fix

- Develop `LiveWheel` chips and Color workspace relationship pills report hover and keyboard focus. Auto / Best fit maps to the current best-fit relationship.
- `hover_harmony_chip` presents that relationship’s already-solved `VerifiedHarmony` pixels through the same preview path as the advice card, at the current Amount.
- Solved advice stays in the six-slot verified cache. A pending HarmonySearch is allowed to finish and cache; the hovered slot is then solved if it is still missing. Chip-to-chip hover replaces the preview without committing.
- Hover-exit clears the chip preview unless the advice card is still hovered. Apply still uses the selected relationship, not the hovered one.
- In Color workspace, the analysis photo follows the harmony preview and returns to the live frame on exit.
- Keyboard focus on a chip previews the same way the advice card already did.

## Verification

```powershell
$env:CARGO_TARGET_DIR = 'D:\Dev-temp\luminexis\P8-15\target'
$env:CARGO_BUILD_JOBS = '3'
$env:LX_THREADS = '6'
$env:TMP = $env:TEMP = $env:TMPDIR = 'D:\Dev-temp\luminexis\P8-15\tmp'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-chroma --tests --lib --no-fail-fast -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
```

| Suite | Result |
| --- | --- |
| `lx-chroma` lib + tests | **14 passed, 0 failed, 3 ignored.** Lib 0, harmony 1, oracle 5 + 2 ignored, solve 8 + 1 ignored. Re-run after the `lx-app` suite: same counts, exit 0. |
| `harmony_chip_hover` | 1 passed in 2.13 s inside the `lx-app` suite. Each of the seven chips is hovered with a real pointer enter and exit in Develop and in Color. The previewed frame differs from the committed frame and is restored on exit. Edit state, history length, and Auto selection stay unchanged. Synthetic charts give every chip a visible move. |
| `v2_shell` | 1 passed, 8 ignored. Advice-card hover and the Tab focus path still preview and restore. |
| `lx-app` lib + bins + integration tests | **139 passed, 0 failed, 18 ignored.** Exit code 0. Suite wall time 954.7 s. |

`panic_writes_a_local_crash_report` re-enters a child process that panics on purpose. That child exits non-zero after writing the report; the parent then passes.

Original SHA-256 values after the runs match the earlier recorded hashes. No `.xmp` sidecar was written beside them.

| File | SHA-256 |
| --- | --- |
| D750 NEF (worktree corpus and `C:\Dev\LUMINEXIS_data\corpus\nikon`) | `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` |
| Z 6 II NEF | `1B67D15817DBD4143A1F1089E2F09E319A2A2327C124E2643284509DD7621030` |
| Leica DNG | `26BE5E06DFB53A2938DAB3CA8F06024533A9C0DD0C652938F39EB48BC325F95E` |
| Canon CR3 | `4775DF76433B1E5844BC7A42B95D93EFC8438C0A4CD9681E120E23FE3E3007E8` |
| D850 NEF | `0C9438258DDAE5260B9F5A1AACE6658A723F1CB1ACACE3A6CB507116DC6DA4F2` |

No numerical tolerance was changed. No test was deleted or skipped.

## Speed

This task is a pointer-path fix. No new render kernel was added. Cached verified frames are reused, so a chip hover that already has a solved slot presents without a new search.

| Workload | Time |
| --- | --- |
| `hovering_each_relationship_chip_previews_and_restores` (7 charts × Develop and Color, pointer enter/exit) | 2.13 s |
| `lx-chroma` lib + tests | 0.26 s test time after a 0.29 s rebuild check |
| `lx-app` lib + bins + integration tests | 954.7 s wall |

## Remaining items

None for this bug. The trial portable folder was not rebuilt; the next package will pick up this change from the branch.

## Disk

Bulky outputs stayed under `D:\Dev-temp\luminexis\P8-15`. Isolated-test scratch under `target\test-tmp` was deleted after the suite. A leftover `luminexis\target\lx-app` data folder on drive C (1.7 MB of suite cache and logs) was deleted. There is no `target/` folder on drive C in this worktree. Final `CARGO_TARGET_DIR` size is **6.43 GiB** (6,900,289,895 bytes).

## Proposed STATUS row

| P8-15 | Harmony relationship chip hover | Done | Hovering Auto or any relationship chip in Develop advice or the Color workspace live-previews that relationship’s solved advice, using the same cached path and Amount as the advice card. Auto uses the best-fit result. Hover-exit restores the committed photo and never commits. Offscreen pointer tests cover every chip. `lx-app` 139 passed, 18 ignored. `lx-chroma` 14 passed, 3 ignored. |

## Proposed README text

Hover a colour-relationship chip on the Live wheel — Auto, Complementary, Analogous, Split-complementary, Triadic, Tetradic, or Square — to preview that suggestion on the photo. Auto shows the best-fit relationship. The same hover preview works in the Color workspace. The photo returns to the current edit when the pointer leaves, and the suggestion is applied only when you choose it.
