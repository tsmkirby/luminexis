# P8-62 — default-pipe CPU modules against darktable 5.6.2

Seven alternating pairs per verified row, with 32 workers configured and gate, processor and fault evidence in the row logs.
Times are min / median / max in ms. Verdicts use the paired median interval. The proof ceiling is 1e-5.
Each verified pair matched the anchor hash over the captured regions, parameters, input and reference output.
Color Input is compared after both Lab outputs are converted to linear Rec.2020. Four-lane proofs compare RGB.

| Module | Camera | Route | Input → output region (x,y,w,h@scale) | darktable | LUMINEXIS | Verdict | Max linear error |
| --- | --- | --- | --- | ---: | ---: | --- | ---: |
| rawprepare | d750 | 1080p Fit | 0,0,6032,4032@1 → 0,0,6032,4032@1 | 3.170 / 3.358 / 3.867 | 2.568 / 2.867 / 3.056 | LUMINEXIS ahead, 95% paired median interval 0.716 to 0.906 | 0 |
| rawprepare | d750 | Full export | 0,0,6032,4032@1 → 0,0,6032,4032@1 | 3.126 / 3.701 / 4.015 | 2.513 / 2.905 / 3.192 | LUMINEXIS ahead, 95% paired median interval 0.679 to 0.951 | 0 |
| rawprepare | xt5 | 1080p Fit | 0,0,7872,5196@1 → 0,0,7728,5152@1 | 5.812 / 6.460 / 6.778 | 4.723 / 4.958 / 5.811 | LUMINEXIS ahead, 95% paired median interval 0.722 to 0.909 | 0 |
| rawprepare | xt5 | Full export | 0,0,7872,5196@1 → 0,0,7728,5152@1 | 5.745 / 6.059 / 7.035 | 4.476 / 4.693 / 5.606 | LUMINEXIS ahead, 95% paired median interval 0.667 to 0.913 | 0 |
| temperature | d750 | 1080p Fit | 0,0,6032,4032@1 → 0,0,6032,4032@1 | 3.482 / 3.626 / 4.243 | 2.450 / 2.590 / 3.024 | LUMINEXIS ahead, 95% paired median interval 0.577 to 0.865 | 0 |
| temperature | d750 | Full export | 0,0,6032,4032@1 → 0,0,6032,4032@1 | 3.162 / 3.360 / 4.048 | 2.314 / 2.579 / 2.680 | LUMINEXIS ahead, 95% paired median interval 0.572 to 0.808 | 0 |
| temperature | xt5 | 1080p Fit | 0,0,7728,5152@1 → 0,0,7728,5152@1 | 5.935 / 6.259 / 6.862 | 6.018 / 6.756 / 6.931 | ranges overlap, 95% paired median interval 0.949 to 1.165 | 0 |
| temperature | xt5 | Full export | 0,0,7728,5152@1 → 0,0,7728,5152@1 | 5.753 / 6.084 / 6.949 | 5.646 / 6.306 / 7.181 | ranges overlap, 95% paired median interval 0.813 to 1.151 | 0 |
| highlights | d750 | 1080p Fit | 0,0,6032,4032@1 → 0,0,6032,4029@1 | 15.480 / 17.856 / 19.748 | 22.329 / 23.234 / 26.375 | LUMINEXIS behind, 95% paired median interval 1.204 to 1.475 | 1.19e-07 |
| highlights | d750 | Full export | 0,0,6032,4032@1 → 0,0,6032,4032@1 | 16.319 / 17.570 / 18.225 | 22.399 / 23.979 / 25.479 | LUMINEXIS behind, 95% paired median interval 1.254 to 1.561 | 1.19e-07 |
| highlights | xt5 | 1080p Fit | 0,0,7728,5152@1 → 0,0,7728,5149@1 | 16.489 / 17.647 / 19.983 | 15.529 / 16.675 / 17.792 | ranges overlap, 95% paired median interval 0.827 to 1.038 | 0 |
| highlights | xt5 | Full export | 0,0,7728,5152@1 → 0,0,7728,5152@1 | 17.910 / 20.156 / 21.034 | 15.710 / 16.394 / 18.105 | LUMINEXIS ahead, 95% paired median interval 0.759 to 0.915 | 0 |
| highlights-reuse | d750 | 1080p Fit | 0,0,6032,4032@1 → 0,0,6032,4029@1 | 4.521 / 4.782 / 5.205 | 4.453 / 4.745 / 5.074 | ranges overlap, 95% paired median interval 0.912 to 1.061 | 1.19e-07 |
| highlights-reuse | xt5 | 1080p Fit | 0,0,7728,5152@1 → 0,0,7728,5149@1 | 6.091 / 6.154 / 6.857 | 5.642 / 6.333 / 6.536 | ranges overlap, 95% paired median interval 0.823 to 1.069 | 0 |
| exposure | d750 | 1080p Fit | 0,0,1169,781@0.1938 → 0,0,1169,781@0.1938 | 0.267 / 0.354 / 0.595 | 0.144 / 0.176 / 0.432 | LUMINEXIS ahead, 95% paired median interval 0.392 to 0.773 | 0 |
| exposure | d750 | Full export | 0,0,6032,4032@1 → 0,0,6032,4032@1 | 14.607 / 14.795 / 15.449 | 15.243 / 15.437 / 16.226 | ranges overlap, 95% paired median interval 0.999 to 1.062 | 0 |
| exposure-active | d750 | 1080p Fit | 0,0,1169,781@0.1938 → 0,0,1169,781@0.1938 | 0.262 / 0.332 / 0.369 | 0.134 / 0.202 / 0.371 | ranges overlap, 95% paired median interval 0.394 to 1.355 | 0 |
| exposure-active | d750 | Full export | 0,0,6032,4032@1 → 0,0,6032,4032@1 | 14.742 / 15.011 / 15.242 | 15.320 / 15.613 / 15.910 | LUMINEXIS behind, 95% paired median interval 1.030 to 1.049 | 0 |
| colorin | d750 | 1080p Fit | 0,0,1169,781@0.1938 → 0,0,1169,781@0.1938 | 1.469 / 2.054 / 2.348 | 0.276 / 0.491 / 0.795 | LUMINEXIS ahead, 95% paired median interval 0.117 to 0.500 | 0 |
| colorin | d750 | Full export | 0,0,6032,4032@1 → 0,0,6032,4032@1 | 32.092 / 35.712 / 42.345 | 18.132 / 18.697 / 19.392 | LUMINEXIS ahead, 95% paired median interval 0.428 to 0.604 | 0 |
| channelmixerrgb | d750 | 1080p Fit | 0,0,1169,781@0.1938 → 0,0,1169,781@0.1938 | 2.718 / 2.869 / 3.343 | 0.738 / 0.896 / 1.061 | LUMINEXIS ahead, 95% paired median interval 0.268 to 0.359 | 0 |
| channelmixerrgb | d750 | Full export | 0,0,6032,4032@1 → 0,0,6032,4032@1 | 64.353 / 65.491 / 75.729 | 18.901 / 19.568 / 20.285 | LUMINEXIS ahead, 95% paired median interval 0.258 to 0.310 | 0 |
| colorbalancergb | d750 | 1080p Fit | 0,0,1169,781@0.1938 → 0,0,1169,781@0.1938 | 17.899 / 19.961 / 20.522 | 5.107 / 5.578 / 6.388 | LUMINEXIS ahead, 95% paired median interval 0.249 to 0.320 | 0 |
| colorbalancergb | d750 | Full export | 0,0,6032,4032@1 → 0,0,6032,4032@1 | 468.247 / 480.785 / 514.616 | 111.001 / 113.764 / 117.820 | LUMINEXIS ahead, 95% paired median interval 0.221 to 0.251 | 7.3e-07 |
| sigmoid | d750 | 1080p Fit | 0,0,1169,781@0.1938 → 0,0,1169,781@0.1938 | 3.593 / 3.940 / 4.332 | 1.134 / 1.374 / 1.684 | LUMINEXIS ahead, 95% paired median interval 0.311 to 0.433 | 0 |
| sigmoid | d750 | Full export | 0,0,6032,4032@1 → 0,0,6032,4032@1 | 79.957 / 83.180 / 86.539 | 22.312 / 22.528 / 23.165 | LUMINEXIS ahead, 95% paired median interval 0.259 to 0.284 | 0 |
| colorout | d750 | 1080p Fit | 0,0,1169,781@0.1938 → 0,0,1169,781@0.1938 | 0.383 / 0.399 / 0.468 | 0.177 / 0.371 / 0.758 | ranges overlap, 95% paired median interval 0.426 to 1.619 | 0 |
| colorout | d750 | Full export | 0,0,6032,4032@1 → 0,0,6032,4032@1 | 12.414 / 12.520 / 13.588 | 12.904 / 13.300 / 13.631 | ranges overlap, 95% paired median interval 0.950 to 1.089 | 0 |
| finalscale | d750 | 1080p Fit | — | — | — | Blocked (1) | — |
| finalscale | d750 | 50% export | 0,0,6032,4032@1 → 0,0,3016,2016@0.5 | 20.275 / 22.393 / 27.496 | 17.015 / 18.594 / 20.792 | LUMINEXIS ahead, 95% paired median interval 0.661 to 0.919 | 0 |
| finalscale | xt5 | 1080p Fit | — | — | — | Blocked (1) | — |
| finalscale | xt5 | 50% export | 0,0,7728,5152@1 → 0,0,3864,2576@0.5 | 35.130 / 37.540 / 44.992 | 28.159 / 29.314 / 31.853 | LUMINEXIS ahead, 95% paired median interval 0.706 to 0.888 | 0 |

## Blockers

1. native Fit scales at demosaic and skips finalscale

## Opposed highlights

Fit has compute and reuse rows. The FULL oracle primes a different clip key for compute and the same key for reuse.
Both engines compute on export. The shipped module only saves chrominance on FULL pipes. The driver checks its native cache key before and after timing.
The shipped miss-only diagnostic checks the oracle warmup and a separate post-timing call. The oracle restores its descriptor and chroma before timing.

## Verification and speed gaps

30 verified rows out of 32. Original and snapshot SHA-256 checks are logged per attempted row.
`python bench/p859/run.py build-cpu-modules` builds the offline release drivers. `python bench/p859/run.py cpu-modules` runs or replays the table.
Records and logs are in `D:/Dev-temp/luminexis/P8-62`. `P859_HOME_DIR` overrides the output root.
210 pairs, 0 fault retries. The mixer changed all 12,288 RGB samples in the checked export crop. The balance replay uses contrast 0.035 and saturation 0.015.
Native highlights retains the stock route's 1-part Fit and 8-part export reduction order within the 32-worker pool.
Cold D750 highlights trailed at Fit (17.856 to 23.234 ms) and export (17.570 to 23.979 ms). Extra mask staging and reduction are the likely contributors. Warm Fit intervals overlapped.
Active exposure trailed on D750 export (15.011 to 15.613 ms). The 1,024-pixel strip dispatch is a likely contributor for this bandwidth-heavy pass.
`cargo rustc --offline --locked --release --lib -p <crate> -- --emit=asm=<path> -C codegen-units=1` emitted five crates. All eight AVX2 kernels had 0 direct `__mm256_` calls and 0 direct `core::` calls. Runtime math calls remain.
The first assembly job was stopped after ten minutes queued behind the benchmark gate. The retry completed after the timings. Final target size 1.095 GiB.

## After the fix

The table above was measured before the opposed highlights were changed (`ports/lx-op-highlights/src/opposed.rs`):

- The clipping mask was collected in one list and copied on one thread. The workers now write it directly.
- Sixteen values are tested against the clipping level at once. Blocks, and coarse rows, with nothing near it are skipped.

Same method, medians in ms, same maximum error (1.19e-7 on the D750, 0 on the X-T5):

| Highlights | darktable | Before | Now |
|---|---:|---:|---:|
| D750, 1080p Fit | 17.3 | 23.2 | 12.8 |
| D750, full export | 16.8 | 24.0 | 14.8 |
| X-T5, 1080p Fit | 17.4 | 16.7 | 8.9 |
| X-T5, full export | 17.7 | 16.4 | 9.6 |
| D750, chrominance reused | 4.8 | 4.7 | 3.7 |
| X-T5, chrominance reused | 6.1 | 6.3 | 6.3 (level) |

Streaming stores were tried for the full-size exposure (15.0 against 15.6 ms). They gave nothing and were taken out.

Whole CPU actions on the new code, all nine pairs verified (first Fit at 1080p and 4K, full export; D750, D850, X-T5): LUMINEXIS is
faster in each. Full export 849 → 281, 1,609 → 495 and 1,452 → 532 ms.
Suites: highlights port 33 passed, `lx-pipe` 173, `lx-app` 191. The one FAILED line in `lx-app` is the deliberate crash of the crash-report test.
