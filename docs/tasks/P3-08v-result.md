# P3-08v result — lx-op-sigmoid (verifier; no source edits). Verdict: FAIL (compiles; both gates die at fixture load, zero values compared)
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s  (unittests src\lib.rs)
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s  (tests\oracle.rs)
Harness defects (not assertions): oracle.rs:49 loads `{"cases":[...]}` into `Vec` → `invalid type: map, expected a sequence`; oracle.rs:11 reads `v["data"]` but pixel fixtures use `commit_data` → `Option::unwrap()` on `None`. Gates re-run by verifier with corrected paths, same comparisons:
sweep: 56 entries, 5 bit-exact (contrast_1.6, contrast_1.6_skew_-1, -0.65, 0, 0.65), 51 mismatch, 160 field diffs. Mismatches (entry|field|expected|actual bits): defaults|paper_exposure|0x3eb2bd00|0x3eb82a01; defaults|film_fog|0x3ac09165|0x3ab57224; defaults|film_power|0x3fc129e4|0x3fbed61c; contrast_0.7|film_power|0x3f333333|0x3f30df6b; skew_1|paper_power|0x3e4ccccc|0x3e4ccccd
more: contrast_10|paper_exposure|0x3918c0dd|0x391ac20b; white_1600|paper_exposure|0x41247525|0x4128aa58; black_15|film_fog|0x3f83f5df|0x3f823c75. film_power is ~1.2% low in every non-1.6 case (exp 1.5090909, got 1.4909091): structural, not last-bit libm noise.
pixel oracle: 36 fixtures, exact cases = 0 (all non-zero, all listed); alpha ch3 bit-exact in all 36 (0 diffs)
| case | max_abs | max_ulp | worst px/ch |
| L.g01_defaults | 5.68e-3 | 5602503 | 155011/2 |
| L.g02_rgb_ratio | 2.98e-7 | 64 | 2711/2 |
| L.g03_contrast3_skew.65 | 1.70e-2 | 1924784274 | 148378/2 |
| L.g04_c0.7_skew-1 | 4.22e-3 | 1338722 | 159690/2 |
| L.g05_white50_black1 | 5.39e-3 | 771486 | 148902/2 |
| L.g06_white1600_black0 | 2.52e-3 | 881963045 | 159690/2 |
| L.g07_hue0 | 4.91e-3 | 5605712 | 155011/2 |
| L.g08_hue50 | 5.37e-3 | 5603481 | 155011/2 |
| L.g09_rr_c1.6_skew-.2 | 4.17e-7 | 64 | 18553/2 |
| L.g10_prim_work | 3.25e-1 | 1957864078 | 154616/2 |
| L.g11_prim_rec2020 | 3.25e-1 | 1957864078 | 154616/2 |
| L.g12_prim_srgb | 2.72e-1 | 51771476 | 154616/2 |
| L.g13_prim_p3 | 3.18e-1 | 45920269 | 154616/2 |
| L.g14_smooth | 1.44e-1 | 1925349565 | 154616/2 |
| L.g15_neutral_gray | 4.71e-3 | 665382 | 148378/2 |
| L.g16_aces_like | 5.29e-3 | 11100496 | 155011/2 |
| L.g17_reinhard | 2.38e-7 | 256 | 142091/0 |
| L.g18_fit128 | 9.63e-4 | 3487638 | 9319/2 |
| N.g01_defaults | 5.21e-4 | 8803666 | 251/2 |
| N.g02_rgb_ratio | 2.98e-7 | 64 | 8759/1 |
| N.g03_contrast3_skew.65 | 1.15e-3 | 13740492 | 5666/2 |
| N.g04_c0.7_skew-1 | 3.21e-4 | 4370315 | 54504/2 |
| N.g05_white50_black1 | 2.91e-4 | 114331 | 251/2 |
| N.g06_white1600_black0 | 1.50e-4 | 1885995853 | 394/2 |
| N.g07_hue0 | 5.44e-4 | 8885314 | 251/2 |
| N.g08_hue50 | 5.33e-4 | 8839048 | 251/2 |
| N.g09_rr_c1.6_skew-.2 | 3.58e-7 | 64 | 2744/2 |
| N.g10_prim_work | 4.28e-2 | 1966915932 | 251/2 |
| N.g11_prim_rec2020 | 4.28e-2 | 1966915932 | 251/2 |
| N.g12_prim_srgb | 3.63e-2 | 43538679 | 251/2 |
| N.g13_prim_p3 | 4.44e-2 | 37067591 | 251/2 |
| N.g14_smooth | 2.99e-2 | 1939980911 | 397/1 |
| N.g15_neutral_gray | 5.03e-4 | 33780 | 251/2 |
| N.g16_aces_like | 5.29e-4 | 15339258 | 251/2 |
| N.g17_reinhard | 2.38e-7 | 128 | 5736/1 |
| N.g18_fit128 | 8.01e-5 | 1699739 | 50/2 |
(L=leica_m10, N=nikon_z6_2; rgb only — ch3 excluded and exact)
vs docs/tasks/P3-08-result.md:
- "checks every sweep row bit for bit first, then runs every pixel fixture": false — both gates panic at load, no comparison executes.
- "test suite exposes this as pixel-oracle failures": false — it emits no pixel output at all.
- "structures/arithmetic source-order faithful": contradicted — 51/56 commit entries wrong, film_power ~1.2% off.
- "Alpha is copied in both paths" and "Cargo was not run; no parity claimed": both accurate (0 alpha diffs; the two JSON-shape bugs confirm the suite never ran).
