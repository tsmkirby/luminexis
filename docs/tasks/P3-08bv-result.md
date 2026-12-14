# P3-08bv result — lx-op-sigmoid verification (read-only)

Verdict: PASS. `cargo test --release -- --nocapture` in `ports/lx-op-sigmoid`, exit 0.

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out (unittests src\lib.rs)
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out (tests\oracle.rs)
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out (doc-tests)

Sweep: N/56 exact — 56/56 rows, every row printed `0 field diffs`
(`defaults` … `contrast_10_skew_1`), matching the P3-08b claim of 56.

Pixels: exact 36/36 cases (leica_m10 g01–g18, nikon_z6_2 g01–g18).
Every case printed `max_abs=0.000000000e0 max_ulp=0 alpha_ulp=0`.
No non-zero case exists, so no max_abs/max_ulp outlier to report.

Tolerance lines (tests/oracle.rs, verbatim, no tolerance constants exist —
comparison is exact):
  102: `    assert!(mismatches.is_empty(), "commit sweep mismatches:\n{}", mismatches.join("\n"));`
  138: `        let (mut max_abs, mut max_ulp, mut worst) = (0.0f32, 0u32, 0usize);`
  155: `        if max_ulp != 0 || alpha_ulp != 0 {`
  160: `    assert!(failures.is_empty(), "pixel oracle mismatches:\n{}", failures.join("\n"));`
Note: gate is bit-exact (`to_bits()` compare at oracle.rs:91,94; `max_ulp != 0`),
which is stricter than P3-08b's prose "Tolerance stayed 0" implies.

Mismatches vs P3-08b claims: none. 2 tests, 0 failed, 56/56 sweep, 36/36 pixels
with max_abs/max_ulp/alpha_ulp all 0, and index pixel 0 / channel 0 all agree.
No source edited.
