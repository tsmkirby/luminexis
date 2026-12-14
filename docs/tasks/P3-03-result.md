# P3-03 dossier review

**All three dossiers are approved with corrections.** The appended reviews give source evidence and list the missing fixtures.

- [Exposure](../ports/exposure.md#sol-review-2026-12-14) — **Approve with corrections.** C forms the denominator in f32 before the nominal f64 reciprocal. The s4 object emits an f32 divide. Fixtures still need exact-zero and negative denominators.
- [Sigmoid](../ports/sigmoid.md#sol-review-2026-12-14) — **Approve with corrections.** The s4 compiler lowers several constant-base powers to `expf` and changes slope evaluation. Match the recorded commit-data bits before judging pixel parity.
- [Colorequal](../ports/colorequal.md#sol-review-2026-12-14) — **Approve with corrections.** The non-resized guided filter aliases full-resolution buffers. It feeds already-blurred UV into the final blend and blurs the hue correction lane. Capture the intermediates to pin this behavior.

Reviewed the local 5.6.2 source, generated Release rules, compiled objects and existing fixture metadata. No new oracle captures were made.
