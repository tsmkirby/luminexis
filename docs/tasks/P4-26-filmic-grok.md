# P4-26 — Filmic rgb pixel parity (Grok, escalated; after P4-23 and P4-24)

DeepSeek's `ports/lx-op-filmicrgb` has gate 1 bit-exact at 197/197 but gate 2 only 13/197: median residual 1.8e-6,
p90 6.4e-5, max 0.4996 in two cases. See `docs/tasks/P4-21-result.md`.

**Do:**
- Find the per-pixel divergences: compiler lowering in `libfilmicrgb.dll`, UCRT `powf`/`expf`/`log2f`, the
  rational/spline evaluation order, the norm choice, and the highlight-reconstruction multiscale loop (`filmicrgb.md`
  hazards).
- Fix the **two max-0.5 cases first**; they are not rounding.
- **Target:** bit-exact on every case, or a proven undefined residual. The tolerance is 0.
- Run the tests yourself, in both thread modes.

**Rules:**
- No git.
- Touch only `ports/lx-op-filmicrgb/`.

**Deliverable.** Append to `docs/tasks/P4-21-result.md`.
