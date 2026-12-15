# P4-57 result: sigmoid CPU refactor (Luna; verified by Opus)

- Luna chooses the processing mode once per frame, hoists the constants, and runs both paths banded with `lx-par`. The
  floating-point operations and their order are unchanged. It added `tests/thread_invariance.rs`.
- **Opus:** `cargo test --release` passes pooled and with `LX_THREADS=1` (bit-exact gates plus thread invariance).
- **Timing is not yet meaningful:** pooled p50 was 87 ms against 73 ms before, measured while five other agent builds
  were running. Re-measure on an idle machine before claiming any change.
