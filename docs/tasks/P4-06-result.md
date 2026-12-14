# P4-06 result: Rendering characters

Outcome: done. Sol's uncommitted build was already the feature; this pass checked it against the spec, closed the scope changed-count, measured the latency question, and ran the suite. P3-10's `apply_swap` path is unchanged. `lx-dtbridge`, `ports/`, `spikes/` and `lx-chroma` were not edited.

## Inventory

Status at takeover, then after this pass.

| Requirement | At takeover | Now |
|---|---|---|
| `RenderingCharacter` AgX / Sigmoid / Filmic / Base curve, default Sigmoid | done | done |
| Exactly one mapper enabled; the others stay disabled and keep their values | done | done |
| Basic Contrast bound to `colorbalancergb.contrast`, not a mapper field | done | done |
| Monotonic transfer, exact neutral | coded, unrun | tested |
| `CONTROLS.md` decision, rationale, file:line | done | done |
| Ownership test enumerates every mapper field; no Basic control writes one | done | done |
| `rendering.<mapper>.<param>` id, range, neutral, units, step from source | done | done |
| Neutral and reset equal the loaded state | done | done |
| Rendering panel under Basic, collapsed, name + Compare characters; `R` and the command bar | done | done |
| Four real full fit-resolution tiles, revision-tagged, cancellable, per-tile state | done | done |
| Hover or focus previews; click or Enter applies one history entry; Esc cancels; applied vs preview marked | done | done |
| Switching character keeps Basic values; undo restores the previous character bit-identically | coded, unrun | tested |
| Sigmoid Advanced: every `sigmoid.c` `gui_init` parameter, darktable groups, standard slider behaviour, command bar | done | done |
| AgX, Filmic, Base curve Advanced: "Full controls coming"; character switch still works | done | done |
| Innovative and intuitive line per new interaction | missing | below |
| Screenshots `p4-06-basic.png`, `p4-06-compare.png`, `p4-06-advanced-sigmoid.png` | present | regenerated offscreen |
| `--bench-latency` reports compare-open to first tile and to all four | coded | measured |
| Original hashed before and after | coded | tested |
| Scope changed-count includes a character switch and mapper edits | missing | done |

## What was finished

The semantic registry, the worker's one-mapper prepare/apply, the compare strip and the Sigmoid panel were already in the tree and matched the spec. This pass added `SemanticState::rendering_edit_count` so the scope header counts a character switch and any mapper parameter that differs from the loaded value, on top of the Basic count. The per-control changed dot was already there.

Basic Contrast no longer writes `sigmoid.middle_grey_contrast`. `compose` writes `colorbalancergb.contrast` only when Contrast is off neutral, and the worker enables that module only then. At load the worker adds AgX, Filmic rgb and Base curve if they are absent, disables every mapper except the active one, and reads their loaded defaults (including Filmic's image-dependent ones) into the baseline. Later edits of a disabled mapper stay in that module's parameters.

## Contrast decision

Mapping version 2. Basic Contrast is `colorbalancergb.contrast` (`colorbalancergb.c:99-100`, hard range −1..1, default 0), not a mapper parameter.

The module's power is `grey_fulcrum * (Y / grey_fulcrum) ^ (1 + contrast)` (`colorbalancergb.c:761,1106-1107`). The fulcrum is the loaded `grey_fulcrum`, default 0.1845 (`:99`). Semantic 0 composes no write, so the loaded render is bit-identical. Otherwise `native = clamp(loaded + v/200, -1, 1)`. At the source default, semantic −100..+100 is native −0.5..+0.5 and the exponent stays in 0.5..1.5. The pivot pixel is unchanged at every value. The module sits upstream of all four mappers (`common/iop_order.c:371-379`), so the same Basic slider applies to every character.

The module is not an identity at its defaults (see `CONTROLS.md`), so neutral leaves it disabled. Enabling it is what makes a non-zero Contrast take effect. On the Nikon D750 fit render, mean-luminance spread of a fixed highlight region minus a fixed shadow region at −100/−50/0/+50/+100 was 0.365, 0.510, 0.631, 0.728, 0.802, strictly increasing, and Contrast 0 matched the loaded hash.

## Innovative and intuitive

- **Rendering panel, collapsed under Basic.** Innovative: the scene-to-display choice is a named character, separate from the sliders. Intuitive: it sits where a Lightroom user looks after Basic, and it stays closed so everyday editing is still the Basic panel.
- **Compare characters.** Innovative: four real fit-resolution renders of this photo, not swatches or names. Intuitive: it is the variation strip applied to the whole rendering — look, then click the one you want.
- **Hover or focus previews on the main photo; click or Enter applies; Esc cancels.** Innovative: the big photo is the preview, so you judge the character at fit size while the four tiles stay up. Intuitive: hover previews and an explicit click applies, the same rule as any other preview, and Esc leaves the edit untouched.
- **`R` and the command bar.** Innovative: `agx`, `filmic`, `base curve` or `compare characters` opens the comparison already focused on that character, still uncommitted. Intuitive: same bar as `exposure 0.3`; Enter applies one history step, Esc backs out.
- **Switching character keeps Basic values.** Innovative: Basic is a layer around the character, so Exposure does not get rewritten into the mapper. Intuitive: a Lightroom user expects the Basic sliders to stay put when the curve or profile changes, and undo puts the previous character back exactly.
- **Sigmoid Advanced.** Innovative: the mapper's own parameters live inside the character you already chose, so Basic Contrast and Sigmoid Contrast are different controls. Intuitive: ordinary sliders — type a value, double-click to reset, Alt for a fine step, wheel only while focused, a dot when it differs from the loaded value — grouped as darktable groups them (look and colour, Primaries, Display luminance).
- **AgX, Filmic and Base curve.** Innovative: you can already compare and apply them before their full panels exist. Intuitive: Advanced says "Full controls coming" instead of a dead or half-built panel, and the character switch still works.

## Tests

`cargo build -p lx-app --release` finished with no warnings (one `rustc` access violation on a stale release artifact; `cargo clean -p lx-app --release` and a rebuild succeeded).

`cargo test -p lx-semantic -p lx-app -p lx-pipe -- --test-threads=1` (with `--nocapture`), exit 0:

| Crate | Result |
|---|---|
| lx-app lib | 9 passed, 2.84 s |
| lx-app basic, photo, pointer, rendering, screenshot | 1 passed each |
| lx-pipe lib | 6 passed |
| lx-pipe live | 2 passed, 234.09 s |
| lx-semantic bridge | 2 passed |
| lx-semantic engine_controls | 3 passed, 14.17 s |
| lx-semantic semantic | 11 passed |

That run was before `rendering_edit_count`. After it: semantic 11 passed again, and `rendering_characters_at_full_fit` passed again (10.07 s) and rewrote the three screenshots. Contrast spread and the RAW hash matched the first run. That second rendering run inherited `LX_SWAP=off` from the bench shell; the full suite had used the default `LX_SWAP=all`. Both passed.

The rendering test checks: default Sigmoid and a collapsed panel; Contrast 0 bit-identical to the load and monotonic spread; AgX → Filmic → Sigmoid keeps every Basic value and the Sigmoid edit; undo/redo hashes match; compare tiles equal those direct renders at full fit size; Esc does not push history; Enter on AgX matches the direct AgX hash in one history entry; a click on Base curve applies that tile. RAW SHA-256 unchanged: `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665`. No sidecar.

Screenshots, offscreen only: `docs/ui/shots/p4-06-basic.png`, `p4-06-compare.png`, `p4-06-advanced-sigmoid.png`.

## Bench and latency

`cargo run --release -p lx-app -- --bench-latency`, Nikon D750, fit 1600×1069, offscreen. Release-to-committed was 0.0 ms in every run (the live frame is reused).

| | swaps off | swaps off, repeat | swaps all (`sharpen,exposure`) |
|---|---:|---:|---:|
| Live drag, p50 / p95 | 93.2 / 115.4 ms | 81.0 / 117.8 ms | 60.7 / 65.1 ms |
| Variation, first tile p50 | 53.1 ms | 46.8 ms | 38.5 ms |
| Variation, all five p50 | 240.0 ms | 220.5 ms | 165.3 ms |
| Compare, first tile p50 | 50.6 ms | 42.0 ms | 39.7 ms |
| Compare, all four p50 | 193.9 ms | 191.4 ms | 138.1 ms |

The 60 ms → 90 ms step is not this feature's modules.

Same process, release, no UI, no swap, fit 1600, exposure edits, two warmups then seven samples (min / median / max):

- Before prepare, stock history: 38.1 / 39.6 / 40.8 ms.
- After prepare (AgX, Filmic rgb and Base curve added **disabled**; Sigmoid still the only enabled mapper; neutral frame hash unchanged): 16.0 / 16.1 / 16.4 ms.
- `colorbalancergb` enabled at its default parameters: 58.3 / 58.5 / 64.9 ms.
- That module disabled again: 15.8 / 16.1 / 16.4 ms.

A later pass confirmed the enabled set is unchanged by prepare (`rawprepare, demosaic, colorin, colorout, gamma, temperature, highlights, channelmixerrgb, exposure, flip, sigmoid`) and that exposure +0.3 still changes the pixel hash afterwards, so the faster number is a real re-render. Disabled mappers do not add drag time. `colorbalancergb` does, on the order of 40 ms at fit, but the app enables it only when Contrast, Vibrance or Saturation leaves neutral. An exposure drag does not.

The swaps-off bench is bimodal: `render_ms` clusters near 60 ms and near 100 ms, so the p50 moves between runs (93 ms, then 81 ms). P3-10's log of this same tree already contains a 61.1 ms swaps-all run and later ~90 ms runs with no rebuild between them (`docs/tasks/P3-10-bench-all.log`). This session's swaps-all run sat in the fast cluster (60.7 ms p50), in line with P3-06's 61.2 ms. Nothing here was a deterministic pipe regression to remove.

## Open issues

- AgX, Filmic and Base curve Advanced panels are still "Full controls coming". Their parameters are in the semantic registry.
- Base curve's curve arrays stay opaque until there is a curve editor. Switching character does not rewrite them.
- The Contrast weight `v/200` is an uncalibrated product slope, like the other Basic transfers.
- Filmic's black and white points are image-dependent. They are captured when the module is added at load, not from the static defaults alone.
- Sigmoid's "Preserve hue" slider stays visible when colour processing is RGB ratio. darktable hides it in that mode.
- The staged runtime still warns that the Lensfun database is missing. Pre-existing; tests and the bench completed.
