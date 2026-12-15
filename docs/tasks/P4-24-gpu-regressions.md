# P4-24 — GPU regressions found by the P5-03 verification (Grok, after P4-23)

1. **`lx-app` `tests/gpu_rotated.rs:99` fails after P4-17:** `max_abs 0.347`, ΔE×100 max 24.2 (the gate is 0.5).
   - Likely the 16-px row-stride change interacting with the rotated (1069×1600) frame: padding vs readback unpack, or
     an orientation remap with stride.
   - Fix it, and add an `lx-pipe` test for odd widths **and** rotated frames.
2. **`libgomp-1.dll` delay-load is missing.**
   - `lx-pipe/build.rs`'s `/DELAYLOAD` does not reach the final images, so every exe fails with `0xc0000135` unless the
     runtime is on PATH.
   - Make delay-load effective, or isolate the compiled-C reference so the shipping binaries don't import libgomp at
     all. The colorequal C path is test-only (P4-11 decision).

Build and test yourself. No git. Don't touch the `lx-app` UI files (Sol).

**Deliverable.** `docs/tasks/P4-24-result.md`.
