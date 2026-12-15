# P4-55: highlights, the remaining modes (DeepSeek)

`ports/lx-op-highlights` ports opposed, linear opposed and clip exactly. **Segmentation, guided laplacian, inpaint
(reconstruct colour) and LCh** return `NotPorted`. Port them faithfully, using `docs/ports/highlights.md` (extend it
from the source where it is thin; darktable source is `spikes/s4_dt_build/src`) and the capture harness (extend
`tools/module_oracle` with a new bin, as P4-34 did, for these modes' fixtures). Use one process per case and hash the
originals.

**Gates:** commit data and pixels at tolerance 0, in both thread modes, using the shipped-object method where
`-ffast-math` bites.

**Rules:**
- No git.
- Edit `ports/lx-op-highlights/`, `tools/module_oracle/` and `docs/ports/highlights.md`.
- Never loosen a test.
- Append to `docs/tasks/P4-25-result.md`, writing the section first.
