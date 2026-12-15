# P4-43: RCD, the lane-keyed transcription (DeepSeek)

Continue from P4-42 (`docs/tasks/P4-30-result.md`, last section).
- **Where it stands:** the digest gate now targets the shipped object (`tests/cref-ship.json`). The capture gate is at
  344,666 of 8,294,400 lanes.
- **The blocker:** the SLP-vectorised horizontal high pass (`rcd.c:205`) uses four different trees per lane class
  `(col-3) % 4` (`_949`, `_2411`, `_2359`, `_1933`), plus four for the peeled iterations (`_724`, `_769`, `_365`,
  `_805`).

**Opus decision:** transcribe it lane-keyed.
- Select the tree by `(col - 3) & 3` and by peeled-versus-body position, exactly as the GIMPLE shows. Apply the same to
  any other SLP statement that `forest.py` shows is lane-dependent.
- Use `score.py` and `whereat.py` after each statement. Keep every change that lowers the count; revert any that
  raises it.
- Document in `rcd.rs` that these trees are gcc 15's SLP decisions for the shipped build (cite the GIMPLE names).

**Target:** both gate-2 assertions at 0, in both thread modes. Keep the pooled time at 64 ms or better.

**Rules:**
- No git.
- Edit only `ports/lx-op-demosaic-rcd/`.
- No tolerance.
- **Append the result section to `docs/tasks/P4-30-result.md` before you run out of room:** write it first, then
  update it.
