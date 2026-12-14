# P3-01v: independent verification of P3-01 — Verdict: **FAIL** (command (1) as specified does not build; (2), (3), DLL claim reproduce exactly)

## (1) cargo test --workspace --exclude lx-app -- --test-threads=1
Build FAILED: `error[E0583] file not found for module 'analysis'` / `'wheel'`; `could not compile lx-chroma (lib)` — lib.rs declares both, only colour.rs and rules.rs exist. Re-run with `--exclude lx-chroma` (exit 0, 203 s):
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   (lx-core, 0.00s)
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   (lx-dtbridge unit)
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out  (lx-dtbridge bridge.rs, 72.07s)
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   (lx-pipe unit)
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   (lx-pipe live.rs debug, 114.87s)
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   (lx-semantic unit)
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   (lx-semantic bridge.rs, 1.06s)
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   (engine_controls.rs, 14.32s)
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   (semantic.rs, 0.00s)
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   (4x Doc-tests)

## (2) cargo test -p lx-pipe --release --test live -- --nocapture
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 20.86s
nikon_d750 preview|export 1600 r=2 a=0.5 t=0.5 1600x1069 rgb_bit_diffs=0 alpha_bit_diffs=0 sha256=964690a4040c7177c08f54f1a3532f017cff1f037aaab5057d88da25ed521d71
leica_m10  preview|export 1600 r=2 a=0.5 t=0.5 1600x1066 rgb_bit_diffs=0 alpha_bit_diffs=0 sha256=8c415cf725e27acc916e3f0f727a45dfe072dd4e958fb3fdcfd0c6990d178d1e
nikon_d750 preview|export 1600 r=4 a=1.5 t=0 1600x1069 rgb_bit_diffs=0 alpha_bit_diffs=0 sha256=f983420707d6f8e1e6529bbbd4a5619d03233fba73477ffd9782909094e7790b
leica_m10  preview|export 1600 r=4 a=1.5 t=0 1600x1066 rgb_bit_diffs=0 alpha_bit_diffs=0 sha256=6bc02b4f4c2ac798278688e962f3f9aed32b99cba4edd1207d7aeddfc8da7f22
nikon_d750 preview|export 1600 r=0.8 a=0.25 t=2 1600x1069 rgb_bit_diffs=0 alpha_bit_diffs=0 sha256=364b08f16d851102a82ba139ef52fbca83194323ca81eed2045f9b642b1b8f1a
leica_m10  preview|export 1600 r=0.8 a=0.25 t=2 1600x1066 rgb_bit_diffs=0 alpha_bit_diffs=0 sha256=f50afb83908359385bafa56ad713dc3481d64cd58bcef6c0196f66e3c555c73d
nikon_d750 preview|export 1600 r=8 a=1 t=0.1 1600x1069 rgb_bit_diffs=0 alpha_bit_diffs=0 sha256=c029b7404d5bfb2ab39cce9b71788a7f4647212707259295fd043d5dc658f246
leica_m10  preview|export 1600 r=8 a=1 t=0.1 1600x1066 rgb_bit_diffs=0 alpha_bit_diffs=0 sha256=d08a6232bba481221955bd7d2003616daf797f75bfa91b4603e54d0f51a0ff41
nikon_d750 export full r=2 6032x4032 rgb_bit_diffs=0 alpha_bit_diffs=0 sha256=980562b3f51cf458e61666f6df0a2ec18059ec8443e0ce7250d49521282ad742
leica_m10  export full r=2 5976x3984 rgb_bit_diffs=0 alpha_bit_diffs=0 sha256=a6c8924f4abc36007c4f0a139e234e098029d3793605000cff5e8fc3f7b2db18
sentinel 800: both images differ on preview+export; unswap 800: both match stock
originals before==after: nikon f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665 26336302; leica 26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e 34209792
timing nikon_d750 export 1600 stock_p50=185.2ms swapped_p50=191.8ms n=5
timing leica_m10  export 1600 stock_p50=182.9ms swapped_p50=212.5ms n=5

## (3) ports/lx-op-sharpen cargo test --release
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out  (lib unit, 0.00s)
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out  (tests/oracle.rs fixture_cases_match_darktable, 1.97s)
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out  (doc-tests)

## DLL size check
Actual dtbridge.dll 54070 bytes; dll-manifest.txt line 5 `shim bin/dtbridge.dll 54070`; line 359 `# total_bytes=341986559`. MATCH.

## Mismatches vs P3-01-result.md
1. (1) cannot pass as specified: lx-chroma E0583. The result doc never mentions lx-chroma; its "all passed" holds only for the other five crates.
2. Hashes: all 10 sha256 values byte-identical; all 12 rows zero rgb and alpha diffs. No mismatch.
3. Timings within 20% (nikon stock +1.9%, nikon swapped -4.7%, leica stock -7.9%, leica swapped -10.6%), but the claimed swap penalty does not reproduce: doc +10.8% / +19.6% vs observed +3.6% / +16.2%.
4. Live 20.86 s vs 21.9 s (5%); dtbridge 12 vs 1+11, lx-pipe 4 vs 3+1: no mismatch. Sharpen doc cites "7 passed" only; oracle.rs `fixture_cases_match_darktable` (1 test) unmentioned.
