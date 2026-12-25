# P8-45 independent verification

Final is the combined Round 6, signed-zero fix and Opus build. Base is the read-only 7b6b266 checkout. The Opus performance figures are prior claims. All timings here use the quiet-machine gate.

## A. Correctness

### Step ledger

- final-lx-pipe-build, attempt 1. Exit 0 (0x00000000). 28.07 s.  Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-build-1.log.

- final-lx-pipe-default-lib-lx_pipe, attempt 1. Exit 0 (0x00000000). 1.56 s. test result: ok. 43 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 1.03s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-lib-lx_pipe-1.log.

- final-lx-pipe-default-test-four_bayer, attempt 1. Exit 0 (0x00000000). 0.98 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.59s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-four_bayer-1.log.

- final-lx-pipe-default-test-defringe_twin, attempt 1. Exit 0 (0x00000000). 1.02 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.57s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-defringe_twin-1.log.

- final-lx-pipe-default-test-color_mask_blend_twin, attempt 1. Exit 0 (0x00000000). 1.94 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.49s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-color_mask_blend_twin-1.log.

- final-lx-pipe-default-test-stock_cache, attempt 1. Exit 0 (0x00000000). 1.48 s. test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.10s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-stock_cache-1.log.

- final-lx-pipe-default-test-presence_twin, attempt 1. Exit 0 (0x00000000). 1.13 s. test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.66s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-presence_twin-1.log.

- final-lx-pipe-default-test-local_contrast_twin, attempt 1. Exit 0 (0x00000000). 1.50 s. test result: ok. 3 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 0.99s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-local_contrast_twin-1.log.

- final-lx-pipe-default-test-gpu_stage_cache, attempt 1. Exit 0 (0x00000000). 3.71 s. test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.15s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-gpu_stage_cache-1.log.

- final-lx-pipe-default-test-rotatepixels_twin, attempt 1. Exit 0 (0x00000000). 2.46 s. test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.93s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-rotatepixels_twin-1.log.

- final-lx-pipe-default-test-soft_proof_preview, attempt 1. Exit 0 (0x00000000). 1.68 s. test result: ok. 2 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 1.19s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-soft_proof_preview-1.log.

- final-lx-pipe-default-test-bayer_twin, attempt 1. Exit 0 (0x00000000). 3.19 s. test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.69s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-bayer_twin-1.log.

- final-lx-pipe-default-test-native_mask_layers, attempt 1. Exit 0 (0x00000000). 2.41 s. test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.90s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-native_mask_layers-1.log.

- final-lx-pipe-default-test-toneequal_twin, attempt 1. Exit 0 (0x00000000). 1.83 s. test result: ok. 2 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 1.34s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-toneequal_twin-1.log.

- final-lx-pipe-default-test-shadhi_twin, attempt 1. Exit 0 (0x00000000). 1.32 s. test result: ok. 3 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 0.80s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-shadhi_twin-1.log.

- final-lx-pipe-default-test-live, attempt 1. Exit 0 (0x00000000). 27.35 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 20.65s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 27.06s test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 27.14s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-live-1.log.

- final-lx-pipe-default-test-grade_graph, attempt 1. Exit 0 (0x00000000). 0.42 s. test result: ok. 0 passed; 0 failed; 3 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-grade_graph-1.log.

- final-lx-pipe-default-test-pre_colour_cache, attempt 1. Exit 0 (0x00000000). 6.49 s. test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 6.12s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-pre_colour_cache-1.log.

- final-lx-pipe-default-test-lens_twin, attempt 1. Exit 0 (0x00000000). 1.63 s. test result: ok. 3 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 1.06s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-lens_twin-1.log.

- final-lx-pipe-default-test-grade_twin, attempt 1. Exit 0 (0x00000000). 0.40 s. test result: ok. 1 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-grade_twin-1.log.

- final-lx-pipe-default-test-rawspeed_inputs, attempt 1. Exit 0 (0x00000000). 20.10 s. test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 19.86s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-rawspeed_inputs-1.log.

- final-lx-pipe-default-test-gpu_resized_export, attempt 1. Exit 0 (0x00000000). 38.67 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 38.06s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-gpu_resized_export-1.log.

- final-lx-pipe-default-test-xtrans_twin, attempt 1. Exit 0 (0x00000000). 3.75 s. test result: ok. 5 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 3.20s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-xtrans_twin-1.log.

- final-lx-pipe-default-test-denoiseprofile_twin, attempt 1. Exit 0 (0x00000000). 1.71 s. test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.20s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-denoiseprofile_twin-1.log.

- final-lx-pipe-default-test-p839_xtrans_bands, attempt 1. Exit 0 (0x00000000). 9.98 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 9.42s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-p839_xtrans_bands-1.log.

- final-lx-pipe-default-test-sharpening_twin, attempt 1. Exit 0 (0x00000000). 1.93 s. test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.41s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-sharpening_twin-1.log.

- final-lx-pipe-default-test-gpu_route_parity, attempt 1. Exit 0 (0x00000000). 79.48 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 78.91s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-gpu_route_parity-1.log.

- final-lx-pipe-default-test-highlights_modes_twin, attempt 1. Exit 0 (0x00000000). 4.19 s. test result: ok. 5 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 3.70s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-highlights_modes_twin-1.log.

- final-lx-pipe-default-test-filmic_twin, attempt 1. Exit 0 (0x00000000). 26.05 s. test result: ok. 3 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 25.53s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-filmic_twin-1.log.

- final-lx-pipe-default-test-geometry_twin, attempt 1. Exit 0 (0x00000000). 2.58 s. test result: ok. 13 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 2.07s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-geometry_twin-1.log.

- final-lx-pipe-default-test-export_strips, attempt 1. Exit 0 (0x00000000). 16.56 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 16.17s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-export_strips-1.log.

- final-lx-pipe-default-test-lens_bridge, attempt 1. Exit 0 (0x00000000). 0.40 s. test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-lens_bridge-1.log.

- final-lx-pipe-default-test-cr3_p807, attempt 1. Exit 101 (0x00000065). 0.95 s. test r6_mark_iii_raw_loads_and_fit_renders ... FAILED test r6_mark_iii_craw_loads_and_fit_renders ... FAILED test powershot_v1_craw_loads_and_fit_renders ... FAILED test other_corpus_cr3_fit_matches_darktable ... FAILED test result: FAILED. 0 passed; 4 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.54s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-cr3_p807-1.log.

- final-lx-pipe-default-test-cr3_p807, attempt 2. Exit 101 (0x00000065). 0.68 s. test r6_mark_iii_raw_loads_and_fit_renders ... FAILED test r6_mark_iii_craw_loads_and_fit_renders ... FAILED test other_corpus_cr3_fit_matches_darktable ... FAILED test powershot_v1_craw_loads_and_fit_renders ... FAILED test result: FAILED. 0 passed; 4 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.53s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-cr3_p807-2.log.

- final-lx-pipe-default-test-wb_presets, attempt 1. Exit 0 (0x00000000). 10.29 s. test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 9.73s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-wb_presets-1.log.

- final-lx-pipe-default-test-gpu_twin, attempt 1. Exit 0 (0x00000000). 49.37 s. test result: ok. 18 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 48.79s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-default-test-gpu_twin-1.log.

- final-lx-pipe-doc, attempt 1. Exit 0 (0x00000000). 0.90 s. test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-pipe-doc-1.log.

- final-lx-app-build, attempt 1. Exit 0 (0x00000000). 124.27 s.  Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-build-1.log.

- final-lx-app-native-bin-lx-app, attempt 1. Exit 0 (0x00000000). 0.18 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-bin-lx-app-1.log.

- final-lx-app-native-test-ai_denoise, attempt 1. Exit 0 (0x00000000). 0.37 s. test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-ai_denoise-1.log.

- final-lx-app-native-test-pointer, attempt 1. Exit 0 (0x00000000). 2.86 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.24s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.36s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-pointer-1.log.

- final-lx-app-native-test-strips, attempt 1. Exit 0 (0x00000000). 4.08 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.45s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.57s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-strips-1.log.

- final-lx-app-native-test-fit_drag_cache, attempt 1. Exit 0 (0x00000000). 3.31 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.68s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.79s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-fit_drag_cache-1.log.

- final-lx-app-native-test-mixer_auto_release, attempt 1. Exit 0 (0x00000000). 2.44 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.87s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-mixer_auto_release-1.log.

- final-lx-app-native-test-robustness, attempt 1. Exit 0 (0x00000000). 2.25 s. test panic_writes_a_local_crash_report ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 5 filtered out; finished in 0.03s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 1.61s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 1.65s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 1.64s test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.74s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-robustness-1.log.

- final-lx-app-native-test-harmony_chip_hover, attempt 1. Exit 0 (0x00000000). 3.97 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.31s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.45s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-harmony_chip_hover-1.log.

- final-lx-app-native-test-p811_trial, attempt 1. Exit 0 (0x00000000). 3.13 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out; finished in 2.33s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out; finished in 2.33s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out; finished in 2.46s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out; finished in 2.46s test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.60s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-p811_trial-1.log.

- final-lx-app-native-test-screenshot, attempt 1. Exit 0 (0x00000000). 2.15 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.55s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.67s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-screenshot-1.log.

- final-lx-app-native-test-zoom, attempt 1. Exit 0 (0x00000000). 6.03 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.36s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.56s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-zoom-1.log.

- final-lx-app-native-test-solved_advice, attempt 1. Exit 0 (0x00000000). 0.48 s. test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-solved_advice-1.log.

- final-lx-app-native-test-strength, attempt 1. Exit 0 (0x00000000). 2.34 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.74s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.84s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-strength-1.log.

- final-lx-app-native-test-photo, attempt 1. Exit 0 (0x00000000). 2.87 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.22s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.34s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-photo-1.log.

- final-lx-app-native-test-basic, attempt 1. Exit 0 (0x00000000). 6.82 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 6.19s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 6.32s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-basic-1.log.

- final-lx-app-native-test-colour_touch, attempt 1. Exit 0 (0x00000000). 4.02 s. LATENCY colour-touch drag n=8 p50=86.0 p95=90.1 (debug) test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.44s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.54s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-colour_touch-1.log.

- final-lx-app-native-test-gpu_rotated, attempt 1. Exit 0 (0x00000000). 4.09 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.52s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.64s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-gpu_rotated-1.log.

- final-lx-app-native-test-export_workflow, attempt 1. Exit 0 (0x00000000). 5.18 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.45s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.67s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-export_workflow-1.log.

- final-lx-app-native-test-xtrans_fit, attempt 1. Exit 0 (0x00000000). 0.42 s. test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-xtrans_fit-1.log.

- final-lx-app-native-test-edit_sync_helpers, attempt 1. Exit 0 (0x00000000). 0.20 s. test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-edit_sync_helpers-1.log.

- final-lx-app-native-test-loupe, attempt 1. Exit 0 (0x00000000). 2.32 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.66s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.79s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-loupe-1.log.

- final-lx-app-native-test-masks_fit_gpu, attempt 1. Exit 0 (0x00000000). 2.51 s. Exposure 20 samples, median 4.665ms, p95 7.0866ms, max 7.1746ms Brush 20 samples, median 6.8988ms, p95 8.5174ms, max 9.8129ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.90s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-masks_fit_gpu-1.log.

- final-lx-app-native-test-v2_shell, attempt 1. Exit 0 (0x00000000). 6.72 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out; finished in 6.10s test result: ok. 1 passed; 0 failed; 8 ignored; 0 measured; 0 filtered out; finished in 6.22s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-v2_shell-1.log.

- final-lx-app-native-test-first_test_build, attempt 1. Exit 0 (0x00000000). 2.34 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.58s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.61s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.67s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.82s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-first_test_build-1.log.

- final-lx-app-native-test-menu_bar, attempt 1. Exit 0 (0x00000000). 3.53 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.85s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.02s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-menu_bar-1.log.

- final-lx-app-native-test-masks_native_controls, attempt 1. Exit 0 (0x00000000). 5.88 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 5.18s test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.28s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-masks_native_controls-1.log.

- final-lx-app-native-test-panels, attempt 1. Exit 0 (0x00000000). 7.44 s. drag software presentation: median 2.55 ms, p95 2.77 ms, max 3.12 ms (20 frames) test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.55s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.85s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.17s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 6.94s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-panels-1.log.

- final-lx-app-native-test-rendering, attempt 1. Exit 0 (0x00000000). 7.12 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 6.53s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 6.63s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-rendering-1.log.

- final-lx-app-native-test-no_darktable_import, attempt 1. Exit 0 (0x00000000). 0.22 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-no_darktable_import-1.log.

- final-lx-app-native-test-crop_geometry, attempt 1. Exit 0 (0x00000000). 4.87 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.26s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-crop_geometry-1.log.

- final-lx-app-native-test-presence, attempt 1. Exit 0 (0x00000000). 33.45 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.34s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 4.62s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 32.79s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 32.93s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-presence-1.log.

- final-lx-app-native-test-loupe_gpu, attempt 1. Exit 0 (0x00000000). 2.84 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.16s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.34s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-loupe_gpu-1.log.

- final-lx-app-native-test-edit_history, attempt 1. Exit 0 (0x00000000). 4.75 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.38s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.48s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.92s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.23s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-edit_history-1.log.

- final-lx-app-native-test-color_workspace, attempt 1. Exit 0 (0x00000000). 5.84 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.14s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.35s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-color_workspace-1.log.

- final-lx-app-native-test-headless_shutdown, attempt 1. Exit 0 (0x00000000). 1.72 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.07s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.21s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-headless_shutdown-1.log.

- final-lx-app-native-test-import_window, attempt 1. Exit 0 (0x00000000). 7.86 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 1.21s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 7.24s test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 7.34s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-import_window-1.log.

- final-lx-app-native-test-gpu_hybrid, attempt 1. Exit 0 (0x00000000). 2.08 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.49s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.60s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-gpu_hybrid-1.log.

- final-lx-app-native-test-p842_auto_wb, attempt 1. Exit 0 (0x00000000). 1.62 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.31s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-p842_auto_wb-1.log.

- final-lx-app-native-test-p842_auto_wb_shots, attempt 1. Exit 101 (0x00000065). 2.07 s. test auto_wb_changes_the_picture_and_writes_shots ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.38s test auto_wb_changes_the_picture_and_writes_shots ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.53s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-p842_auto_wb_shots-1.log.

- final-lx-app-native-test-p842_auto_wb_shots, attempt 2. Exit 101 (0x00000065). 1.61 s. test auto_wb_changes_the_picture_and_writes_shots ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.28s test auto_wb_changes_the_picture_and_writes_shots ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.42s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-p842_auto_wb_shots-2.log.

- final-lx-app-native-test-masks_ai, attempt 1. Exit 0 (0x00000000). 10.84 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.16s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 8.92s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 10.33s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-masks_ai-1.log.

- final-lx-app-native-test-advice_startup, attempt 1. Exit 0 (0x00000000). 3.67 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.04s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.16s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-advice_startup-1.log.

- final-lx-app-native-test-device_loss_paint, attempt 1. Exit 0 (0x00000000). 12.91 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.32s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.87s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.51s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.95s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.36s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.52s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.32s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.28s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 12.06s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.32s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.99s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.09s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 4.93s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 12.32s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 12.39s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-device_loss_paint-1.log.

- final-lx-app-native-test-workspace_tabs, attempt 1. Exit 101 (0x00000065). 2.00 s. test workspace_tabs_keep_identical_geometry ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.38s test workspace_tabs_keep_identical_geometry ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.50s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-workspace_tabs-1.log.

- final-lx-app-native-test-workspace_tabs, attempt 2. Exit 101 (0x00000065). 1.66 s. test workspace_tabs_keep_identical_geometry ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.33s test workspace_tabs_keep_identical_geometry ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.46s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-workspace_tabs-2.log.

- final-lx-app-native-test-wb_presets_ui, attempt 1. Exit 0 (0x00000000). 21.65 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 21.09s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-wb_presets_ui-1.log.

- final-lx-app-native-test-print_workspace, attempt 1. Exit 0 (0x00000000). 1.98 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.20s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 1.33s test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.48s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-print_workspace-1.log.

- final-lx-app-native-test-library, attempt 1. Exit 0 (0x00000000). 6.59 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out; finished in 5.98s test result: ok. 3 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 6.10s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-library-1.log.

- final-lx-app-native-test-edit_sync, attempt 1. Exit 0 (0x00000000). 4.25 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 2.32s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 2.31s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 2.39s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 2.54s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 1.19s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 3.64s test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.75s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-edit_sync-1.log.

- final-lx-app-native-test-mask_groups, attempt 1. Exit 0 (0x00000000). 4.19 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.76s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.99s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.56s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.69s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-mask_groups-1.log.

- final-lx-app-native-test-defringe_panel, attempt 1. Exit 0 (0x00000000). 2.81 s. Defringe Fit (1024, 640) callback to offscreen paint p50/p95/max 37.50/38.71/69.44 ms (n=20) test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.30s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-defringe_panel-1.log.

- final-lx-app-native-test-slideshow_workspace, attempt 1. Exit 0 (0x00000000). 3.20 s. 1920x1080 crossfade n=145: median 0.265 ms p95 0.500 ms p99 0.667 ms max 0.812 ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.47s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.68s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-slideshow_workspace-1.log.

- final-lx-app-native-test-sharpening_panel, attempt 1. Exit 0 (0x00000000). 5.81 s. Sharpening Fit input to completed offscreen frame min/p50/p95/max 2.89/4.36/5.49/6.64 ms (n=20) test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.40s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.89s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.52s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.31s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-sharpening_panel-1.log.

- final-lx-app-native-test-p842_auto_wb_round2, attempt 1. Exit 0 (0x00000000). 10.10 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 2.92s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 3.47s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 3.93s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 4.05s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 4.05s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 4.31s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 4.94s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 3.17s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 1.68s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 2.08s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 1.96s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 9.53s test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 9.60s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-p842_auto_wb_round2-1.log.

- final-lx-app-native-test-masks_panel, attempt 1. Exit 0 (0x00000000). 3.78 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.26s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-test-masks_panel-1.log.

- final-lx-app-native-lib-lx_app, attempt 1. Exit 0 (0x00000000). 80.25 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 0.38s 500 steps: UI enqueue p95 7.2µs, background acknowledgement p95 1.8773ms, reopen p95 13.0872ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 0.70s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 1.49s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 2.89s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 79.45s test result: ok. 86 passed; 0 failed; 6 ignored; 0 measured; 0 filtered out; finished in 79.66s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-lib-lx_app-1.log.

- final-lx-app-native-vulkan-bin-lx-app, attempt 1. Exit 0 (0x00000000). 0.13 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-bin-lx-app-1.log.

- final-lx-app-native-vulkan-test-ai_denoise, attempt 1. Exit 0 (0x00000000). 0.21 s. test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-ai_denoise-1.log.

- final-lx-app-native-vulkan-test-pointer, attempt 1. Exit 0 (0x00000000). 3.05 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.73s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.85s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-pointer-1.log.

- final-lx-app-native-vulkan-test-strips, attempt 1. Exit 0 (0x00000000). 3.02 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.69s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.82s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-strips-1.log.

- final-lx-app-native-vulkan-test-fit_drag_cache, attempt 1. Exit 0 (0x00000000). 3.03 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.71s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.82s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-fit_drag_cache-1.log.

- final-lx-app-native-vulkan-test-mixer_auto_release, attempt 1. Exit 0 (0x00000000). 4.47 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.20s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-mixer_auto_release-1.log.

- final-lx-app-native-vulkan-test-robustness, attempt 1. Exit 0 (0x00000000). 3.40 s. test panic_writes_a_local_crash_report ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 5 filtered out; finished in 0.03s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 3.02s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 3.07s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 3.10s test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.19s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-robustness-1.log.

- final-lx-app-native-vulkan-test-harmony_chip_hover, attempt 1. Exit 0 (0x00000000). 3.58 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.22s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.38s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-harmony_chip_hover-1.log.

- final-lx-app-native-vulkan-test-p811_trial, attempt 1. Exit 0 (0x00000000). 4.09 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out; finished in 3.79s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out; finished in 3.79s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out; finished in 3.79s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out; finished in 3.79s test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.89s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-p811_trial-1.log.

- final-lx-app-native-vulkan-test-screenshot, attempt 1. Exit 0 (0x00000000). 2.82 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.52s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.63s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-screenshot-1.log.

- final-lx-app-native-vulkan-test-zoom, attempt 1. Exit 0 (0x00000000). 4.28 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.75s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.08s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-zoom-1.log.

- final-lx-app-native-vulkan-test-solved_advice, attempt 1. Exit 0 (0x00000000). 0.19 s. test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-solved_advice-1.log.

- final-lx-app-native-vulkan-test-strength, attempt 1. Exit 0 (0x00000000). 3.12 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.81s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.92s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-strength-1.log.

- final-lx-app-native-vulkan-test-photo, attempt 1. Exit 0 (0x00000000). 3.39 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.06s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.19s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-photo-1.log.

- final-lx-app-native-vulkan-test-basic, attempt 1. Exit 0 (0x00000000). 5.70 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.37s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.51s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-basic-1.log.

- final-lx-app-native-vulkan-test-colour_touch, attempt 1. Exit 0 (0x00000000). 3.09 s. LATENCY colour-touch drag n=8 p50=20.4 p95=23.7 (debug) test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.76s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.88s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-colour_touch-1.log.

- final-lx-app-native-vulkan-test-gpu_rotated, attempt 1. Exit 0 (0x00000000). 3.72 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.40s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.52s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-gpu_rotated-1.log.

- final-lx-app-native-vulkan-test-export_workflow, attempt 1. Exit 0 (0x00000000). 3.25 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.86s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.05s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-export_workflow-1.log.

- final-lx-app-native-vulkan-test-xtrans_fit, attempt 1. Exit 0 (0x00000000). 0.19 s. test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-xtrans_fit-1.log.

- final-lx-app-native-vulkan-test-edit_sync_helpers, attempt 1. Exit 0 (0x00000000). 0.14 s. test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-edit_sync_helpers-1.log.

- final-lx-app-native-vulkan-test-loupe, attempt 1. Exit 0 (0x00000000). 2.79 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.48s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.60s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-loupe-1.log.

- final-lx-app-native-vulkan-test-masks_fit_gpu, attempt 1. Exit 0 (0x00000000). 2.93 s. Exposure 20 samples, median 5.2036ms, p95 7.0947ms, max 7.932ms Brush 20 samples, median 7.6096ms, p95 8.8895ms, max 9.4792ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.59s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-masks_fit_gpu-1.log.

- final-lx-app-native-vulkan-test-v2_shell, attempt 1. Exit 0 (0x00000000). 6.50 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out; finished in 6.14s test result: ok. 1 passed; 0 failed; 8 ignored; 0 measured; 0 filtered out; finished in 6.28s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-v2_shell-1.log.

- final-lx-app-native-vulkan-test-first_test_build, attempt 1. Exit 0 (0x00000000). 3.47 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.10s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.14s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.17s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.26s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-first_test_build-1.log.

- final-lx-app-native-vulkan-test-menu_bar, attempt 1. Exit 0 (0x00000000). 2.90 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.54s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.70s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-menu_bar-1.log.

- final-lx-app-native-vulkan-test-masks_native_controls, attempt 1. Exit 0 (0x00000000). 5.10 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 4.11s test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.81s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-masks_native_controls-1.log.

- final-lx-app-native-vulkan-test-panels, attempt 1. Exit 0 (0x00000000). 8.38 s. drag software presentation: median 2.74 ms, p95 3.33 ms, max 3.35 ms (20 frames) test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.69s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.06s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.06s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 8.18s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-panels-1.log.

- final-lx-app-native-vulkan-test-rendering, attempt 1. Exit 0 (0x00000000). 8.19 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 7.89s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 8.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-rendering-1.log.

- final-lx-app-native-vulkan-test-no_darktable_import, attempt 1. Exit 0 (0x00000000). 0.17 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-no_darktable_import-1.log.

- final-lx-app-native-vulkan-test-crop_geometry, attempt 1. Exit 0 (0x00000000). 2.93 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.66s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-crop_geometry-1.log.

- final-lx-app-native-vulkan-test-presence, attempt 1. Exit 0 (0x00000000). 29.75 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.06s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 4.62s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 29.41s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 29.56s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-presence-1.log.

- final-lx-app-native-vulkan-test-loupe_gpu, attempt 1. Exit 0 (0x00000000). 2.87 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.48s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.67s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-loupe_gpu-1.log.

- final-lx-app-native-vulkan-test-edit_history, attempt 1. Exit 0 (0x00000000). 7.18 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.41s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.23s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.86s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 6.97s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-edit_history-1.log.

- final-lx-app-native-vulkan-test-color_workspace, attempt 1. Exit 0 (0x00000000). 4.28 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.87s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.07s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-color_workspace-1.log.

- final-lx-app-native-vulkan-test-headless_shutdown, attempt 1. Exit 0 (0x00000000). 2.72 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.38s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.52s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-headless_shutdown-1.log.

- final-lx-app-native-vulkan-test-import_window, attempt 1. Exit 0 (0x00000000). 9.11 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 2.52s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 8.81s test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 8.90s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-import_window-1.log.

- final-lx-app-native-vulkan-test-gpu_hybrid, attempt 1. Exit 0 (0x00000000). 2.93 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.62s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.73s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-gpu_hybrid-1.log.

- final-lx-app-native-vulkan-test-p842_auto_wb, attempt 1. Exit 0 (0x00000000). 1.47 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.33s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-p842_auto_wb-1.log.

- final-lx-app-native-vulkan-test-p842_auto_wb_shots, attempt 1. Exit 101 (0x00000065). 2.92 s. test auto_wb_changes_the_picture_and_writes_shots ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.56s test auto_wb_changes_the_picture_and_writes_shots ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.72s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-p842_auto_wb_shots-1.log.

- final-lx-app-native-vulkan-test-p842_auto_wb_shots, attempt 2. Exit 101 (0x00000065). 2.99 s. test auto_wb_changes_the_picture_and_writes_shots ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.65s test auto_wb_changes_the_picture_and_writes_shots ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.80s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-p842_auto_wb_shots-2.log.

- final-lx-app-native-vulkan-test-masks_ai, attempt 1. Exit 0 (0x00000000). 11.80 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.51s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 8.84s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 11.59s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-masks_ai-1.log.

- final-lx-app-native-vulkan-test-advice_startup, attempt 1. Exit 0 (0x00000000). 3.03 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.70s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.82s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-advice_startup-1.log.

- final-lx-app-native-vulkan-test-device_loss_paint, attempt 1. Exit 0 (0x00000000). 14.01 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.41s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.58s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.79s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.20s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 5.36s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 13.71s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.86s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.77s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.60s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.71s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.57s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.41s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.56s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 13.73s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 13.81s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-device_loss_paint-1.log.

- final-lx-app-native-vulkan-test-workspace_tabs, attempt 1. Exit 101 (0x00000065). 2.84 s. test workspace_tabs_keep_identical_geometry ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.50s test workspace_tabs_keep_identical_geometry ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.63s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-workspace_tabs-1.log.

- final-lx-app-native-vulkan-test-workspace_tabs, attempt 2. Exit 101 (0x00000065). 2.78 s. test workspace_tabs_keep_identical_geometry ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.45s test workspace_tabs_keep_identical_geometry ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.58s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-workspace_tabs-2.log.

- final-lx-app-native-vulkan-test-wb_presets_ui, attempt 1. Exit 0 (0x00000000). 19.43 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 19.15s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-wb_presets_ui-1.log.

- final-lx-app-native-vulkan-test-print_workspace, attempt 1. Exit 0 (0x00000000). 3.01 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.20s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 2.66s test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.80s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-print_workspace-1.log.

- final-lx-app-native-vulkan-test-library, attempt 1. Exit 0 (0x00000000). 6.34 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out; finished in 6.02s test result: ok. 3 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 6.15s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-library-1.log.

- final-lx-app-native-vulkan-test-edit_sync, attempt 1. Exit 0 (0x00000000). 3.86 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 2.29s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 2.28s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 2.33s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 2.40s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 1.14s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 3.55s test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.66s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-edit_sync-1.log.

- final-lx-app-native-vulkan-test-mask_groups, attempt 1. Exit 0 (0x00000000). 3.88 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.71s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.99s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.54s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.67s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-mask_groups-1.log.

- final-lx-app-native-vulkan-test-defringe_panel, attempt 1. Exit 0 (0x00000000). 3.26 s. Defringe Fit (1024, 640) callback to offscreen paint p50/p95/max 39.41/42.04/69.52 ms (n=20) test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.96s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-defringe_panel-1.log.

- final-lx-app-native-vulkan-test-slideshow_workspace, attempt 1. Exit 0 (0x00000000). 3.29 s. 1920x1080 crossfade n=145: median 0.318 ms p95 0.619 ms p99 1.044 ms max 1.071 ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.88s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.08s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-slideshow_workspace-1.log.

- final-lx-app-native-vulkan-test-sharpening_panel, attempt 1. Exit 0 (0x00000000). 6.98 s. Sharpening Fit input to completed offscreen frame min/p50/p95/max 3.40/4.66/5.50/5.73 ms (n=20) test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.51s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.83s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.93s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 6.78s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-sharpening_panel-1.log.

- final-lx-app-native-vulkan-test-p842_auto_wb_round2, attempt 1. Exit 0 (0x00000000). 9.85 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 5.60s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 5.64s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 5.95s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 5.94s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 5.94s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 5.96s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 6.09s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 3.12s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 1.68s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 2.19s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 1.97s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 9.57s test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 9.64s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-p842_auto_wb_round2-1.log.

- final-lx-app-native-vulkan-test-masks_panel, attempt 1. Exit 0 (0x00000000). 3.98 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.69s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-test-masks_panel-1.log.

- final-lx-app-native-vulkan-lib-lx_app, attempt 1. Exit 0 (0x00000000). 79.99 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 0.42s 500 steps: UI enqueue p95 7.3µs, background acknowledgement p95 1.9675ms, reopen p95 16.9786ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 0.71s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 1.55s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 2.88s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 79.50s test result: ok. 86 passed; 0 failed; 6 ignored; 0 measured; 0 filtered out; finished in 79.71s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-native-vulkan-lib-lx_app-1.log.

- final-lx-app-doc, attempt 1. Exit 0 (0x00000000). 3.72 s. test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-doc-1.log.

- final-lx-library-build, attempt 1. Exit 0 (0x00000000). 7.42 s.  Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-library-build-1.log.

- final-lx-library-default-lib-lx_library, attempt 1. Exit 0 (0x00000000). 0.27 s. test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-library-default-lib-lx_library-1.log.

- final-lx-library-default-test-metadata, attempt 1. Exit 0 (0x00000000). 1.88 s. test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.63s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-library-default-test-metadata-1.log.

- final-lx-library-default-test-backup, attempt 1. Exit 0 (0x00000000). 0.29 s. test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.08s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-library-default-test-backup-1.log.

- final-lx-library-default-test-edit_history, attempt 1. Exit 0 (0x00000000). 0.32 s. test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.07s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-library-default-test-edit_history-1.log.

- final-lx-library-default-test-engine, attempt 1. Exit 0 (0x00000000). 4.75 s. test result: ok. 17 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.39s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-library-default-test-engine-1.log.

- final-lx-library-default-test-import, attempt 1. Exit 0 (0x00000000). 0.27 s. test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-library-default-test-import-1.log.

- final-lx-library-doc, attempt 1. Exit 0 (0x00000000). 0.47 s. test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-library-doc-1.log.

- final-lx-semantic-build, attempt 1. Exit 0 (0x00000000). 0.45 s.  Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-semantic-build-1.log.

- final-lx-semantic-default-lib-lx_semantic, attempt 1. Exit 0 (0x00000000). 0.25 s. test result: ok. 41 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-semantic-default-lib-lx_semantic-1.log.

- final-lx-semantic-default-test-semantic, attempt 1. Exit 0 (0x00000000). 0.21 s. test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-semantic-default-test-semantic-1.log.

- final-lx-semantic-default-test-bridge, attempt 1. Exit 0 (0x00000000). 1.26 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.45s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.96s test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.05s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-semantic-default-test-bridge-1.log.

- final-lx-semantic-default-test-engine_controls, attempt 1. Exit 0 (0x00000000). 11.56 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.13s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 5.38s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 11.24s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 11.33s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-semantic-default-test-engine_controls-1.log.

- final-lx-semantic-default-test-presence, attempt 1. Exit 0 (0x00000000). 0.21 s. test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-semantic-default-test-presence-1.log.

- final-lx-semantic-doc, attempt 1. Exit 0 (0x00000000). 0.72 s. test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-semantic-doc-1.log.

- final-lx-chroma-build, attempt 1. Exit 0 (0x00000000). 3.33 s.  Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-chroma-build-1.log.

- final-lx-chroma-default-lib-lx_chroma, attempt 1. Exit 0 (0x00000000). 0.19 s. test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-chroma-default-lib-lx_chroma-1.log.

- final-lx-chroma-default-test-solve, attempt 1. Exit 0 (0x00000000). 0.27 s. test result: ok. 8 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.05s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-chroma-default-test-solve-1.log.

- final-lx-chroma-default-test-harmony, attempt 1. Exit 0 (0x00000000). 0.21 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-chroma-default-test-harmony-1.log.

- final-lx-chroma-default-test-oracle, attempt 1. Exit 0 (0x00000000). 0.26 s. test result: ok. 5 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 0.06s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-chroma-default-test-oracle-1.log.

- final-lx-chroma-doc, attempt 1. Exit 0 (0x00000000). 0.44 s. test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-chroma-doc-1.log.

- final-lx-mask-build, attempt 1. Exit 0 (0x00000000). 3.01 s.  Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-mask-build-1.log.

- final-lx-mask-default-lib-lx_mask, attempt 1. Exit 0 (0x00000000). 0.21 s. test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-mask-default-lib-lx_mask-1.log.

- final-lx-mask-doc, attempt 1. Exit 0 (0x00000000). 0.39 s. test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-mask-doc-1.log.

- final-cr3-with-task-local-build-tmp, attempt 1. Exit 0 (0x00000000). 35.03 s. test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 34.88s Log D:/Dev-temp/luminexis/P8-44/target/final/final-cr3-with-task-local-build-tmp-1.log.

- lx-op-colorout-staged-lcms2, attempt 1. Exit 101 (0x00000065). 2.06 s.  Log D:/Dev-temp/luminexis/P8-44/target/final/lx-op-colorout-staged-lcms2-1.log.

- lx-op-colorout-staged-lcms2, attempt 2. Exit 101 (0x00000065). 0.20 s.  Log D:/Dev-temp/luminexis/P8-44/target/final/lx-op-colorout-staged-lcms2-2.log.

- Color Output used 166 read-only LCMS capture files, staged and hash-checked.

- base final-pictures dependency build. Exit 0 (0x00000000). Elapsed 2.33 s. Log D:/Dev-temp/luminexis/P8-44/target/final/final-pictures-base-cargo.jsonl.

- base final-pictures harness build 1. Exit 1 (0x00000001). Elapsed 0.15 s. Log D:/Dev-temp/luminexis/P8-44/target/final/final-pictures-base-build-1.log.

- Picture matrix blocked by the base harness build.

- base verify-library dependency build. Exit 0 (0x00000000). Elapsed 134.49 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-base-cargo.jsonl.

- base verify-library harness build 1. Exit 1 (0x00000001). Elapsed 0.16 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-base-build-1.log.

- Library procedure blocked by base harness build.

- base final-pictures dependency build. Exit 0 (0x00000000). Elapsed 0.42 s. Log D:/Dev-temp/luminexis/P8-44/target/final/final-pictures-base-cargo.jsonl.

- base final-pictures harness build 1. Exit 1 (0x00000001). Elapsed 0.13 s. Log D:/Dev-temp/luminexis/P8-44/target/final/final-pictures-base-build-1.log.

- Picture matrix blocked by the base harness build.

- Port inventory from source comparison with base, plus required ports. lx-exiv2, lx-op-channelmixerrgb, lx-op-colorbalancergb, lx-op-colorequal, lx-op-colorin, lx-op-colorout, lx-op-demosaic-rcd, lx-op-demosaic-xtrans, lx-op-finalscale, lx-op-sigmoid, lx-par, lx-vmath.

- lx-exiv2, attempt 1. Exit 0 (0x00000000). 3.30 s. test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/lx-exiv2-1.log.

- lx-op-channelmixerrgb, attempt 1. Exit 0 (0x00000000). 3.02 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.21s test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.91s test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/lx-op-channelmixerrgb-1.log.

- lx-op-colorbalancergb, attempt 1. Exit 0 (0x00000000). 5.32 s. test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.28s test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.29s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.08s test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/lx-op-colorbalancergb-1.log.

- lx-op-colorequal, attempt 1. Exit 0 (0x00000000). 2.20 s. test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.11s test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.25s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/lx-op-colorequal-1.log.

- lx-op-colorin, attempt 1. Exit 0 (0x00000000). 2.43 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.21s test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.81s test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/lx-op-colorin-1.log.

- lx-op-colorout-staged-lcms2-complete, attempt 1. Exit 0 (0x00000000). 8.97 s. test result: ok. 19 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.06s test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.12s test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.15s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.30s test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.06s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.02s test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/lx-op-colorout-staged-lcms2-complete-1.log.

- Color Output used 166 read-only LCMS capture files, staged and hash-checked.

- lx-op-demosaic-rcd, attempt 1. Exit 0 (0x00000000). 2.92 s. test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.88s test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.50s test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.11s test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/lx-op-demosaic-rcd-1.log.

- X-Trans suite with the 483 staged shipped-oracle files. Exit 0 (0x00000000). 2.97 s. Source and staged fixture hashes checked. test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.05s test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.16s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.38s test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/xtrans-staged-oracle.log.

- lx-op-finalscale, attempt 1. Exit 0 (0x00000000). 4.54 s. test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.24s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.51s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.13s test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/lx-op-finalscale-1.log.

- lx-op-sigmoid, attempt 1. Exit 0 (0x00000000). 1.47 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.15s test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.16s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/lx-op-sigmoid-1.log.

- lx-par, attempt 1. Exit 0 (0x00000000). 0.26 s. test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/lx-par-1.log.

- lx-vmath, attempt 1. Exit 0 (0x00000000). 94.69 s. test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 93.58s test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s Log D:/Dev-temp/luminexis/P8-44/target/final/lx-vmath-1.log.

- base-lx-app-storage-build, attempt 1. Exit 0 (0x00000000). 92.43 s.  Log D:/Dev-temp/luminexis/P8-44/target/final/base-lx-app-storage-build-1.log.

- final-lx-app-storage-build, attempt 1. Exit 0 (0x00000000). 0.70 s.  Log D:/Dev-temp/luminexis/P8-44/target/final/final-lx-app-storage-build-1.log.

- base-storage-1, attempt 1. Exit 0 (0x00000000). 1.04 s. 500 steps: UI enqueue p95 3µs, background acknowledgement p95 1.0765ms, reopen p95 7.4475ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 88 filtered out; finished in 0.46s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 88 filtered out; finished in 0.54s Log D:/Dev-temp/luminexis/P8-44/target/final/base-storage-1-1.log.

- final-storage-1, attempt 1. Exit 0 (0x00000000). 0.72 s. 500 steps: UI enqueue p95 3µs, background acknowledgement p95 1.0356ms, reopen p95 6.8613ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 0.45s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 0.52s Log D:/Dev-temp/luminexis/P8-44/target/final/final-storage-1-1.log.

- final-storage-2, attempt 1. Exit 0 (0x00000000). 0.72 s. 500 steps: UI enqueue p95 2.9µs, background acknowledgement p95 1.0422ms, reopen p95 7.1381ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 0.44s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 0.52s Log D:/Dev-temp/luminexis/P8-44/target/final/final-storage-2-1.log.

- base-storage-2, attempt 1. Exit 0 (0x00000000). 0.73 s. 500 steps: UI enqueue p95 2.9µs, background acknowledgement p95 1.0581ms, reopen p95 7.1631ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 88 filtered out; finished in 0.46s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 88 filtered out; finished in 0.53s Log D:/Dev-temp/luminexis/P8-44/target/final/base-storage-2-1.log.

- base-storage-3, attempt 1. Exit 0 (0x00000000). 0.71 s. 500 steps: UI enqueue p95 3µs, background acknowledgement p95 1.0094ms, reopen p95 7.7958ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 88 filtered out; finished in 0.44s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 88 filtered out; finished in 0.51s Log D:/Dev-temp/luminexis/P8-44/target/final/base-storage-3-1.log.

- final-storage-3, attempt 1. Exit 0 (0x00000000). 0.72 s. 500 steps: UI enqueue p95 3µs, background acknowledgement p95 1.0525ms, reopen p95 6.5858ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 0.45s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 0.52s Log D:/Dev-temp/luminexis/P8-44/target/final/final-storage-3-1.log.

- final-storage-4, attempt 1. Exit 0 (0x00000000). 0.73 s. 500 steps: UI enqueue p95 3µs, background acknowledgement p95 1.0795ms, reopen p95 7.4649ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 0.45s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 0.53s Log D:/Dev-temp/luminexis/P8-44/target/final/final-storage-4-1.log.

- base-storage-4, attempt 1. Exit 0 (0x00000000). 0.73 s. 500 steps: UI enqueue p95 2.9µs, background acknowledgement p95 1.0542ms, reopen p95 7.0614ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 88 filtered out; finished in 0.45s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 88 filtered out; finished in 0.53s Log D:/Dev-temp/luminexis/P8-44/target/final/base-storage-4-1.log.

- base-storage-5, attempt 1. Exit 0 (0x00000000). 0.73 s. 500 steps: UI enqueue p95 3.2µs, background acknowledgement p95 1.0595ms, reopen p95 8.149ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 88 filtered out; finished in 0.45s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 88 filtered out; finished in 0.53s Log D:/Dev-temp/luminexis/P8-44/target/final/base-storage-5-1.log.

- final-storage-5, attempt 1. Exit 0 (0x00000000). 0.72 s. 500 steps: UI enqueue p95 3.1µs, background acknowledgement p95 1.0503ms, reopen p95 7.6856ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 0.45s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 0.53s Log D:/Dev-temp/luminexis/P8-44/target/final/final-storage-5-1.log.

- base-storage-full, attempt 1. Exit 101 (0x00000065). 1.93 s. test masks::native::tests::grouped_drawn_exposure_integrated_gpu_twin ... FAILED test worker::tests::bridge_enables_one_mapper_and_preparation_preserves_the_loaded_render ... FAILED test masks::native::tests::three_group_levels_replay_in_darktable ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 88 filtered out; finished in 0.00s test masks::native::tests::three_group_levels_replay_in_darktable ... FAILED test masks::native::tests::grouped_presence_inherited_and_own_replays_in_darktable ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 88 filtered out; finished in 0.00s test masks::native::tests::grouped_presence_inherited_and_own_replays_in_darktable ... FAILED test worker::native_coverage::native_routes_never_call_bridge ... FAILED test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 88 filtered out; finished in 0.26s test worker::native_coverage::native_routes_never_call_bridge ... FAILED test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 88 filtered out; finished in 0.37s 500 steps: UI enqueue p95 6.1µs, background acknowledgement p95 1.272ms, reopen p95 9.7122ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 88 filtered out; finished in 0.56s test result: FAILED. 78 passed; 5 failed; 6 ignored; 0 measured; 0 filtered out; finished in 1.70s Log D:/Dev-temp/luminexis/P8-44/target/final/base-storage-full-1.log.

- final-storage-full, attempt 1. Exit 0 (0x00000000). 79.55 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 0.41s 500 steps: UI enqueue p95 7.2µs, background acknowledgement p95 1.5276ms, reopen p95 13.1538ms test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 0.69s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 1.48s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 2.92s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out; finished in 79.08s test result: ok. 86 passed; 0 failed; 6 ignored; 0 measured; 0 filtered out; finished in 79.29s Log D:/Dev-temp/luminexis/P8-44/target/final/final-storage-full-1.log.

- final-loss-native-1, attempt 1. Exit 0 (0x00000000). 12.58 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.31s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.23s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.01s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.02s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 5.02s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 12.04s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.93s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.48s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.86s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.41s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.41s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.40s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.37s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 12.29s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 12.36s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-1-1.log.

- final-loss-native-2, attempt 1. Exit 0 (0x00000000). 12.33 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.33s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.85s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.51s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.84s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.37s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.49s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.35s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.32s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 11.97s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.32s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.80s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.07s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 5.11s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 12.06s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 12.13s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-2-1.log.

- final-loss-native-3, attempt 1. Exit 0 (0x00000000). 12.58 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.22s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.19s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.97s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.01s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 4.89s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 11.78s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.88s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.47s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.94s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.59s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.41s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.36s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.36s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 12.30s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 12.37s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-3-1.log.

- final-loss-native-4, attempt 1. Exit 0 (0x00000000). 12.64 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.26s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.24s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.93s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.06s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 4.79s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 11.79s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.92s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.57s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.89s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.52s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.38s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.29s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.30s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 12.37s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 12.44s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-4-1.log.

- final-loss-native-5, attempt 1. Exit 0 (0x00000000). 12.36 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.20s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.21s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.07s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.06s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 5.01s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 12.04s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.81s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.62s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.79s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.44s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.49s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.27s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.42s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 12.08s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 12.16s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-5-1.log.

- final-loss-native-6, attempt 1. Exit 0 (0x00000000). 12.36 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.31s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.21s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.93s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.06s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 4.85s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 12.05s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.82s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.59s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.81s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.39s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.47s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.34s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.44s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 12.08s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 12.16s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-6-1.log.

- final-loss-native-7, attempt 1. Exit 0 (0x00000000). 12.39 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.24s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.24s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.96s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.02s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 5.22s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 12.11s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.83s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.45s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.81s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.35s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.38s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.32s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.50s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 12.11s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 12.19s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-7-1.log.

- final-loss-native-8, attempt 1. Exit 0 (0x00000000). 12.75 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.25s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.30s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.89s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.10s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 5.01s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 12.04s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.84s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.62s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.86s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.54s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.43s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.33s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.30s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 12.48s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 12.55s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-8-1.log.

- final-loss-native-9, attempt 1. Exit 0 (0x00000000). 12.16 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.25s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.30s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.97s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.01s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 4.78s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 11.81s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.82s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.52s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.82s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.38s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.47s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.28s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.32s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 11.88s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 11.95s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-9-1.log.

- final-loss-native-10, attempt 1. Exit 0 (0x00000000). 12.38 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.23s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.78s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.52s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.87s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.49s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.53s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.29s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.36s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 12.08s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.26s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.94s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.10s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 4.88s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 12.10s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 12.17s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-10-1.log.

- final-loss-native-vulkan-1, attempt 1. Exit 0 (0x00000000). 14.02 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.50s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.88s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.75s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.68s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.54s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.65s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.41s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.49s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 13.66s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.45s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.27s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.83s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 5.44s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 13.75s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 13.82s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-vulkan-1-1.log.

- final-loss-native-vulkan-2, attempt 1. Exit 0 (0x00000000). 14.82 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.31s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.80s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.63s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.72s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.62s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.73s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.49s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.38s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 13.59s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.27s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.75s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.30s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 5.46s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 14.55s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 14.62s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-vulkan-2-1.log.

- final-loss-native-vulkan-3, attempt 1. Exit 0 (0x00000000). 14.78 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.11s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.81s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.61s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.63s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.63s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.69s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.51s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.42s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 13.53s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.36s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.65s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.33s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 5.42s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 14.51s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 14.58s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-vulkan-3-1.log.

- final-loss-native-vulkan-4, attempt 1. Exit 0 (0x00000000). 14.86 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.34s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.91s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.56s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.73s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.58s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.59s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.45s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.43s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 13.45s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.30s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.15s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.68s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 5.46s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 14.58s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 14.66s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-vulkan-4-1.log.

- final-loss-native-vulkan-5, attempt 1. Exit 0 (0x00000000). 15.32 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.17s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.86s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.64s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.10s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.57s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.58s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.62s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.43s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 13.05s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.40s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.61s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.94s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 5.36s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 15.05s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 15.13s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-vulkan-5-1.log.

- final-loss-native-vulkan-6, attempt 1. Exit 0 (0x00000000). 14.80 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.40s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.90s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.65s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.12s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.65s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.69s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.53s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.45s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 13.26s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.43s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.64s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.90s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 4.78s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 14.52s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 14.60s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-vulkan-6-1.log.

- final-loss-native-vulkan-7, attempt 1. Exit 0 (0x00000000). 15.15 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.34s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.85s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.67s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.74s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.62s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.45s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.51s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.40s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 13.50s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.41s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.71s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.83s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 5.10s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 14.88s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 14.95s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-vulkan-7-1.log.

- final-loss-native-vulkan-8, attempt 1. Exit 0 (0x00000000). 14.38 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.31s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.24s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.19s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.71s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 5.21s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 14.08s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.86s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.64s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.76s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.63s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.73s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.56s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.66s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 14.10s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 14.18s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-vulkan-8-1.log.

- final-loss-native-vulkan-9, attempt 1. Exit 0 (0x00000000). 15.38 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.26s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.92s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.60s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.12s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.53s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.61s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.58s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.46s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 13.11s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.44s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.71s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 3.00s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 5.26s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 15.12s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 15.18s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-vulkan-9-1.log.

- final-loss-native-vulkan-10, attempt 1. Exit 0 (0x00000000). 14.62 s. test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.52s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.86s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.60s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.68s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.63s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.61s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.46s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.51s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 13.62s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.51s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.63s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 2.78s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 5.50s test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 14.35s test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 14.42s Log D:/Dev-temp/luminexis/P8-44/target/final/final-loss-native-vulkan-10-1.log.

- base final-pictures dependency build. Exit 0 (0x00000000). Elapsed 0.42 s. Log D:/Dev-temp/luminexis/P8-44/target/final/final-pictures-base-cargo.jsonl.

- base final-pictures harness build 1. Exit 0 (0x00000000). Elapsed 3.42 s. Log D:/Dev-temp/luminexis/P8-44/target/final/final-pictures-base-build-1.log.

- final final-pictures dependency build. Exit 0 (0x00000000). Elapsed 0.44 s. Log D:/Dev-temp/luminexis/P8-44/target/final/final-pictures-final-cargo.jsonl.

- final final-pictures harness build 1. Exit 0 (0x00000000). Elapsed 2.78 s. Log D:/Dev-temp/luminexis/P8-44/target/final/final-pictures-final-build-1.log.

- pictures-d750-resize-matrix-gpu. Compared 59 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent ['export-031', 'export-2048', 'loupe-bottom-published', 'loupe-bottom-published-full-crop', 'pan-after-published', 'pan-after-published-full-crop', 'pan-bayer-after-published', 'pan-bayer-after-published-full-crop', 'pan-bayer-before-published', 'pan-bayer-before-published-full-crop', 'pan-before-published', 'pan-before-published-full-crop', 'zoom-bl-published', 'zoom-bl-published-full-crop', 'zoom-br-published', 'zoom-br-published-full-crop', 'zoom-centre-published', 'zoom-centre-published-full-crop', 'zoom-tl-published', 'zoom-tl-published-full-crop', 'zoom-tr-published', 'zoom-tr-published-full-crop']. export-025 whole exit 0 (0x00000000) P844_DE2000 pixels=1520064 max=0.000198215796 at_or_over_0.5=0 P844_DISTANCE max_linear=1.07288361e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-025 right-six exit 0 (0x00000000) P844_DE2000 pixels=6048 max=3.4895688e-005 at_or_over_0.5=0 P844_DISTANCE max_linear=8.19563866e-008 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-025 interior exit 0 (0x00000000) P844_DE2000 pixels=1514016 max=0.000198215796 at_or_over_0.5=0 P844_DISTANCE max_linear=1.07288361e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-031 whole exit 22 (0x00000016) P844_DE2000 pixels=2334381 max=0.551917718 at_or_over_0.5=2 P844_DISTANCE max_linear=0.000648245215 linear_pixels=9947 linear_depth=4 perceptual_depth=0 export-031 right-six exit 0 (0x00000000) P844_DE2000 pixels=7494 max=0.40511 at_or_over_0.5=0 P844_DISTANCE max_linear=0.000604644418 linear_pixels=3735 linear_depth=2 perceptual_depth=0 export-031 interior exit 22 (0x00000016) P844_DE2000 pixels=2326887 max=0.551917718 at_or_over_0.5=2 P844_DISTANCE max_linear=0.000648245215 linear_pixels=6212 linear_depth=4 perceptual_depth=0 export-050 whole exit 0 (0x00000000) P844_DE2000 pixels=6080256 max=0.000302257077 at_or_over_0.5=0 P844_DISTANCE max_linear=1.43051147e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-050 right-six exit 0 (0x00000000) P844_DE2000 pixels=12096 max=4.54843116e-005 at_or_over_0.5=0 P844_DISTANCE max_linear=8.94069672e-008 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-050 interior exit 0 (0x00000000) P844_DE2000 pixels=6068160 max=0.000302257077 at_or_over_0.5=0 P844_DISTANCE max_linear=1.43051147e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-075 whole exit 0 (0x00000000) P844_DE2000 pixels=13680576 max=0.000257945119 at_or_over_0.5=0 P844_DISTANCE max_linear=1.25169754e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-075 right-six exit 0 (0x00000000) P844_DE2000 pixels=18144 max=4.79440905e-005 at_or_over_0.5=0 P844_DISTANCE max_linear=1.37835741e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-075 interior exit 0 (0x00000000) P844_DE2000 pixels=13662432 max=0.000257945119 at_or_over_0.5=0 P844_DISTANCE max_linear=1.25169754e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-2048 whole exit 22 (0x00000016) P844_DE2000 pixels=2801664 max=0.672158894 at_or_over_0.5=12 P844_DISTANCE max_linear=0.000680979341 linear_pixels=7274 linear_depth=4 perceptual_depth=2 export-2048 right-six exit 0 (0x00000000) P844_DE2000 pixels=8208 max=0.174362305 at_or_over_0.5=0 P844_DISTANCE max_linear=6.56368211e-005 linear_pixels=13 linear_depth=2 perceptual_depth=0 export-2048 interior exit 22 (0x00000016) P844_DE2000 pixels=2793456 max=0.672158894 at_or_over_0.5=12 P844_DISTANCE max_linear=0.000680979341 linear_pixels=7261 linear_depth=4 perceptual_depth=2 export-full whole exit 0 (0x00000000) P844_DE2000 pixels=24321024 max=0.000290359752 at_or_over_0.5=0 P844_DISTANCE max_linear=1.78813934e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-full right-six exit 0 (0x00000000) P844_DE2000 pixels=24192 max=7.10369975e-005 at_or_over_0.5=0 P844_DISTANCE max_linear=1.71363354e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-full interior exit 0 (0x00000000) P844_DE2000 pixels=24296832 max=0.000290359752 at_or_over_0.5=0 P844_DISTANCE max_linear=1.78813934e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d750-resize-matrix-gpu.log.

- pictures-d850-resize-matrix-gpu. Compared 59 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent ['pan-after-published', 'pan-after-published-full-crop', 'pan-bayer-after-published', 'pan-bayer-after-published-full-crop', 'pan-bayer-before-published', 'pan-bayer-before-published-full-crop', 'pan-before-published', 'pan-before-published-full-crop', 'zoom-bl-published', 'zoom-bl-published-full-crop', 'zoom-br-published', 'zoom-br-published-full-crop', 'zoom-centre-published', 'zoom-centre-published-full-crop', 'zoom-tl-published', 'zoom-tl-published-full-crop', 'zoom-tr-published', 'zoom-tr-published-full-crop']. export-025 whole exit 0 (0x00000000) P844_DE2000 pixels=2859360 max=0.000130186817 at_or_over_0.5=0 P844_DISTANCE max_linear=5.36441803e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-025 right-six exit 0 (0x00000000) P844_DE2000 pixels=8280 max=0.000105916284 at_or_over_0.5=0 P844_DISTANCE max_linear=3.87430191e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-025 interior exit 0 (0x00000000) P844_DE2000 pixels=2851080 max=0.000130186817 at_or_over_0.5=0 P844_DISTANCE max_linear=5.36441803e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-031 whole exit 0 (0x00000000) P844_DE2000 pixels=4395559 max=0.000143710562 at_or_over_0.5=0 P844_DISTANCE max_linear=6.55651093e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-031 right-six exit 0 (0x00000000) P844_DE2000 pixels=10266 max=9.41710876e-005 at_or_over_0.5=0 P844_DISTANCE max_linear=3.7252903e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-031 interior exit 0 (0x00000000) P844_DE2000 pixels=4385293 max=0.000143710562 at_or_over_0.5=0 P844_DISTANCE max_linear=6.55651093e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-050 whole exit 0 (0x00000000) P844_DE2000 pixels=11437440 max=0.000188998417 at_or_over_0.5=0 P844_DISTANCE max_linear=6.2584877e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-050 right-six exit 0 (0x00000000) P844_DE2000 pixels=16560 max=9.17311195e-005 at_or_over_0.5=0 P844_DISTANCE max_linear=5.36441803e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-050 interior exit 0 (0x00000000) P844_DE2000 pixels=11420880 max=0.000188998417 at_or_over_0.5=0 P844_DISTANCE max_linear=6.2584877e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-075 whole exit 0 (0x00000000) P844_DE2000 pixels=25734240 max=0.000200810767 at_or_over_0.5=0 P844_DISTANCE max_linear=8.04662704e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-075 right-six exit 0 (0x00000000) P844_DE2000 pixels=24840 max=0.000130023837 at_or_over_0.5=0 P844_DISTANCE max_linear=5.96046448e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-075 interior exit 0 (0x00000000) P844_DE2000 pixels=25709400 max=0.000200810767 at_or_over_0.5=0 P844_DISTANCE max_linear=8.04662704e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-2048 whole exit 0 (0x00000000) P844_DE2000 pixels=2793472 max=0.000136070995 at_or_over_0.5=0 P844_DISTANCE max_linear=5.66244125e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-2048 right-six exit 0 (0x00000000) P844_DE2000 pixels=8184 max=0.0001268416 at_or_over_0.5=0 P844_DISTANCE max_linear=3.87430191e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-2048 interior exit 0 (0x00000000) P844_DE2000 pixels=2785288 max=0.000136070995 at_or_over_0.5=0 P844_DISTANCE max_linear=5.66244125e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-full whole exit 0 (0x00000000) P844_DE2000 pixels=45749760 max=0.000233469137 at_or_over_0.5=0 P844_DISTANCE max_linear=9.83476639e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-full right-six exit 0 (0x00000000) P844_DE2000 pixels=33120 max=0.000156857175 at_or_over_0.5=0 P844_DISTANCE max_linear=6.2584877e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-full interior exit 0 (0x00000000) P844_DE2000 pixels=45716640 max=0.000233469137 at_or_over_0.5=0 P844_DISTANCE max_linear=9.83476639e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d850-resize-matrix-gpu.log.

- pictures-xt5-resize-matrix-gpu. Compared 59 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent ['export-031', 'export-2048']. export-025 whole exit 0 (0x00000000) P844_DE2000 pixels=2488416 max=0.000239285917 at_or_over_0.5=0 P844_DISTANCE max_linear=1.13248825e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-025 right-six exit 0 (0x00000000) P844_DE2000 pixels=7728 max=0.000137155044 at_or_over_0.5=0 P844_DISTANCE max_linear=7.15255737e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-025 interior exit 0 (0x00000000) P844_DE2000 pixels=2480688 max=0.000239285917 at_or_over_0.5=0 P844_DISTANCE max_linear=1.13248825e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-031 whole exit 22 (0x00000016) P844_DE2000 pixels=3824815 max=2.26991458 at_or_over_0.5=485 P844_DISTANCE max_linear=0.0112579167 linear_pixels=8763 linear_depth=5 perceptual_depth=4 export-031 right-six exit 22 (0x00000016) P844_DE2000 pixels=9582 max=2.26991458 at_or_over_0.5=485 P844_DISTANCE max_linear=0.0112579167 linear_pixels=8763 linear_depth=2 perceptual_depth=2 export-031 interior exit 0 (0x00000000) P844_DE2000 pixels=3815233 max=0.000221012174 at_or_over_0.5=0 P844_DISTANCE max_linear=1.1920929e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-050 whole exit 0 (0x00000000) P844_DE2000 pixels=9953664 max=0.000263966876 at_or_over_0.5=0 P844_DISTANCE max_linear=1.1920929e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-050 right-six exit 0 (0x00000000) P844_DE2000 pixels=15456 max=0.000176549467 at_or_over_0.5=0 P844_DISTANCE max_linear=7.74860382e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-050 interior exit 0 (0x00000000) P844_DE2000 pixels=9938208 max=0.000263966876 at_or_over_0.5=0 P844_DISTANCE max_linear=1.1920929e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-075 whole exit 0 (0x00000000) P844_DE2000 pixels=22395744 max=0.000323915884 at_or_over_0.5=0 P844_DISTANCE max_linear=1.37090683e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-075 right-six exit 0 (0x00000000) P844_DE2000 pixels=23184 max=0.00022163674 at_or_over_0.5=0 P844_DISTANCE max_linear=9.53674316e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-075 interior exit 0 (0x00000000) P844_DE2000 pixels=22372560 max=0.000323915884 at_or_over_0.5=0 P844_DISTANCE max_linear=1.37090683e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-2048 whole exit 22 (0x00000016) P844_DE2000 pixels=2795520 max=1.62290499 at_or_over_0.5=159 P844_DISTANCE max_linear=0.00389456749 linear_pixels=7494 linear_depth=4 perceptual_depth=2 export-2048 right-six exit 0 (0x00000000) P844_DE2000 pixels=8190 max=0.303991846 at_or_over_0.5=0 P844_DISTANCE max_linear=0.000466749072 linear_pixels=20 linear_depth=2 perceptual_depth=0 export-2048 interior exit 22 (0x00000016) P844_DE2000 pixels=2787330 max=1.62290499 at_or_over_0.5=159 P844_DISTANCE max_linear=0.00389456749 linear_pixels=7474 linear_depth=4 perceptual_depth=2 export-full whole exit 0 (0x00000000) P844_DE2000 pixels=39814656 max=0.000331667035 at_or_over_0.5=0 P844_DISTANCE max_linear=1.49011612e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-full right-six exit 0 (0x00000000) P844_DE2000 pixels=30912 max=0.000195071784 at_or_over_0.5=0 P844_DISTANCE max_linear=9.53674316e-007 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-full interior exit 0 (0x00000000) P844_DE2000 pixels=39783744 max=0.000331667035 at_or_over_0.5=0 P844_DISTANCE max_linear=1.49011612e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-xt5-resize-matrix-gpu.log.

- pictures-d750-default-bits. Compared 30 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d750-default-bits.log.

- pictures-d850-default-bits. Compared 30 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d850-default-bits.log.

- pictures-xt5-default-bits. Compared 30 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent ['loupe-bottom-published: missing frame', 'loupe-bottom-published-full-crop: missing frame', 'loupe-left-published: missing frame', 'loupe-left-published-full-crop: missing frame', 'loupe-right-published: missing frame', 'loupe-right-published-full-crop: missing frame', 'loupe-top-published: missing frame', 'loupe-top-published-full-crop: missing frame', 'pan-after-published: missing frame', 'pan-after-published-full-crop: missing frame', 'pan-bayer-after-published: missing frame', 'pan-bayer-after-published-full-crop: missing frame', 'pan-bayer-before-published: missing frame', 'pan-bayer-before-published-full-crop: missing frame', 'pan-before-published: missing frame', 'pan-before-published-full-crop: missing frame', 'zoom-bl-published: missing frame', 'zoom-bl-published-full-crop: missing frame', 'zoom-br-published: missing frame', 'zoom-br-published-full-crop: missing frame', 'zoom-centre-published: missing frame', 'zoom-centre-published-full-crop: missing frame', 'zoom-tl-published: missing frame', 'zoom-tl-published-full-crop: missing frame', 'zoom-tr-published: missing frame', 'zoom-tr-published-full-crop: missing frame'].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-xt5-default-bits.log.

- pictures-canon-6d-default-bits. Compared 30 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-canon-6d-default-bits.log.

- pictures-sony-a200-default-bits. Compared 30 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-sony-a200-default-bits.log.

- pictures-pentax-k10d-default-bits. Compared 30 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-pentax-k10d-default-bits.log.

- pictures-panasonic-lx7-default-bits. Compared 30 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-panasonic-lx7-default-bits.log.

- pictures-olympus-e10-default-bits. Compared 30 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-olympus-e10-default-bits.log.

- pictures-d750-masked-gpu. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d750-masked-gpu.log.

- pictures-d750-masked-fallback. Compared 28 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['1 (0x00000001)']}. Outside strict gate or absent ['fit: missing frame'].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d750-masked-fallback.log.

- pictures-d750-off-fallback. Compared 54 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['1 (0x00000001)']}. Outside strict gate or absent ['fit: missing frame', 'loupe-bottom-published', 'loupe-bottom-published-full-crop', 'pan-after-published', 'pan-after-published-full-crop', 'pan-bayer-after-published', 'pan-bayer-after-published-full-crop', 'pan-bayer-before-published', 'pan-bayer-before-published-full-crop', 'pan-before-published', 'pan-before-published-full-crop', 'zoom-bl-published', 'zoom-bl-published-full-crop', 'zoom-br-published', 'zoom-br-published-full-crop', 'zoom-centre-published', 'zoom-centre-published-full-crop', 'zoom-tl-published', 'zoom-tl-published-full-crop', 'zoom-tr-published', 'zoom-tr-published-full-crop'].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d750-off-fallback.log.

- pictures-d850-masked-gpu. Compared 1 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['1 (0x00000001)']}. Outside strict gate or absent ['export-full: missing frame', 'export-resized: missing frame', 'loupe-bottom: missing frame', 'loupe-bottom-full-crop: missing frame', 'loupe-left: missing frame', 'loupe-left-full-crop: missing frame', 'loupe-right: missing frame', 'loupe-right-full-crop: missing frame', 'loupe-top: missing frame', 'loupe-top-full-crop: missing frame', 'pan-after: missing frame', 'pan-after-full-crop: missing frame', 'pan-bayer-after: missing frame', 'pan-bayer-after-full-crop: missing frame', 'pan-bayer-before: missing frame', 'pan-bayer-before-full-crop: missing frame', 'pan-before: missing frame', 'pan-before-full-crop: missing frame', 'zoom-bl: missing frame', 'zoom-bl-full-crop: missing frame', 'zoom-br: missing frame', 'zoom-br-full-crop: missing frame', 'zoom-centre: missing frame', 'zoom-centre-full-crop: missing frame', 'zoom-tl: missing frame', 'zoom-tl-full-crop: missing frame', 'zoom-tr: missing frame', 'zoom-tr-full-crop: missing frame'].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d850-masked-gpu.log.

- pictures-d850-masked-fallback. Compared 0 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['1 (0x00000001)']}. Outside strict gate or absent ['export-full: missing frame', 'export-resized: missing frame', 'fit: missing frame', 'loupe-bottom: missing frame', 'loupe-bottom-full-crop: missing frame', 'loupe-left: missing frame', 'loupe-left-full-crop: missing frame', 'loupe-right: missing frame', 'loupe-right-full-crop: missing frame', 'loupe-top: missing frame', 'loupe-top-full-crop: missing frame', 'pan-after: missing frame', 'pan-after-full-crop: missing frame', 'pan-bayer-after: missing frame', 'pan-bayer-after-full-crop: missing frame', 'pan-bayer-before: missing frame', 'pan-bayer-before-full-crop: missing frame', 'pan-before: missing frame', 'pan-before-full-crop: missing frame', 'zoom-bl: missing frame', 'zoom-bl-full-crop: missing frame', 'zoom-br: missing frame', 'zoom-br-full-crop: missing frame', 'zoom-centre: missing frame', 'zoom-centre-full-crop: missing frame', 'zoom-tl: missing frame', 'zoom-tl-full-crop: missing frame', 'zoom-tr: missing frame', 'zoom-tr-full-crop: missing frame'].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d850-masked-fallback.log.

- pictures-d850-off-fallback. Compared 54 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['1 (0x00000001)']}. Outside strict gate or absent ['fit: missing frame', 'pan-after-published', 'pan-after-published-full-crop', 'pan-bayer-after-published', 'pan-bayer-after-published-full-crop', 'pan-bayer-before-published', 'pan-bayer-before-published-full-crop', 'pan-before-published', 'pan-before-published-full-crop', 'zoom-bl-published', 'zoom-bl-published-full-crop', 'zoom-br-published', 'zoom-br-published-full-crop', 'zoom-centre-published', 'zoom-centre-published-full-crop', 'zoom-tl-published', 'zoom-tl-published-full-crop', 'zoom-tr-published', 'zoom-tr-published-full-crop'].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d850-off-fallback.log.

- pictures-xt5-masked-gpu. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent ['export-full'].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-xt5-masked-gpu.log.

- pictures-xt5-masked-fallback. Compared 28 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['1 (0x00000001)']}. Outside strict gate or absent ['export-full', 'fit: missing frame'].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-xt5-masked-fallback.log.

- pictures-xt5-off-fallback. Compared 54 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['1 (0x00000001)']}. Outside strict gate or absent ['fit: missing frame'].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-xt5-off-fallback.log.

- base verify-library dependency build. Exit 0 (0x00000000). Elapsed 86.50 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-base-cargo.jsonl.

- base verify-library harness build 1. Exit 1 (0x00000001). Elapsed 0.33 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-base-build-1.log.

- Library procedure blocked by base harness build.

- base final-pictures dependency build. Exit 0 (0x00000000). Elapsed 0.42 s. Log D:/Dev-temp/luminexis/P8-44/target/final/final-pictures-base-cargo.jsonl.

- base final-pictures harness build 1. Exit 0 (0x00000000). Elapsed 2.28 s. Log D:/Dev-temp/luminexis/P8-44/target/final/final-pictures-base-build-1.log.

- final final-pictures dependency build. Exit 0 (0x00000000). Elapsed 0.43 s. Log D:/Dev-temp/luminexis/P8-44/target/final/final-pictures-final-cargo.jsonl.

- final final-pictures harness build 1. Exit 0 (0x00000000). Elapsed 2.90 s. Log D:/Dev-temp/luminexis/P8-44/target/final/final-pictures-final-build-1.log.

- pictures-d750-off-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d750-off-bits.log.

- pictures-d750-max-bits. Compared 30 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d750-max-bits.log.

- pictures-d750-masked-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d750-masked-bits.log.

- pictures-d750-agx-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d750-agx-bits.log.

- pictures-d750-filmic-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d750-filmic-bits.log.

- pictures-d750-mixer-1-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d750-mixer-1-bits.log.

- pictures-d750-mixer-2-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d750-mixer-2-bits.log.

- pictures-d750-mixer-4-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d750-mixer-4-bits.log.

- pictures-d750-mixer-8-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d750-mixer-8-bits.log.

- pictures-d850-off-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d850-off-bits.log.

- pictures-d850-max-bits. Compared 30 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d850-max-bits.log.

- pictures-d850-masked-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d850-masked-bits.log.

- pictures-d850-agx-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d850-agx-bits.log.

- pictures-d850-filmic-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d850-filmic-bits.log.

- pictures-d850-mixer-1-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d850-mixer-1-bits.log.

- pictures-d850-mixer-2-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d850-mixer-2-bits.log.

- pictures-d850-mixer-4-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d850-mixer-4-bits.log.

- pictures-d850-mixer-8-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d850-mixer-8-bits.log.

- pictures-xt5-off-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent ['loupe-bottom-published: missing frame', 'loupe-bottom-published-full-crop: missing frame', 'loupe-left-published: missing frame', 'loupe-left-published-full-crop: missing frame', 'loupe-right-published: missing frame', 'loupe-right-published-full-crop: missing frame', 'loupe-top-published: missing frame', 'loupe-top-published-full-crop: missing frame', 'pan-after-published: missing frame', 'pan-after-published-full-crop: missing frame', 'pan-bayer-after-published: missing frame', 'pan-bayer-after-published-full-crop: missing frame', 'pan-bayer-before-published: missing frame', 'pan-bayer-before-published-full-crop: missing frame', 'pan-before-published: missing frame', 'pan-before-published-full-crop: missing frame', 'zoom-bl-published: missing frame', 'zoom-bl-published-full-crop: missing frame', 'zoom-br-published: missing frame', 'zoom-br-published-full-crop: missing frame', 'zoom-centre-published: missing frame', 'zoom-centre-published-full-crop: missing frame', 'zoom-tl-published: missing frame', 'zoom-tl-published-full-crop: missing frame', 'zoom-tr-published: missing frame', 'zoom-tr-published-full-crop: missing frame'].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-xt5-off-bits.log.

- pictures-xt5-max-bits. Compared 30 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent ['loupe-bottom-published: missing frame', 'loupe-bottom-published-full-crop: missing frame', 'loupe-left-published: missing frame', 'loupe-left-published-full-crop: missing frame', 'loupe-right-published: missing frame', 'loupe-right-published-full-crop: missing frame', 'loupe-top-published: missing frame', 'loupe-top-published-full-crop: missing frame', 'pan-after-published: missing frame', 'pan-after-published-full-crop: missing frame', 'pan-bayer-after-published: missing frame', 'pan-bayer-after-published-full-crop: missing frame', 'pan-bayer-before-published: missing frame', 'pan-bayer-before-published-full-crop: missing frame', 'pan-before-published: missing frame', 'pan-before-published-full-crop: missing frame', 'zoom-bl-published: missing frame', 'zoom-bl-published-full-crop: missing frame', 'zoom-br-published: missing frame', 'zoom-br-published-full-crop: missing frame', 'zoom-centre-published: missing frame', 'zoom-centre-published-full-crop: missing frame', 'zoom-tl-published: missing frame', 'zoom-tl-published-full-crop: missing frame', 'zoom-tr-published: missing frame', 'zoom-tr-published-full-crop: missing frame'].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-xt5-max-bits.log.

- pictures-xt5-masked-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-xt5-masked-bits.log.

- pictures-xt5-agx-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-xt5-agx-bits.log.

- pictures-xt5-filmic-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-xt5-filmic-bits.log.

- pictures-xt5-mixer-1-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-xt5-mixer-1-bits.log.

- pictures-xt5-mixer-2-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-xt5-mixer-2-bits.log.

- pictures-xt5-mixer-4-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-xt5-mixer-4-bits.log.

- pictures-xt5-mixer-8-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-xt5-mixer-8-bits.log.

- pictures-canon-6d-off-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-canon-6d-off-bits.log.

- pictures-canon-6d-max-bits. Compared 30 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-canon-6d-max-bits.log.

- pictures-canon-6d-masked-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-canon-6d-masked-bits.log.

- pictures-canon-6d-agx-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-canon-6d-agx-bits.log.

- pictures-canon-6d-filmic-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-canon-6d-filmic-bits.log.

- pictures-canon-6d-mixer-1-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-canon-6d-mixer-1-bits.log.

- pictures-canon-6d-mixer-2-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-canon-6d-mixer-2-bits.log.

- pictures-canon-6d-mixer-4-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-canon-6d-mixer-4-bits.log.

- pictures-canon-6d-mixer-8-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-canon-6d-mixer-8-bits.log.

- pictures-sony-a200-off-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-sony-a200-off-bits.log.

- pictures-sony-a200-max-bits. Compared 30 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-sony-a200-max-bits.log.

- pictures-sony-a200-masked-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-sony-a200-masked-bits.log.

- pictures-sony-a200-agx-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-sony-a200-agx-bits.log.

- pictures-sony-a200-filmic-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-sony-a200-filmic-bits.log.

- pictures-sony-a200-mixer-1-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-sony-a200-mixer-1-bits.log.

- pictures-sony-a200-mixer-2-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-sony-a200-mixer-2-bits.log.

- pictures-sony-a200-mixer-4-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-sony-a200-mixer-4-bits.log.

- pictures-sony-a200-mixer-8-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-sony-a200-mixer-8-bits.log.

- pictures-pentax-k10d-off-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-pentax-k10d-off-bits.log.

- pictures-pentax-k10d-max-bits. Compared 30 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-pentax-k10d-max-bits.log.

- pictures-pentax-k10d-masked-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-pentax-k10d-masked-bits.log.

- pictures-pentax-k10d-agx-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-pentax-k10d-agx-bits.log.

- pictures-pentax-k10d-filmic-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-pentax-k10d-filmic-bits.log.

- pictures-pentax-k10d-mixer-1-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-pentax-k10d-mixer-1-bits.log.

- pictures-pentax-k10d-mixer-2-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-pentax-k10d-mixer-2-bits.log.

- pictures-pentax-k10d-mixer-4-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-pentax-k10d-mixer-4-bits.log.

- pictures-pentax-k10d-mixer-8-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-pentax-k10d-mixer-8-bits.log.

- pictures-panasonic-lx7-off-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-panasonic-lx7-off-bits.log.

- pictures-panasonic-lx7-max-bits. Compared 30 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-panasonic-lx7-max-bits.log.

- pictures-panasonic-lx7-masked-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-panasonic-lx7-masked-bits.log.

- pictures-panasonic-lx7-agx-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-panasonic-lx7-agx-bits.log.

- pictures-panasonic-lx7-filmic-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-panasonic-lx7-filmic-bits.log.

- pictures-panasonic-lx7-mixer-1-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-panasonic-lx7-mixer-1-bits.log.

- pictures-panasonic-lx7-mixer-2-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-panasonic-lx7-mixer-2-bits.log.

- pictures-panasonic-lx7-mixer-4-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-panasonic-lx7-mixer-4-bits.log.

- pictures-panasonic-lx7-mixer-8-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-panasonic-lx7-mixer-8-bits.log.

- pictures-olympus-e10-off-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-olympus-e10-off-bits.log.

- pictures-olympus-e10-max-bits. Compared 30 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-olympus-e10-max-bits.log.

- pictures-olympus-e10-masked-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-olympus-e10-masked-bits.log.

- pictures-olympus-e10-agx-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-olympus-e10-agx-bits.log.

- pictures-olympus-e10-filmic-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-olympus-e10-filmic-bits.log.

- pictures-olympus-e10-mixer-1-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-olympus-e10-mixer-1-bits.log.

- pictures-olympus-e10-mixer-2-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-olympus-e10-mixer-2-bits.log.

- pictures-olympus-e10-mixer-4-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-olympus-e10-mixer-4-bits.log.

- pictures-olympus-e10-mixer-8-bits. Compared 29 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent [].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-olympus-e10-mixer-8-bits.log.

- base final-pictures dependency build. Exit 0 (0x00000000). Elapsed 0.44 s. Log D:/Dev-temp/luminexis/P8-44/target/final/final-pictures-base-cargo.jsonl.

- base final-pictures harness build 1. Exit 0 (0x00000000). Elapsed 2.63 s. Log D:/Dev-temp/luminexis/P8-44/target/final/final-pictures-base-build-1.log.

- final final-pictures dependency build. Exit 0 (0x00000000). Elapsed 0.44 s. Log D:/Dev-temp/luminexis/P8-44/target/final/final-pictures-final-cargo.jsonl.

- final final-pictures harness build 1. Exit 0 (0x00000000). Elapsed 2.88 s. Log D:/Dev-temp/luminexis/P8-44/target/final/final-pictures-final-build-1.log.

- pictures-d750-edge-repeat-gpu. Compared 2 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent ['export-031', 'export-2048']. export-031 whole exit 22 (0x00000016) P844_DE2000 pixels=2334381 max=0.551917718 at_or_over_0.5=2 P844_DISTANCE max_linear=0.000648245215 linear_pixels=9947 linear_depth=4 perceptual_depth=0 export-031 left-six exit 0 (0x00000000) P844_DE2000 pixels=7494 max=0.160436573 at_or_over_0.5=0 P844_DISTANCE max_linear=0.00016986765 linear_pixels=16 linear_depth=2 perceptual_depth=0 export-031 right-six exit 0 (0x00000000) P844_DE2000 pixels=7494 max=0.40511 at_or_over_0.5=0 P844_DISTANCE max_linear=0.000604644418 linear_pixels=3735 linear_depth=2 perceptual_depth=0 export-031 interior exit 22 (0x00000016) P844_DE2000 pixels=2326887 max=0.551917718 at_or_over_0.5=2 P844_DISTANCE max_linear=0.000648245215 linear_pixels=6212 linear_depth=4 perceptual_depth=0 export-2048 whole exit 22 (0x00000016) P844_DE2000 pixels=2801664 max=0.672158894 at_or_over_0.5=12 P844_DISTANCE max_linear=0.000680979341 linear_pixels=7274 linear_depth=4 perceptual_depth=2 export-2048 left-six exit 0 (0x00000000) P844_DE2000 pixels=8208 max=0.211580529 at_or_over_0.5=0 P844_DISTANCE max_linear=0.00022308901 linear_pixels=18 linear_depth=2 perceptual_depth=0 export-2048 right-six exit 0 (0x00000000) P844_DE2000 pixels=8208 max=0.174362305 at_or_over_0.5=0 P844_DISTANCE max_linear=6.56368211e-005 linear_pixels=13 linear_depth=2 perceptual_depth=0 export-2048 interior exit 22 (0x00000016) P844_DE2000 pixels=2793456 max=0.672158894 at_or_over_0.5=12 P844_DISTANCE max_linear=0.000680979341 linear_pixels=7261 linear_depth=4 perceptual_depth=2 Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-d750-edge-repeat-gpu.log.

- pictures-xt5-masked-export-only-gpu. Compared 1 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['0 (0x00000000)']}. Outside strict gate or absent ['export-full']. export-full whole exit 0 (0x00000000) P844_DE2000 pixels=39814656 max=0.00579250648 at_or_over_0.5=0 P844_DISTANCE max_linear=2.29775906e-005 linear_pixels=9 linear_depth=1779 perceptual_depth=0 export-full left-six exit 0 (0x00000000) P844_DE2000 pixels=30912 max=0.000394221087 at_or_over_0.5=0 P844_DISTANCE max_linear=2.35438347e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-full right-six exit 0 (0x00000000) P844_DE2000 pixels=30912 max=0.000453704751 at_or_over_0.5=0 P844_DISTANCE max_linear=3.21865082e-006 linear_pixels=0 linear_depth=0 perceptual_depth=0 export-full interior exit 0 (0x00000000) P844_DE2000 pixels=39783744 max=0.00579250648 at_or_over_0.5=0 P844_DISTANCE max_linear=2.29775906e-005 linear_pixels=9 linear_depth=1779 perceptual_depth=0 Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-xt5-masked-export-only-gpu.log.

- pictures-xt5-masked-export-only-fallback. Compared 0 frames. Exits {'left': ['0 (0x00000000)'], 'right': ['1 (0x00000001)']}. Outside strict gate or absent ['export-full: missing frame'].  Log D:/Dev-temp/luminexis/P8-44/target/final/pictures-xt5-masked-export-only-fallback.log.

- final p845_mask_probe dependency build. Exit 0 (0x00000000). Elapsed 85.24 s. Log D:/Dev-temp/luminexis/P8-44/target/final/p845_mask_probe-final-cargo.jsonl.

- final p845_mask_probe harness build 1. Exit 0 (0x00000000). Elapsed 1.94 s. Log D:/Dev-temp/luminexis/P8-44/target/final/p845_mask_probe-final-build-1.log.

- final-app-masked-route-d850 attempt 1. Exit 0 (0x00000000). MASK_PAINT fit hash=0c40aa14992615873044686ecf8cdebef9607f5aa6cfad0bbeae40aa8a169f18 gpu=true route=native MASK_PAINT zoom hash=44ef660ab4884db86834f0d4ea7898294479a97ce48eef42507938dbb1d07568 gpu=true route=native Native Export: backend=cpu fallback=invalid Shadows and highlights GPU extent MASK_PAINT export Saved Nikon_-_D850_-_14bit_14bit_compressed_(Lossless)_(3x2).tif Log D:/Dev-temp/luminexis/P8-44/target/final/final-app-masked-route-d850-1.log.

- final-app-masked-route-xt5 attempt 1. Exit 0 (0x00000000). MASK_PAINT fit hash=5aff5de650c6ad36735d8e675efc511b4a6eee899202648ce3603e49542ca6d3 gpu=true route=native MASK_PAINT zoom hash=ad88b4c51b0fcaf8c7dbc58a3fb71b8540f7bd2f637bd77c807b61a89cefdbe4 gpu=true route=native MASK_PAINT export Saved Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).tif Log D:/Dev-temp/luminexis/P8-44/target/final/final-app-masked-route-xt5-1.log.

- base verify-library dependency build. Exit 0 (0x00000000). Elapsed 0.66 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-base-cargo.jsonl.

- base verify-library harness build 1. Exit 0 (0x00000000). Elapsed 3.51 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-base-build-1.log.

- final verify-library dependency build. Exit 0 (0x00000000). Elapsed 0.64 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-final-cargo.jsonl.

- final verify-library harness build 1. Exit 0 (0x00000000). Elapsed 4.17 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-final-build-1.log.

- correctness-library-1 base. Exit 101 (0x00000065). LIB_TIME scan 1227.303 ScanReport { added: 69, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: false } LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e LIB_TIME thumbnails 3707.823 49 success 7 missing LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a LIB_TIME import 1464.489 ImportReport { imported: 69, duplicates: 0, cancelled: false, issues: [] } LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809 LIB_CANCEL scan ScanReport { added: 0, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: true } records=0 LIB_CANCEL import ImportReport { imported: 0, duplicates: 0, cancelled: true, issues: [] } records=0 LIB_UNREADABLE Err(Os { code: 32, kind: Uncategorized, message: "The process cannot access the file because it is being used by another process." }) records=0 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/correctness-library-1-base-1.log.

- correctness-library-1 final. Exit 101 (0x00000065). LIB_TIME scan 191.258 ScanReport { added: 69, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: false } LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e LIB_TIME thumbnails 1341.479 49 success 7 missing LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a LIB_TIME import 210.957 ImportReport { imported: 69, duplicates: 0, cancelled: false, issues: [] } LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809 LIB_CANCEL scan ScanReport { added: 0, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: true } records=0 LIB_CANCEL import ImportReport { imported: 0, duplicates: 0, cancelled: true, issues: [] } records=0 LIB_UNREADABLE Err(Os { code: 32, kind: Uncategorized, message: "The process cannot access the file because it is being used by another process." }) records=0 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/correctness-library-1-final-1.log.

- correctness-library-1 comparison. Match True. Base ['LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e', 'LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a', 'LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809']. Final ['LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e', 'LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a', 'LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809'].

- correctness-import-progress-1 base. Exit 0 (0x00000000). PROGRESS_END repaints=135 transitions=8 sent_cancel=false files=0 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/correctness-import-progress-1-base-1.log.

- correctness-import-progress-1 final. Exit 0 (0x00000000). PROGRESS_END repaints=13 transitions=5 sent_cancel=false files=0 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/correctness-import-progress-1-final-1.log.

- correctness-export-progress-1 base. Exit 0 (0x00000000). PROGRESS_END repaints=586 transitions=4 sent_cancel=false files=1 Normalized TIFF SHA-256 ['b74ea2f378051d5b3e2e482e99c1f57d3b7ba090ce561504e22a1758cbe8da6d']. Log D:/Dev-temp/luminexis/P8-44/target/final/correctness-export-progress-1-base-1.log.

- correctness-export-progress-1 final. Exit 0 (0x00000000). PROGRESS_END repaints=155 transitions=4 sent_cancel=false files=1 Normalized TIFF SHA-256 ['496fac2288b0e6c6eb66f114c5e86385e2c807ae8107be9009578da80c31342b']. Log D:/Dev-temp/luminexis/P8-44/target/final/correctness-export-progress-1-final-1.log.

- correctness-export-progress-1 comparison. Match False. Base ['b74ea2f378051d5b3e2e482e99c1f57d3b7ba090ce561504e22a1758cbe8da6d']. Final ['496fac2288b0e6c6eb66f114c5e86385e2c807ae8107be9009578da80c31342b'].

- correctness-cancel-tiff-1 base. Exit 0 (0x00000000). PROGRESS_END repaints=91 transitions=4 sent_cancel=true files=0 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/correctness-cancel-tiff-1-base-1.log.

- correctness-cancel-tiff-1 final. Exit 0 (0x00000000). PROGRESS_END repaints=79 transitions=4 sent_cancel=true files=0 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/correctness-cancel-tiff-1-final-1.log.

- base verify-library dependency build. Exit 0 (0x00000000). Elapsed 0.66 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-base-cargo.jsonl.

- base verify-library harness build 1. Exit 0 (0x00000000). Elapsed 3.12 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-base-build-1.log.

- final verify-library dependency build. Exit 0 (0x00000000). Elapsed 0.67 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-final-cargo.jsonl.

- final verify-library harness build 1. Exit 0 (0x00000000). Elapsed 3.34 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-final-build-1.log.

- correctness-library-writable-copy-1 base. Exit 1 (0x00000001). LIB_TIME scan 1213.153 ScanReport { added: 69, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: false } LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e LIB_TIME thumbnails 3693.561 49 success 7 missing LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a LIB_TIME import 1454.875 ImportReport { imported: 69, duplicates: 0, cancelled: false, issues: [] } LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809 LIB_CANCEL scan ScanReport { added: 0, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: true } records=0 LIB_CANCEL import ImportReport { imported: 0, duplicates: 0, cancelled: true, issues: [] } records=0 LIB_UNREADABLE Err(Os { code: 32, kind: Uncategorized, message: "The process cannot access the file because it is being used by another process." }) records=0 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/correctness-library-writable-copy-1-base-1.log.

- correctness-library-writable-copy-1 final. Exit 1 (0x00000001). LIB_TIME scan 189.134 ScanReport { added: 69, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: false } LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e LIB_TIME thumbnails 1295.889 49 success 7 missing LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a LIB_TIME import 214.545 ImportReport { imported: 69, duplicates: 0, cancelled: false, issues: [] } LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809 LIB_CANCEL scan ScanReport { added: 0, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: true } records=0 LIB_CANCEL import ImportReport { imported: 0, duplicates: 0, cancelled: true, issues: [] } records=0 LIB_UNREADABLE Err(Os { code: 32, kind: Uncategorized, message: "The process cannot access the file because it is being used by another process." }) records=0 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/correctness-library-writable-copy-1-final-1.log.

- correctness-library-writable-copy-1 comparison. Match True. Base ['LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e', 'LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a', 'LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809']. Final ['LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e', 'LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a', 'LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809'].

- correctness-export-progress-strip-replay-1 base. Exit 0 (0x00000000). PROGRESS_END repaints=597 transitions=4 sent_cancel=false files=1 Normalized TIFF SHA-256 ['d39f9bff3ab23916eae9bba080abebf9f38a8e5df3dd3e04ec6de5994c829249']. Log D:/Dev-temp/luminexis/P8-44/target/final/correctness-export-progress-strip-replay-1-base-1.log.

- correctness-export-progress-strip-replay-1 final. Exit 0 (0x00000000). PROGRESS_END repaints=151 transitions=4 sent_cancel=false files=1 Normalized TIFF SHA-256 ['380f1aaa2bb20f94abc93be44ed1d98af8ebf36f778e36e43492bb2ba93f497c']. Log D:/Dev-temp/luminexis/P8-44/target/final/correctness-export-progress-strip-replay-1-final-1.log.

- correctness-export-progress-strip-replay-1 strip check. {'bytes': [228723601, 228723602], 'tag_payload_differences': {269: ((140, '7488757c2812'), (141, '5cd4d20077db')), 306: ((20, '0e74d604b1c0'), (20, '247bb95e87fb')), 34675: ((9012, 'be48cf7592b5'), (9012, 'b6d0b03755e3'))}, 'first_original_byte_differences': [(4, 47, 48), (41867, 3, 10), (50901, 98, 102), (50902, 97, 105), (50903, 115, 110), (50904, 101, 97), (50905, 45, 108), (50906, 106, 45), (50907, 104, 110), (50908, 122, 49), (50909, 115, 105), (50910, 99, 119), (50911, 121, 51), (50912, 105, 116), (50913, 52, 102), (50914, 47, 119), (50915, 112, 47), (50916, 117, 112), (50917, 98, 117), (50918, 108, 98)], 'compressed_strip_sha256': ['bcc095ea34310a7ceb1fd1d4191f8524e321d0e65ba5aaca3ebf1c5d77a29f4f', 'bcc095ea34310a7ceb1fd1d4191f8524e321d0e65ba5aaca3ebf1c5d77a29f4f'], 'uncompressed_strip_sha256': ['61e9eabd49c1002f1c6a3cf24299c795c0ed7eac9651d19e82fcfc73a384983b', '61e9eabd49c1002f1c6a3cf24299c795c0ed7eac9651d19e82fcfc73a384983b']}.

- correctness-export-progress-strip-replay-1 comparison. Match False. Base ['d39f9bff3ab23916eae9bba080abebf9f38a8e5df3dd3e04ec6de5994c829249']. Final ['380f1aaa2bb20f94abc93be44ed1d98af8ebf36f778e36e43492bb2ba93f497c'].

- base verify-library dependency build. Exit 0 (0x00000000). Elapsed 0.66 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-base-cargo.jsonl.

- base verify-library harness build 1. Exit 0 (0x00000000). Elapsed 3.29 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-base-build-1.log.

- final verify-library dependency build. Exit 0 (0x00000000). Elapsed 0.66 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-final-cargo.jsonl.

- final verify-library harness build 1. Exit 0 (0x00000000). Elapsed 3.29 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-final-build-1.log.

- correctness-library-change-rollback-1 base. Exit 0 (0x00000000). LIB_TIME scan 1233.503 ScanReport { added: 69, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: false } LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e LIB_TIME thumbnails 3653.304 49 success 7 missing LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a LIB_TIME import 1482.019 ImportReport { imported: 69, duplicates: 0, cancelled: false, issues: [] } LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809 LIB_CANCEL scan ScanReport { added: 0, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: true } records=0 LIB_CANCEL import ImportReport { imported: 0, duplicates: 0, cancelled: true, issues: [] } records=0 LIB_UNREADABLE Err(Os { code: 32, kind: Uncategorized, message: "The process cannot access the file because it is being used by another process." }) records=0 LIB_CHANGED_DURING Err("File changed during scan") records=0 LIB_CHANGED hash_match=true record_size=48382641 bytes=48382641 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/correctness-library-change-rollback-1-base-1.log.

- correctness-library-change-rollback-1 final. Exit 0 (0x00000000). LIB_TIME scan 204.735 ScanReport { added: 69, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: false } LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e LIB_TIME thumbnails 1321.584 49 success 7 missing LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a LIB_TIME import 209.480 ImportReport { imported: 69, duplicates: 0, cancelled: false, issues: [] } LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809 LIB_CANCEL scan ScanReport { added: 0, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: true } records=0 LIB_CANCEL import ImportReport { imported: 0, duplicates: 0, cancelled: true, issues: [] } records=0 LIB_UNREADABLE Err(Os { code: 32, kind: Uncategorized, message: "The process cannot access the file because it is being used by another process." }) records=0 LIB_CHANGED_DURING Err("File changed during scan") records=0 LIB_CHANGED hash_match=true record_size=48382641 bytes=48382641 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/correctness-library-change-rollback-1-final-1.log.

- correctness-library-change-rollback-1 comparison. Match True. Base ['LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e', 'LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a', 'LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809']. Final ['LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e', 'LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a', 'LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809'].

- correctness-export-progress-same-destination-1 base. Exit 0 (0x00000000). PROGRESS_END repaints=593 transitions=4 sent_cancel=false files=1 Normalized TIFF SHA-256 ['358de83fca7118d2f67116ec8f818cb11dfd6e54e208347eb6b05b0ed53aebe2']. Log D:/Dev-temp/luminexis/P8-44/target/final/correctness-export-progress-same-destination-1-base-1.log.

- correctness-export-progress-same-destination-1 final. Exit 0 (0x00000000). PROGRESS_END repaints=160 transitions=4 sent_cancel=false files=1 Normalized TIFF SHA-256 ['358de83fca7118d2f67116ec8f818cb11dfd6e54e208347eb6b05b0ed53aebe2']. Log D:/Dev-temp/luminexis/P8-44/target/final/correctness-export-progress-same-destination-1-final-1.log.

- correctness-export-progress-same-destination-1 strip check. {'bytes': [228723589, 228723589], 'tag_payload_differences': {306: ((20, 'ff3d03c5b9c0'), (20, '7eb44fd4dc03')), 34675: ((9012, '4a83f0a348a7'), (9012, '1fbb9bb151c8'))}, 'first_original_byte_differences': [(41867, 1, 8), (63749, 50, 56)], 'compressed_strip_sha256': ['bcc095ea34310a7ceb1fd1d4191f8524e321d0e65ba5aaca3ebf1c5d77a29f4f', 'bcc095ea34310a7ceb1fd1d4191f8524e321d0e65ba5aaca3ebf1c5d77a29f4f'], 'uncompressed_strip_sha256': ['61e9eabd49c1002f1c6a3cf24299c795c0ed7eac9651d19e82fcfc73a384983b', '61e9eabd49c1002f1c6a3cf24299c795c0ed7eac9651d19e82fcfc73a384983b']}.

- correctness-export-progress-same-destination-1 comparison. Match True. Base ['358de83fca7118d2f67116ec8f818cb11dfd6e54e208347eb6b05b0ed53aebe2']. Final ['358de83fca7118d2f67116ec8f818cb11dfd6e54e208347eb6b05b0ed53aebe2'].

- base develop dependency build. Exit 0 (0x00000000). Elapsed 0.43 s. Log D:/Dev-temp/luminexis/P8-44/target/final/develop-base-cargo.jsonl.

- base develop harness build 1. Exit 1 (0x00000001). Elapsed 0.58 s. Log D:/Dev-temp/luminexis/P8-44/target/final/develop-base-build-1.log.

- base develop dependency build. Exit 0 (0x00000000). Elapsed 0.42 s. Log D:/Dev-temp/luminexis/P8-44/target/final/develop-base-cargo.jsonl.

- base develop harness build 1. Exit 0 (0x00000000). Elapsed 2.41 s. Log D:/Dev-temp/luminexis/P8-44/target/final/develop-base-build-1.log.

- final p845_gpu_warm dependency build. Exit 0 (0x00000000). Elapsed 0.43 s. Log D:/Dev-temp/luminexis/P8-44/target/final/p845_gpu_warm-final-cargo.jsonl.

- final p845_gpu_warm harness build 1. Exit 0 (0x00000000). Elapsed 1.43 s. Log D:/Dev-temp/luminexis/P8-44/target/final/p845_gpu_warm-final-build-1.log.

- base isolated demosaic build. Exit 0 (0x00000000). Elapsed 0.71 s. Log D:/Dev-temp/luminexis/P8-44/target/final/demosaic-build-base.log.

- base D750 CPU demosaic. [{"status": "noisy", "accounting": "CPU demosaic call; fixture I/O and zero-fill outside interval", "ns": {"dt": {"min": 40091000, "median": 54307000, "max": 60163000}, "lx": {"min": 30255700, "median": 33952900, "max": 40577300}}}, {"status": "blocked", "reason": "CPU remained busy for 20 minutes"}]. Log D:/Dev-temp/luminexis/P8-44/target/final/r6-demosaic-base-d750.log.

- base develop dependency build. Exit 0 (0x00000000). Elapsed 0.40 s. Log D:/Dev-temp/luminexis/P8-44/target/final/develop-base-cargo.jsonl.

- base develop harness build 1. Exit 0 (0x00000000). Elapsed 2.02 s. Log D:/Dev-temp/luminexis/P8-44/target/final/develop-base-build-1.log.

- final p845_gpu_warm dependency build. Exit 0 (0x00000000). Elapsed 0.37 s. Log D:/Dev-temp/luminexis/P8-44/target/final/p845_gpu_warm-final-cargo.jsonl.

- final p845_gpu_warm harness build 1. Exit 0 (0x00000000). Elapsed 1.06 s. Log D:/Dev-temp/luminexis/P8-44/target/final/p845_gpu_warm-final-build-1.log.

- base-app-release, attempt 1. Exit 101 (0x00000065). 61.73 s.  Log D:/Dev-temp/luminexis/P8-44/target/final/base-app-release-1.log.

- base-app-release, attempt 2. Exit 0 (0x00000000). 63.28 s.  Log D:/Dev-temp/luminexis/P8-44/target/final/base-app-release-2.log.

- final-app-release, attempt 1. Exit 101 (0x00000065). 61.37 s.  Log D:/Dev-temp/luminexis/P8-44/target/final/final-app-release-1.log.

- app-d750-cpu-bench-latency, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 333.2}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-latency-base-1-1.log.

- app-d750-cpu-bench-latency, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 312.5}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-latency-base-2-1.log.

- app-d750-cpu-bench-latency, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 311.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-latency-base-3-1.log.

- app-d750-cpu-bench-latency, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 317.3}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-latency-base-4-1.log.

- app-d750-cpu-bench-latency, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 323.6}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-latency-base-5-1.log.

- app-d750-cpu-bench-latency summary. Five-run min/median/max ms {'base': {'open': [311.7, 317.3, 333.2]}}.

- app-d750-cpu-bench-interaction, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 25.3, 'mixer': 137.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-interaction-base-1-1.log.

- app-d750-cpu-bench-interaction, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 25.8, 'mixer': 138.1}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-interaction-base-2-1.log.

- app-d750-cpu-bench-interaction, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 25.4, 'mixer': 136.2}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-interaction-base-3-1.log.

- app-d750-cpu-bench-interaction, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 25.6, 'mixer': 135.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-interaction-base-4-1.log.

- app-d750-cpu-bench-interaction, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 25.6, 'mixer': 138.1}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-interaction-base-5-1.log.

- app-d750-cpu-bench-interaction summary. Five-run min/median/max ms {'base': {'exposure': [25.3, 25.6, 25.8], 'mixer': [135.4, 137.7, 138.1]}}.

- app-d750-cpu-bench-zoom, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 120.73}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-zoom-base-1-1.log.

- app-d750-cpu-bench-zoom, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 119.3}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-zoom-base-2-1.log.

- app-d750-cpu-bench-zoom, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 122.09}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-zoom-base-3-1.log.

- app-d750-cpu-bench-zoom, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 120.35}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-zoom-base-4-1.log.

- app-d750-cpu-bench-zoom, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 140.16}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-zoom-base-5-1.log.

- app-d750-cpu-bench-zoom summary. Five-run min/median/max ms {'base': {'zoom': [119.3, 120.73, 140.16]}}.

- app-d750-cpu-bench-loupe, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 61.01}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-loupe-base-1-1.log.

- app-d750-cpu-bench-loupe, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 70.28}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-loupe-base-2-1.log.

- app-d750-cpu-bench-loupe, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 56.79}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-loupe-base-3-1.log.

- app-d750-cpu-bench-loupe, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 56.47}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-loupe-base-4-1.log.

- app-d750-cpu-bench-loupe, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 61.38}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-loupe-base-5-1.log.

- app-d750-cpu-bench-loupe summary. Five-run min/median/max ms {'base': {'loupe': [56.47, 61.01, 70.28]}}.

- app-d750-cpu-bench-export, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 998.75}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-export-base-1-1.log.

- app-d750-cpu-bench-export, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1050.36}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-export-base-2-1.log.

- app-d750-cpu-bench-export, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 980.39}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-export-base-3-1.log.

- app-d750-cpu-bench-export, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1007.69}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-export-base-4-1.log.

- app-d750-cpu-bench-export, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 997.77}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-export-base-5-1.log.

- app-d750-cpu-bench-export summary. Five-run min/median/max ms {'base': {'jpeg': [980.39, 998.75, 1050.36]}}.

- app-d750-gpu-bench-latency, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 378.8}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-base-1-1.log.

- app-d750-gpu-bench-latency, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 360.6}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-base-2-1.log.

- app-d750-gpu-bench-latency, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 373.0}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-base-3-1.log.

- app-d750-gpu-bench-latency, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 376.0}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-base-4-1.log.

- app-d750-gpu-bench-latency, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 378.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-base-5-1.log.

- app-d750-gpu-bench-latency summary. Five-run min/median/max ms {'base': {'open': [360.6, 376.0, 378.8]}}.

- base verify-library dependency build. Exit 0 (0x00000000). Elapsed 96.14 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-base-cargo.jsonl.

- base verify-library harness build 1. Exit 0 (0x00000000). Elapsed 2.99 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-base-build-1.log.

- final verify-library dependency build. Exit 0 (0x00000000). Elapsed 85.20 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-final-cargo.jsonl.

- final verify-library harness build 1. Exit 0 (0x00000000). Elapsed 3.05 s. Log D:/Dev-temp/luminexis/P8-44/target/final/verify-library-final-build-1.log.

- speed-library-1 base. Exit 0 (0x00000000). LIB_TIME scan 1502.710 ScanReport { added: 69, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: false } LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e LIB_TIME thumbnails 3911.237 49 success 7 missing LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a LIB_TIME import 1630.026 ImportReport { imported: 69, duplicates: 0, cancelled: false, issues: [] } LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/speed-library-1-base-1.log.

- speed-library-1 final. Exit 0 (0x00000000). LIB_TIME scan 199.086 ScanReport { added: 69, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: false } LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e LIB_TIME thumbnails 1103.387 49 success 7 missing LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a LIB_TIME import 221.091 ImportReport { imported: 69, duplicates: 0, cancelled: false, issues: [] } LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/speed-library-1-final-1.log.

- speed-library-1 comparison. Match True. Base ['LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e', 'LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a', 'LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809']. Final ['LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e', 'LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a', 'LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809'].

- speed-library-2 final. Exit 0 (0x00000000). LIB_TIME scan 203.128 ScanReport { added: 69, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: false } LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e LIB_TIME thumbnails 1107.277 49 success 7 missing LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a LIB_TIME import 232.468 ImportReport { imported: 69, duplicates: 0, cancelled: false, issues: [] } LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/speed-library-2-final-1.log.

- speed-library-2 base. Exit 0 (0x00000000). LIB_TIME scan 1291.200 ScanReport { added: 69, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: false } LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e LIB_TIME thumbnails 3762.897 49 success 7 missing LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a LIB_TIME import 1613.760 ImportReport { imported: 69, duplicates: 0, cancelled: false, issues: [] } LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/speed-library-2-base-1.log.

- speed-library-2 comparison. Match True. Base ['LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e', 'LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a', 'LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809']. Final ['LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e', 'LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a', 'LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809'].

- speed-library-3 base. Exit 0 (0x00000000). LIB_TIME scan 1303.893 ScanReport { added: 69, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: false } LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e LIB_TIME thumbnails 3806.044 49 success 7 missing LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a LIB_TIME import 1659.835 ImportReport { imported: 69, duplicates: 0, cancelled: false, issues: [] } LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/speed-library-3-base-1.log.

- speed-library-3 final. Exit 0 (0x00000000). LIB_TIME scan 206.624 ScanReport { added: 69, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: false } LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e LIB_TIME thumbnails 1104.120 49 success 7 missing LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a LIB_TIME import 238.189 ImportReport { imported: 69, duplicates: 0, cancelled: false, issues: [] } LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/speed-library-3-final-1.log.

- speed-library-3 comparison. Match True. Base ['LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e', 'LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a', 'LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809']. Final ['LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e', 'LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a', 'LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809'].

- speed-library-4 final. Exit 0 (0x00000000). LIB_TIME scan 204.079 ScanReport { added: 69, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: false } LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e LIB_TIME thumbnails 1099.005 49 success 7 missing LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a LIB_TIME import 227.454 ImportReport { imported: 69, duplicates: 0, cancelled: false, issues: [] } LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/speed-library-4-final-1.log.

- speed-library-4 base. Exit 0 (0x00000000). LIB_TIME scan 1313.922 ScanReport { added: 69, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: false } LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e LIB_TIME thumbnails 3801.526 49 success 7 missing LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a LIB_TIME import 1651.608 ImportReport { imported: 69, duplicates: 0, cancelled: false, issues: [] } LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/speed-library-4-base-1.log.

- speed-library-4 comparison. Match True. Base ['LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e', 'LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a', 'LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809']. Final ['LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e', 'LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a', 'LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809'].

- speed-library-5 base. Exit 0 (0x00000000). LIB_TIME scan 1305.982 ScanReport { added: 69, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: false } LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e LIB_TIME thumbnails 3793.749 49 success 7 missing LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a LIB_TIME import 1674.112 ImportReport { imported: 69, duplicates: 0, cancelled: false, issues: [] } LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/speed-library-5-base-1.log.

- speed-library-5 final. Exit 0 (0x00000000). LIB_TIME scan 201.885 ScanReport { added: 69, removed: 0, modified: 0, moved: 0, unchanged: 0, cancelled: false } LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e LIB_TIME thumbnails 1096.836 49 success 7 missing LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a LIB_TIME import 235.203 ImportReport { imported: 69, duplicates: 0, cancelled: false, issues: [] } LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809 Normalized TIFF SHA-256 []. Log D:/Dev-temp/luminexis/P8-44/target/final/speed-library-5-final-1.log.

- speed-library-5 comparison. Match True. Base ['LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e', 'LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a', 'LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809']. Final ['LIB_HASH scan f4802d007aa106778b642b281fd1a28294f4b57a1b59ffae7a63d17fbd140e3e', 'LIB_HASH thumbnails bf33042db3c52b75bd28d1f3aec63f3ca77ead4b3c76b9376a1d4b3509d2f08a', 'LIB_HASH import b4c5654baa60ad06700089974f909ebeb95032ad7f8c3c1c208ff5b375667809'].

- base isolated demosaic build. Exit 0 (0x00000000). Elapsed 0.22 s. Log D:/Dev-temp/luminexis/P8-44/target/final/demosaic-build-base.log.

- base D750 CPU demosaic attempt 1. {"status": "noisy", "accounting": "CPU demosaic call; fixture I/O and zero-fill outside interval", "ns": {"dt": {"min": 35140000, "median": 39493000, "max": 46563000}, "lx": {"min": 25325500, "median": 28556900, "max": 32629700}}}. Log D:/Dev-temp/luminexis/P8-44/target/final/r6-demosaic-base-d750.log.

- base D750 CPU demosaic attempt 2. {"status": "noisy", "accounting": "CPU demosaic call; fixture I/O and zero-fill outside interval", "ns": {"dt": {"min": 39719000, "median": 42409000, "max": 43989000}, "lx": {"min": 27045100, "median": 29795100, "max": 31834700}}}. Log D:/Dev-temp/luminexis/P8-44/target/final/r6-demosaic-base-d750.log.

- base D750 CPU demosaic. [{"status": "noisy", "accounting": "CPU demosaic call; fixture I/O and zero-fill outside interval", "ns": {"dt": {"min": 35140000, "median": 39493000, "max": 46563000}, "lx": {"min": 25325500, "median": 28556900, "max": 32629700}}}, {"status": "noisy", "accounting": "CPU demosaic call; fixture I/O and zero-fill outside interval", "ns": {"dt": {"min": 39719000, "median": 42409000, "max": 43989000}, "lx": {"min": 27045100, "median": 29795100, "max": 31834700}}}]. Log D:/Dev-temp/luminexis/P8-44/target/final/r6-demosaic-base-d750.log.

- base XT5 CPU demosaic attempt 1. {"status": "verified measurement", "accounting": "CPU demosaic call; fixture I/O and zero-fill outside interval", "ns": {"dt": {"min": 133496000, "median": 141577000, "max": 148973000}, "lx": {"min": 187957900, "median": 190868400, "max": 201485400}}}. Log D:/Dev-temp/luminexis/P8-44/target/final/r6-demosaic-base-xt5.log.

- base XT5 CPU demosaic. [{"status": "verified measurement", "accounting": "CPU demosaic call; fixture I/O and zero-fill outside interval", "ns": {"dt": {"min": 133496000, "median": 141577000, "max": 148973000}, "lx": {"min": 187957900, "median": 190868400, "max": 201485400}}}]. Log D:/Dev-temp/luminexis/P8-44/target/final/r6-demosaic-base-xt5.log.

- final isolated demosaic build. Exit 0 (0x00000000). Elapsed 0.64 s. Log D:/Dev-temp/luminexis/P8-44/target/final/demosaic-build-final.log.

- final D750 CPU demosaic attempt 1. {"status": "noisy", "accounting": "CPU demosaic call; fixture I/O and zero-fill outside interval", "ns": {"dt": {"min": 39234000, "median": 41140000, "max": 45392000}, "lx": {"min": 26703300, "median": 30340600, "max": 33554500}}}. Log D:/Dev-temp/luminexis/P8-44/target/final/r6-demosaic-final-d750.log.

- final D750 CPU demosaic attempt 2. {"status": "noisy", "accounting": "CPU demosaic call; fixture I/O and zero-fill outside interval", "ns": {"dt": {"min": 35908000, "median": 39565000, "max": 50051000}, "lx": {"min": 26426200, "median": 28980400, "max": 30607900}}}. Log D:/Dev-temp/luminexis/P8-44/target/final/r6-demosaic-final-d750.log.

- final D750 CPU demosaic. [{"status": "noisy", "accounting": "CPU demosaic call; fixture I/O and zero-fill outside interval", "ns": {"dt": {"min": 39234000, "median": 41140000, "max": 45392000}, "lx": {"min": 26703300, "median": 30340600, "max": 33554500}}}, {"status": "noisy", "accounting": "CPU demosaic call; fixture I/O and zero-fill outside interval", "ns": {"dt": {"min": 35908000, "median": 39565000, "max": 50051000}, "lx": {"min": 26426200, "median": 28980400, "max": 30607900}}}]. Log D:/Dev-temp/luminexis/P8-44/target/final/r6-demosaic-final-d750.log.

- final XT5 CPU demosaic attempt 1. {"status": "verified measurement", "accounting": "CPU demosaic call; fixture I/O and zero-fill outside interval", "ns": {"dt": {"min": 131513000, "median": 138366000, "max": 147537000}, "lx": {"min": 145070900, "median": 150716500, "max": 160098000}}}. Log D:/Dev-temp/luminexis/P8-44/target/final/r6-demosaic-final-xt5.log.

- final XT5 CPU demosaic. [{"status": "verified measurement", "accounting": "CPU demosaic call; fixture I/O and zero-fill outside interval", "ns": {"dt": {"min": 131513000, "median": 138366000, "max": 147537000}, "lx": {"min": 145070900, "median": 150716500, "max": 160098000}}}]. Log D:/Dev-temp/luminexis/P8-44/target/final/r6-demosaic-final-xt5.log.

- final-app-release, attempt 1. Exit 0 (0x00000000). 76.29 s.  Log D:/Dev-temp/luminexis/P8-44/target/final/final-app-release-1.log.

- app-d750-cpu-bench-latency, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 392.0}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-latency-base-1-1.log.

- app-d750-cpu-bench-latency, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 231.0}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-latency-final-1-1.log.

- app-d750-cpu-bench-latency, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 228.3}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-latency-final-2-1.log.

- app-d750-cpu-bench-latency, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 323.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-latency-base-2-1.log.

- app-d750-cpu-bench-latency, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 320.5}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-latency-base-3-1.log.

- app-d750-cpu-bench-latency, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 226.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-latency-final-3-1.log.

- app-d750-cpu-bench-latency, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 231.5}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-latency-final-4-1.log.

- app-d750-cpu-bench-latency, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 317.6}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-latency-base-4-1.log.

- app-d750-cpu-bench-latency, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 323.0}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-latency-base-5-1.log.

- app-d750-cpu-bench-latency, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 235.8}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-latency-final-5-1.log.

- app-d750-cpu-bench-latency summary. Five-run min/median/max ms {'base': {'open': [317.6, 323.0, 392.0]}, 'final': {'open': [226.7, 231.0, 235.8]}}.

- app-d750-cpu-bench-interaction, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 25.5, 'mixer': 137.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-interaction-base-1-1.log.

- app-d750-cpu-bench-interaction, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 20.9, 'mixer': 69.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-interaction-final-1-1.log.

- app-d750-cpu-bench-interaction, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 20.2, 'mixer': 70.3}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-interaction-final-2-1.log.

- app-d750-cpu-bench-interaction, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 25.2, 'mixer': 135.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-interaction-base-2-1.log.

- app-d750-cpu-bench-interaction, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 25.3, 'mixer': 136.2}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-interaction-base-3-1.log.

- app-d750-cpu-bench-interaction, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 20.8, 'mixer': 72.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-interaction-final-3-1.log.

- app-d750-cpu-bench-interaction, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 20.6, 'mixer': 70.6}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-interaction-final-4-1.log.

- app-d750-cpu-bench-interaction, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 26.2, 'mixer': 138.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-interaction-base-4-1.log.

- app-d750-cpu-bench-interaction, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 26.1, 'mixer': 139.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-interaction-base-5-1.log.

- app-d750-cpu-bench-interaction, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 20.9, 'mixer': 70.2}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-interaction-final-5-1.log.

- app-d750-cpu-bench-interaction summary. Five-run min/median/max ms {'base': {'exposure': [25.2, 25.5, 26.2], 'mixer': [135.7, 137.4, 139.4]}, 'final': {'exposure': [20.2, 20.8, 20.9], 'mixer': [69.7, 70.3, 72.4]}}.

- app-d750-cpu-bench-zoom, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 121.28}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-zoom-base-1-1.log.

- app-d750-cpu-bench-zoom, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 103.29}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-zoom-final-1-1.log.

- app-d750-cpu-bench-zoom, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 99.62}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-zoom-final-2-1.log.

- app-d750-cpu-bench-zoom, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 119.4}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-zoom-base-2-1.log.

- app-d750-cpu-bench-zoom, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 120.63}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-zoom-base-3-1.log.

- app-d750-cpu-bench-zoom, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 99.23}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-zoom-final-3-1.log.

- app-d750-cpu-bench-zoom, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 100.83}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-zoom-final-4-1.log.

- app-d750-cpu-bench-zoom, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 121.59}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-zoom-base-4-1.log.

- app-d750-cpu-bench-zoom, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 119.84}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-zoom-base-5-1.log.

- app-d750-cpu-bench-zoom, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 100.62}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-zoom-final-5-1.log.

- app-d750-cpu-bench-zoom summary. Five-run min/median/max ms {'base': {'zoom': [119.4, 120.63, 121.59]}, 'final': {'zoom': [99.23, 100.62, 103.29]}}.

- app-d750-cpu-bench-loupe, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 55.87}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-loupe-base-1-1.log.

- app-d750-cpu-bench-loupe, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 50.7}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-loupe-final-1-1.log.

- app-d750-cpu-bench-loupe, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 50.05}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-loupe-final-2-1.log.

- app-d750-cpu-bench-loupe, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 58.95}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-loupe-base-2-1.log.

- app-d750-cpu-bench-loupe, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 61.29}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-loupe-base-3-1.log.

- app-d750-cpu-bench-loupe, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 47.58}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-loupe-final-3-1.log.

- app-d750-cpu-bench-loupe, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 49.27}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-loupe-final-4-1.log.

- app-d750-cpu-bench-loupe, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 56.86}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-loupe-base-4-1.log.

- app-d750-cpu-bench-loupe, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 57.05}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-loupe-base-5-1.log.

- app-d750-cpu-bench-loupe, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 50.29}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-loupe-final-5-1.log.

- app-d750-cpu-bench-loupe summary. Five-run min/median/max ms {'base': {'loupe': [55.87, 57.05, 61.29]}, 'final': {'loupe': [47.58, 50.05, 50.7]}}.

- app-d750-cpu-bench-export, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1003.64}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-export-base-1-1.log.

- app-d750-cpu-bench-export, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 880.56}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-export-final-1-1.log.

- app-d750-cpu-bench-export, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 878.35}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-export-final-2-1.log.

- app-d750-cpu-bench-export, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 990.13}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-export-base-2-1.log.

- app-d750-cpu-bench-export, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 988.21}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-export-base-3-1.log.

- app-d750-cpu-bench-export, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 866.12}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-export-final-3-1.log.

- app-d750-cpu-bench-export, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 880.57}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-export-final-4-1.log.

- app-d750-cpu-bench-export, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1002.21}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-export-base-4-1.log.

- app-d750-cpu-bench-export, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 991.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-export-base-5-1.log.

- app-d750-cpu-bench-export, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 879.69}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-cpu-bench-export-final-5-1.log.

- app-d750-cpu-bench-export summary. Five-run min/median/max ms {'base': {'jpeg': [988.21, 991.4, 1003.64]}, 'final': {'jpeg': [866.12, 879.69, 880.57]}}.

- app-d750-gpu-bench-latency, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 406.8}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-base-1-1.log.

- app-d750-gpu-bench-latency, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 401.6}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-final-1-1.log.

- app-d750-gpu-bench-latency, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 344.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-final-2-1.log.

- app-d750-gpu-bench-latency, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 385.1}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-base-2-1.log.

- app-d750-gpu-bench-latency, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 370.9}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-base-3-1.log.

- app-d750-gpu-bench-latency, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 395.1}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-final-3-1.log.

- app-d750-gpu-bench-latency, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 329.6}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-final-4-1.log.

- app-d750-gpu-bench-latency, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 392.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-base-4-1.log.

- app-d750-gpu-bench-latency, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 392.9}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-base-5-1.log.

- app-d750-gpu-bench-latency, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 388.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-final-5-1.log.

- app-d750-gpu-bench-latency summary. Five-run min/median/max ms {'base': {'open': [370.9, 392.7, 406.8]}, 'final': {'open': [329.6, 388.7, 401.6]}}.

- app-d750-gpu-bench-interaction, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 22.6, 'mixer': 135.9}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-base-1-1.log.

- app-d750-gpu-bench-interaction, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 18.4, 'mixer': 70.1}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-final-1-1.log.

- app-d750-gpu-bench-interaction, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 19.4, 'mixer': 70.0}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-final-2-1.log.

- app-d750-gpu-bench-interaction, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 23.1, 'mixer': 132.9}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-base-2-1.log.

- app-d750-gpu-bench-interaction, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 23.1, 'mixer': 133.9}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-base-3-1.log.

- app-d750-gpu-bench-interaction, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 18.9, 'mixer': 69.2}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-final-3-1.log.

- app-d750-gpu-bench-interaction, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 18.6, 'mixer': 69.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-final-4-1.log.

- app-d750-gpu-bench-interaction, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 22.8, 'mixer': 134.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-base-4-1.log.

- app-d750-gpu-bench-interaction, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 23.3, 'mixer': 135.3}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-base-5-1.log.

- app-d750-gpu-bench-interaction, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 19.0, 'mixer': 69.0}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-final-5-1.log.

- app-d750-gpu-bench-interaction summary. Five-run min/median/max ms {'base': {'exposure': [22.6, 23.1, 23.3], 'mixer': [132.9, 134.4, 135.9]}, 'final': {'exposure': [18.4, 18.9, 19.4], 'mixer': [69.0, 69.4, 70.1]}}.

- app-d750-gpu-bench-zoom, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 117.04}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-base-1-1.log.

- app-d750-gpu-bench-zoom, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 94.84}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-final-1-1.log.

- app-d750-gpu-bench-zoom, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 99.31}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-final-2-1.log.

- app-d750-gpu-bench-zoom, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 115.64}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-base-2-1.log.

- app-d750-gpu-bench-zoom, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 117.55}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-base-3-1.log.

- app-d750-gpu-bench-zoom, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 97.53}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-final-3-1.log.

- app-d750-gpu-bench-zoom, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 94.18}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-final-4-1.log.

- app-d750-gpu-bench-zoom, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 117.16}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-base-4-1.log.

- app-d750-gpu-bench-zoom, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 116.65}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-base-5-1.log.

- app-d750-gpu-bench-zoom, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 95.61}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-final-5-1.log.

- app-d750-gpu-bench-zoom summary. Five-run min/median/max ms {'base': {'zoom': [115.64, 117.04, 117.55]}, 'final': {'zoom': [94.18, 95.61, 99.31]}}.

- app-d750-gpu-bench-loupe, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 54.04}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-base-1-1.log.

- app-d750-gpu-bench-loupe, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 45.23}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-final-1-1.log.

- app-d750-gpu-bench-loupe, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 46.35}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-final-2-1.log.

- app-d750-gpu-bench-loupe, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 54.96}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-base-2-1.log.

- app-d750-gpu-bench-loupe, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 53.4}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-base-3-1.log.

- app-d750-gpu-bench-loupe, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 45.15}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-final-3-1.log.

- app-d750-gpu-bench-loupe, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 45.52}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-final-4-1.log.

- app-d750-gpu-bench-loupe, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 53.13}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-base-4-1.log.

- app-d750-gpu-bench-loupe, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 54.08}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-base-5-1.log.

- app-d750-gpu-bench-loupe, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 46.62}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-final-5-1.log.

- app-d750-gpu-bench-loupe summary. Five-run min/median/max ms {'base': {'loupe': [53.13, 54.04, 54.96]}, 'final': {'loupe': [45.15, 45.52, 46.62]}}.

- app-d750-gpu-bench-export, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 968.99}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-base-1-1.log.

- app-d750-gpu-bench-export, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 800.39}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-final-1-1.log.

- app-d750-gpu-bench-export, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 799.98}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-final-2-1.log.

- app-d750-gpu-bench-export, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 957.26}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-base-2-1.log.

- app-d750-gpu-bench-export, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 961.56}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-base-3-1.log.

- app-d750-gpu-bench-export, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 786.56}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-final-3-1.log.

- app-d750-gpu-bench-export, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 790.87}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-final-4-1.log.

- app-d750-gpu-bench-export, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 976.79}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-base-4-1.log.

- app-d750-gpu-bench-export, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 991.38}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-base-5-1.log.

- app-d750-gpu-bench-export, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 807.52}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-final-5-1.log.

- app-d750-gpu-bench-export summary. Five-run min/median/max ms {'base': {'jpeg': [957.26, 968.99, 991.38]}, 'final': {'jpeg': [786.56, 799.98, 807.52]}}.

- app-d850-cpu-bench-latency, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 517.8}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-latency-base-1-1.log.

- app-d850-cpu-bench-latency, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 344.3}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-latency-final-1-1.log.

- app-d850-cpu-bench-latency, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 345.6}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-latency-final-2-1.log.

- app-d850-cpu-bench-latency, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 524.9}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-latency-base-2-1.log.

- app-d850-cpu-bench-latency, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 509.1}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-latency-base-3-1.log.

- app-d850-cpu-bench-latency, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 347.8}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-latency-final-3-1.log.

- app-d850-cpu-bench-latency, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 353.5}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-latency-final-4-1.log.

- app-d850-cpu-bench-latency, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 505.9}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-latency-base-4-1.log.

- app-d850-cpu-bench-latency, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 511.5}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-latency-base-5-1.log.

- app-d850-cpu-bench-latency, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 338.9}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-latency-final-5-1.log.

- app-d850-cpu-bench-latency summary. Five-run min/median/max ms {'base': {'open': [505.9, 511.5, 524.9]}, 'final': {'open': [338.9, 345.6, 353.5]}}.

- app-d850-cpu-bench-interaction, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 26.1, 'mixer': 135.8}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-interaction-base-1-1.log.

- app-d850-cpu-bench-interaction, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 20.4, 'mixer': 68.8}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-interaction-final-1-1.log.

- app-d850-cpu-bench-interaction, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 20.7, 'mixer': 68.8}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-interaction-final-2-1.log.

- app-d850-cpu-bench-interaction, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 26.9, 'mixer': 135.3}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-interaction-base-2-1.log.

- app-d850-cpu-bench-interaction, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 25.9, 'mixer': 135.1}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-interaction-base-3-1.log.

- app-d850-cpu-bench-interaction, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 20.8, 'mixer': 70.2}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-interaction-final-3-1.log.

- app-d850-cpu-bench-interaction, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 21.1, 'mixer': 69.2}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-interaction-final-4-1.log.

- app-d850-cpu-bench-interaction, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 26.6, 'mixer': 133.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-interaction-base-4-1.log.

- app-d850-cpu-bench-interaction, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 26.6, 'mixer': 131.6}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-interaction-base-5-1.log.

- app-d850-cpu-bench-interaction, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 20.3, 'mixer': 71.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-interaction-final-5-1.log.

- app-d850-cpu-bench-interaction summary. Five-run min/median/max ms {'base': {'exposure': [25.9, 26.6, 26.9], 'mixer': [131.6, 135.1, 135.8]}, 'final': {'exposure': [20.3, 20.7, 21.1], 'mixer': [68.8, 69.2, 71.4]}}.

- app-d850-cpu-bench-zoom, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 238.59}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-zoom-base-1-1.log.

- app-d850-cpu-bench-zoom, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 221.5}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-zoom-final-1-1.log.

- app-d850-cpu-bench-zoom, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 215.94}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-zoom-final-2-1.log.

- app-d850-cpu-bench-zoom, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 245.25}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-zoom-base-2-1.log.

- app-d850-cpu-bench-zoom, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 252.41}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-zoom-base-3-1.log.

- app-d850-cpu-bench-zoom, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 219.5}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-zoom-final-3-1.log.

- app-d850-cpu-bench-zoom, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 222.22}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-zoom-final-4-1.log.

- app-d850-cpu-bench-zoom, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 248.31}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-zoom-base-4-1.log.

- app-d850-cpu-bench-zoom, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 246.69}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-zoom-base-5-1.log.

- app-d850-cpu-bench-zoom, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 220.97}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-zoom-final-5-1.log.

- app-d850-cpu-bench-zoom summary. Five-run min/median/max ms {'base': {'zoom': [238.59, 246.69, 252.41]}, 'final': {'zoom': [215.94, 220.97, 222.22]}}.

- app-d850-cpu-bench-loupe, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 204.9}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-loupe-base-1-1.log.

- app-d850-cpu-bench-loupe, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 190.47}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-loupe-final-1-1.log.

- app-d850-cpu-bench-loupe, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 186.85}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-loupe-final-2-1.log.

- app-d850-cpu-bench-loupe, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 203.8}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-loupe-base-2-1.log.

- app-d850-cpu-bench-loupe, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 211.45}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-loupe-base-3-1.log.

- app-d850-cpu-bench-loupe, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 189.64}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-loupe-final-3-1.log.

- app-d850-cpu-bench-loupe, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 188.94}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-loupe-final-4-1.log.

- app-d850-cpu-bench-loupe, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 212.08}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-loupe-base-4-1.log.

- app-d850-cpu-bench-loupe, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 207.18}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-loupe-base-5-1.log.

- app-d850-cpu-bench-loupe, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 182.73}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-loupe-final-5-1.log.

- app-d850-cpu-bench-loupe summary. Five-run min/median/max ms {'base': {'loupe': [203.8, 207.18, 212.08]}, 'final': {'loupe': [182.73, 188.94, 190.47]}}.

- app-d850-cpu-bench-export, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1914.8}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-export-base-1-1.log.

- app-d850-cpu-bench-export, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1678.9}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-export-final-1-1.log.

- app-d850-cpu-bench-export, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1666.08}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-export-final-2-1.log.

- app-d850-cpu-bench-export, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1938.94}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-export-base-2-1.log.

- app-d850-cpu-bench-export, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1940.06}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-export-base-3-1.log.

- app-d850-cpu-bench-export, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1663.47}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-export-final-3-1.log.

- app-d850-cpu-bench-export, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1673.91}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-export-final-4-1.log.

- app-d850-cpu-bench-export, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1921.41}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-export-base-4-1.log.

- app-d850-cpu-bench-export, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1909.43}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-export-base-5-1.log.

- app-d850-cpu-bench-export, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1686.13}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-cpu-bench-export-final-5-1.log.

- app-d850-cpu-bench-export summary. Five-run min/median/max ms {'base': {'jpeg': [1909.43, 1921.41, 1940.06]}, 'final': {'jpeg': [1663.47, 1673.91, 1686.13]}}.

- app-d850-gpu-bench-latency, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 557.1}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-base-1-1.log.

- app-d850-gpu-bench-latency, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 392.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-final-1-1.log.

- app-d850-gpu-bench-latency, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 374.8}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-final-2-1.log.

- app-d850-gpu-bench-latency, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 552.5}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-base-2-1.log.

- app-d850-gpu-bench-latency, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 556.9}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-base-3-1.log.

- app-d850-gpu-bench-latency, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 386.5}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-final-3-1.log.

- app-d850-gpu-bench-latency, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 395.9}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-final-4-1.log.

- app-d850-gpu-bench-latency, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 537.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-base-4-1.log.

- app-d850-gpu-bench-latency, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 557.0}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-base-5-1.log.

- app-d850-gpu-bench-latency, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 392.6}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-final-5-1.log.

- app-d850-gpu-bench-latency summary. Five-run min/median/max ms {'base': {'open': [537.7, 556.9, 557.1]}, 'final': {'open': [374.8, 392.6, 395.9]}}.

- app-d850-gpu-bench-interaction, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 23.3, 'mixer': 133.3}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-base-1-1.log.

- app-d850-gpu-bench-interaction, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 19.2, 'mixer': 68.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-final-1-1.log.

- app-d850-gpu-bench-interaction, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 18.5, 'mixer': 69.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-final-2-1.log.

- app-d850-gpu-bench-interaction, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 23.3, 'mixer': 130.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-base-2-1.log.

- app-d850-gpu-bench-interaction, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 23.3, 'mixer': 134.1}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-base-3-1.log.

- app-d850-gpu-bench-interaction, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 18.6, 'mixer': 68.5}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-final-3-1.log.

- app-d850-gpu-bench-interaction, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 19.3, 'mixer': 70.2}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-final-4-1.log.

- app-d850-gpu-bench-interaction, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 23.7, 'mixer': 134.5}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-base-4-1.log.

- app-d850-gpu-bench-interaction, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 23.3, 'mixer': 134.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-base-5-1.log.

- app-d850-gpu-bench-interaction, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 18.5, 'mixer': 68.5}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-final-5-1.log.

- app-d850-gpu-bench-interaction summary. Five-run min/median/max ms {'base': {'exposure': [23.3, 23.3, 23.7], 'mixer': [130.7, 134.1, 134.5]}, 'final': {'exposure': [18.5, 18.6, 19.3], 'mixer': [68.5, 68.7, 70.2]}}.

- app-d850-gpu-bench-zoom, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 99.21}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-base-1-1.log.

- app-d850-gpu-bench-zoom, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 83.84}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-final-1-1.log.

- app-d850-gpu-bench-zoom, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 83.68}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-final-2-1.log.

- app-d850-gpu-bench-zoom, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 98.1}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-base-2-1.log.

- app-d850-gpu-bench-zoom, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 101.31}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-base-3-1.log.

- app-d850-gpu-bench-zoom, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 82.91}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-final-3-1.log.

- app-d850-gpu-bench-zoom, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 82.98}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-final-4-1.log.

- app-d850-gpu-bench-zoom, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 105.75}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-base-4-1.log.

- app-d850-gpu-bench-zoom, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 98.3}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-base-5-1.log.

- app-d850-gpu-bench-zoom, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 83.36}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-final-5-1.log.

- app-d850-gpu-bench-zoom summary. Five-run min/median/max ms {'base': {'zoom': [98.1, 99.21, 105.75]}, 'final': {'zoom': [82.91, 83.36, 83.84]}}.

- app-d850-gpu-bench-loupe, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 64.51}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-base-1-1.log.

- app-d850-gpu-bench-loupe, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 51.59}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-final-1-1.log.

- app-d850-gpu-bench-loupe, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 51.28}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-final-2-1.log.

- app-d850-gpu-bench-loupe, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 68.7}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-base-2-1.log.

- app-d850-gpu-bench-loupe, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 69.28}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-base-3-1.log.

- app-d850-gpu-bench-loupe, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 59.65}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-final-3-1.log.

- app-d850-gpu-bench-loupe, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 54.75}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-final-4-1.log.

- app-d850-gpu-bench-loupe, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 64.38}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-base-4-1.log.

- app-d850-gpu-bench-loupe, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 63.22}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-base-5-1.log.

- app-d850-gpu-bench-loupe, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 51.8}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-final-5-1.log.

- app-d850-gpu-bench-loupe summary. Five-run min/median/max ms {'base': {'loupe': [63.22, 64.51, 69.28]}, 'final': {'loupe': [51.28, 51.8, 59.65]}}.

- app-d850-gpu-bench-export, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1670.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-base-1-1.log.

- app-d850-gpu-bench-export, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1451.43}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-final-1-1.log.

- app-d850-gpu-bench-export, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1401.92}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-final-2-1.log.

- app-d850-gpu-bench-export, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1658.47}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-base-2-1.log.

- app-d850-gpu-bench-export, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1666.99}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-base-3-1.log.

- app-d850-gpu-bench-export, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1386.58}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-final-3-1.log.

- app-d850-gpu-bench-export, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1402.5}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-final-4-1.log.

- app-d850-gpu-bench-export, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1658.51}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-base-4-1.log.

- app-d850-gpu-bench-export, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1653.45}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-base-5-1.log.

- app-d850-gpu-bench-export, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1400.41}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-final-5-1.log.

- app-d850-gpu-bench-export summary. Five-run min/median/max ms {'base': {'jpeg': [1653.45, 1658.51, 1670.4]}, 'final': {'jpeg': [1386.58, 1401.92, 1451.43]}}.

- app-d750-gpu-bench-latency, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 326.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-base-1-1.log.

- app-d750-gpu-bench-latency, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 311.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-final-1-1.log.

- app-d750-gpu-bench-latency, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 304.3}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-final-2-1.log.

- app-d750-gpu-bench-latency, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 327.9}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-base-2-1.log.

- app-d750-gpu-bench-latency, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 325.3}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-base-3-1.log.

- app-d750-gpu-bench-latency, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 299.9}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-final-3-1.log.

- app-d750-gpu-bench-latency, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 309.1}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-final-4-1.log.

- app-d750-gpu-bench-latency, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 328.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-base-4-1.log.

- app-d750-gpu-bench-latency, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 333.3}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-base-5-1.log.

- app-d750-gpu-bench-latency, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 313.9}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-latency-final-5-1.log.

- app-d750-gpu-bench-latency summary. Five-run min/median/max ms {'base': {'open': [325.3, 327.9, 333.3]}, 'final': {'open': [299.9, 309.1, 313.9]}}.

- app-d750-gpu-bench-interaction, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 12.7, 'mixer': 23.2}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-base-1-1.log.

- app-d750-gpu-bench-interaction, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 11.5, 'mixer': 23.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-final-1-1.log.

- app-d750-gpu-bench-interaction, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 11.0, 'mixer': 23.8}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-final-2-1.log.

- app-d750-gpu-bench-interaction, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 12.8, 'mixer': 22.2}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-base-2-1.log.

- app-d750-gpu-bench-interaction, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 12.8, 'mixer': 23.8}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-base-3-1.log.

- app-d750-gpu-bench-interaction, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 11.4, 'mixer': 24.0}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-final-3-1.log.

- app-d750-gpu-bench-interaction, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 11.8, 'mixer': 23.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-final-4-1.log.

- app-d750-gpu-bench-interaction, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 13.2, 'mixer': 23.5}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-base-4-1.log.

- app-d750-gpu-bench-interaction, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 13.0, 'mixer': 22.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-base-5-1.log.

- app-d750-gpu-bench-interaction, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 11.2, 'mixer': 23.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-interaction-final-5-1.log.

- app-d750-gpu-bench-interaction summary. Five-run min/median/max ms {'base': {'exposure': [12.7, 12.8, 13.2], 'mixer': [22.2, 23.2, 23.8]}, 'final': {'exposure': [11.0, 11.4, 11.8], 'mixer': [23.4, 23.7, 24.0]}}.

- app-d750-gpu-bench-zoom, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 82.21}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-base-1-1.log.

- app-d750-gpu-bench-zoom, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 23.27}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[1472, 736, 2228, 1584] published=[1768, 1264, 1841, 999] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-final-1-1.log.

- app-d750-gpu-bench-zoom, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 23.6}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[1472, 736, 2228, 1584] published=[1768, 1264, 1841, 999] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-final-2-1.log.

- app-d750-gpu-bench-zoom, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 77.79}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-base-2-1.log.

- app-d750-gpu-bench-zoom, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 80.3}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-base-3-1.log.

- app-d750-gpu-bench-zoom, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 23.4}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[1472, 736, 2228, 1584] published=[1768, 1264, 1841, 999] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-final-3-1.log.

- app-d750-gpu-bench-zoom, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 22.96}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[1472, 736, 2228, 1584] published=[1768, 1264, 1841, 999] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-final-4-1.log.

- app-d750-gpu-bench-zoom, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 79.85}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-base-4-1.log.

- app-d750-gpu-bench-zoom, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 82.68}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[736, 736, 3279, 1813] published=[1506, 1123, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-base-5-1.log.

- app-d750-gpu-bench-zoom, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 23.73}. detail visible=[0.31501898, 0.33153027, 0.2612732, 0.21180555] work=[1472, 736, 2228, 1584] published=[1768, 1264, 1841, 999] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-zoom-final-5-1.log.

- app-d750-gpu-bench-zoom summary. Five-run min/median/max ms {'base': {'zoom': [77.79, 80.3, 82.68]}, 'final': {'zoom': [22.96, 23.4, 23.73]}}.

- app-d750-gpu-bench-loupe, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 30.26}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-base-1-1.log.

- app-d750-gpu-bench-loupe, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 17.31}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1308, 1676] published=[2411, 1330, 969, 969] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-final-1-1.log.

- app-d750-gpu-bench-loupe, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 16.96}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1308, 1676] published=[2411, 1330, 969, 969] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-final-2-1.log.

- app-d750-gpu-bench-loupe, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 30.06}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-base-2-1.log.

- app-d750-gpu-bench-loupe, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 31.37}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-base-3-1.log.

- app-d750-gpu-bench-loupe, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 16.98}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1308, 1676] published=[2411, 1330, 969, 969] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-final-3-1.log.

- app-d750-gpu-bench-loupe, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 17.48}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1308, 1676] published=[2411, 1330, 969, 969] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-final-4-1.log.

- app-d750-gpu-bench-loupe, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 28.39}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-base-4-1.log.

- app-d750-gpu-bench-loupe, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 30.14}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1315, 1706] published=[2412, 1331, 967, 967] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-base-5-1.log.

- app-d750-gpu-bench-loupe, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 17.01}. detail visible=[0.42661804, 0.37013888, 0.1067639, 0.15972221] work=[2208, 736, 1308, 1676] published=[2411, 1330, 969, 969] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-loupe-final-5-1.log.

- app-d750-gpu-bench-loupe summary. Five-run min/median/max ms {'base': {'loupe': [28.39, 30.14, 31.37]}, 'final': {'loupe': [16.96, 17.01, 17.48]}}.

- app-d750-gpu-bench-export, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 972.55}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-base-1-1.log.

- app-d750-gpu-bench-export, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 798.99}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-final-1-1.log.

- app-d750-gpu-bench-export, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 799.39}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-final-2-1.log.

- app-d750-gpu-bench-export, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 963.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-base-2-1.log.

- app-d750-gpu-bench-export, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 971.32}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-base-3-1.log.

- app-d750-gpu-bench-export, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 796.04}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-final-3-1.log.

- app-d750-gpu-bench-export, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 808.06}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-final-4-1.log.

- app-d750-gpu-bench-export, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 975.31}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-base-4-1.log.

- app-d750-gpu-bench-export, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 978.12}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-base-5-1.log.

- app-d750-gpu-bench-export, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 802.61}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d750-gpu-bench-export-final-5-1.log.

- app-d750-gpu-bench-export summary. Five-run min/median/max ms {'base': {'jpeg': [963.7, 972.55, 978.12]}, 'final': {'jpeg': [796.04, 799.39, 808.06]}}.

- app-d850-gpu-bench-latency, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 387.8}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-base-1-1.log.

- app-d850-gpu-bench-latency, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 364.3}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-final-1-1.log.

- app-d850-gpu-bench-latency, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 368.1}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-final-2-1.log.

- app-d850-gpu-bench-latency, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 381.5}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-base-2-1.log.

- app-d850-gpu-bench-latency, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 391.6}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-base-3-1.log.

- app-d850-gpu-bench-latency, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 358.8}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-final-3-1.log.

- app-d850-gpu-bench-latency, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 361.1}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-final-4-1.log.

- app-d850-gpu-bench-latency, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 376.3}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-base-4-1.log.

- app-d850-gpu-bench-latency, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 379.1}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-base-5-1.log.

- app-d850-gpu-bench-latency, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'open': 387.9}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-latency-final-5-1.log.

- app-d850-gpu-bench-latency summary. Five-run min/median/max ms {'base': {'open': [376.3, 381.5, 391.6]}, 'final': {'open': [358.8, 364.3, 387.9]}}.

- app-d850-gpu-bench-interaction, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 12.8, 'mixer': 22.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-base-1-1.log.

- app-d850-gpu-bench-interaction, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 11.6, 'mixer': 23.1}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-final-1-1.log.

- app-d850-gpu-bench-interaction, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 11.8, 'mixer': 23.7}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-final-2-1.log.

- app-d850-gpu-bench-interaction, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 12.8, 'mixer': 22.9}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-base-2-1.log.

- app-d850-gpu-bench-interaction, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 13.0, 'mixer': 22.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-base-3-1.log.

- app-d850-gpu-bench-interaction, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 11.6, 'mixer': 22.9}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-final-3-1.log.

- app-d850-gpu-bench-interaction, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 12.1, 'mixer': 23.1}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-final-4-1.log.

- app-d850-gpu-bench-interaction, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 12.9, 'mixer': 22.3}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-base-4-1.log.

- app-d850-gpu-bench-interaction, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 13.0, 'mixer': 23.6}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-base-5-1.log.

- app-d850-gpu-bench-interaction, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'exposure': 11.3, 'mixer': 22.4}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-interaction-final-5-1.log.

- app-d850-gpu-bench-interaction summary. Five-run min/median/max ms {'base': {'exposure': [12.8, 12.9, 13.0], 'mixer': [22.3, 22.4, 23.6]}, 'final': {'exposure': [11.3, 11.6, 12.1], 'mixer': [22.4, 23.1, 23.7]}}.

- app-d850-gpu-bench-zoom, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 57.66}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-base-1-1.log.

- app-d850-gpu-bench-zoom, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 24.81}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2504, 1492] published=[2746, 1893, 1841, 999] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-final-1-1.log.

- app-d850-gpu-bench-zoom, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 26.73}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2504, 1492] published=[2746, 1893, 1841, 999] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-final-2-1.log.

- app-d850-gpu-bench-zoom, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 56.03}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-base-2-1.log.

- app-d850-gpu-bench-zoom, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 55.73}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-base-3-1.log.

- app-d850-gpu-bench-zoom, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 25.03}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2504, 1492] published=[2746, 1893, 1841, 999] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-final-3-1.log.

- app-d850-gpu-bench-zoom, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 27.02}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2504, 1492] published=[2746, 1893, 1841, 999] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-final-4-1.log.

- app-d850-gpu-bench-zoom, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 55.87}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-base-4-1.log.

- app-d850-gpu-bench-zoom, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 58.61}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2785, 1705] published=[2484, 1751, 2365, 1282] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-base-5-1.log.

- app-d850-gpu-bench-zoom, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'zoom': 25.22}. detail visible=[0.3473095, 0.3560198, 0.19015443, 0.15471014] work=[2208, 1472, 2504, 1492] published=[2746, 1893, 1841, 999] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-zoom-final-5-1.log.

- app-d850-gpu-bench-zoom summary. Five-run min/median/max ms {'base': {'zoom': [55.73, 56.03, 58.61]}, 'final': {'zoom': [24.81, 25.22, 27.02]}}.

- app-d850-gpu-bench-loupe, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 32.01}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-base-1-1.log.

- app-d850-gpu-bench-loupe, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 19.54}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1584, 1584] published=[3494, 2001, 969, 966] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-final-1-1.log.

- app-d850-gpu-bench-loupe, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 20.35}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1584, 1584] published=[3494, 2001, 969, 966] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-final-2-1.log.

- app-d850-gpu-bench-loupe, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 31.18}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-base-2-1.log.

- app-d850-gpu-bench-loupe, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 32.76}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-base-3-1.log.

- app-d850-gpu-bench-loupe, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 19.87}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1584, 1584] published=[3494, 2001, 969, 966] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-final-3-1.log.

- app-d850-gpu-bench-loupe, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 20.25}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1584, 1584] published=[3494, 2001, 969, 966] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-final-4-1.log.

- app-d850-gpu-bench-loupe, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 32.45}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-base-4-1.log.

- app-d850-gpu-bench-loupe, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 32.35}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1662, 1640] published=[3495, 2000, 967, 968] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-base-5-1.log.

- app-d850-gpu-bench-loupe, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'loupe': 20.3}. detail visible=[0.4411486, 0.39166665, 0.07770267, 0.116666675] work=[2944, 1472, 1584, 1584] published=[3494, 2001, 969, 966] Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-loupe-final-5-1.log.

- app-d850-gpu-bench-loupe summary. Five-run min/median/max ms {'base': {'loupe': [31.18, 32.35, 32.76]}, 'final': {'loupe': [19.54, 20.25, 20.35]}}.

- app-d850-gpu-bench-export, fresh run 1, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1662.11}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-base-1-1.log.

- app-d850-gpu-bench-export, fresh run 1, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1422.34}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-final-1-1.log.

- app-d850-gpu-bench-export, fresh run 2, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1409.86}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-final-2-1.log.

- app-d850-gpu-bench-export, fresh run 2, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1664.16}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-base-2-1.log.

- app-d850-gpu-bench-export, fresh run 3, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1686.19}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-base-3-1.log.

- app-d850-gpu-bench-export, fresh run 3, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1386.68}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-final-3-1.log.

- app-d850-gpu-bench-export, fresh run 4, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1398.14}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-final-4-1.log.

- app-d850-gpu-bench-export, fresh run 4, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1696.31}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-base-4-1.log.

- app-d850-gpu-bench-export, fresh run 5, base, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1669.5}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-base-5-1.log.

- app-d850-gpu-bench-export, fresh run 5, final, attempt 1. Exit 0 (0x00000000). Milliseconds {'jpeg': 1396.34}.  Log D:/Dev-temp/luminexis/P8-44/target/final/app-d850-gpu-bench-export-final-5-1.log.

- app-d850-gpu-bench-export summary. Five-run min/median/max ms {'base': {'jpeg': [1662.11, 1669.5, 1696.31]}, 'final': {'jpeg': [1386.68, 1398.14, 1422.34]}}.

<!-- P844 R6 steps -->

### Suite observations

| Final suite | Passed | Failed | Ignored | Exit evidence |
| --- | ---: | ---: | ---: | --- |
| `lx-pipe` | 153 | 0 | 22 | All component binaries exited 0 after the CR3 scratch replay |
| `lx-app` Native | 166 | 2 | 18 | Two capture binaries exited 101 twice each. Other binaries exited 0 |
| `lx-app` Native Vulkan | 166 | 2 | 18 | Same two capture binaries exited 101 twice each. Other binaries exited 0 |
| `lx-library` | 37 | 0 | 0 | 0 |
| `lx-semantic` | 61 | 0 | 0 | 0 |
| `lx-chroma` | 14 | 0 | 3 | 0 |
| `lx-mask` | 6 | 0 | 0 | 0 |

- The channel-mixer capture gate passed 10 of 10, exit 0. The exhaustive Windows `lx-vmath` target passed both tests with `--include-ignored`, exit 0. X-Trans passed all 14 tests with 483 staged oracle files. Color Output with the staged LCMS fixtures passed, exit 0.
- `initial_advice_respects_selection_changes_during_load` passed by exit code on both Native and Native Vulkan. Both Final app unit binaries returned 0. The `panic_writes_a_local_crash_report` child failed deliberately, as expected by its passing parent.
- The full app integration gate has two repeatable fixture-access failures in each engine. `p842_auto_wb_shots` calls the image writer for `D:\Dev-temp\luminexis\P8-42\shots\canon-r5-as-shot.jpg`. `workspace_tabs` calls `File::create` for `D:\Dev-temp\luminexis\P8-12\review\develop.png`. Both exit 101 with Windows error 5. Their destinations are hard-coded outside the writable task folder. Four separate CR3 failures returned 0 on a replay with `CARGO_TARGET_TMPDIR` set to task-local scratch. Neither repair changed a test or an output tolerance.

The five isolated reopen p95 values were 7.4475, 7.1631, 7.7958, 7.0614 and 8.1490 ms on base, and 6.8613, 7.1381, 6.5858, 7.4649 and 7.6856 ms on Final. All ten runs exited 0. The medians were 7.4475 ms and 7.1381 ms. Final showed no isolated storage regression. In the full unit binaries Final measured 13.0872 ms (Native), 16.9786 ms (Native Vulkan) and 13.1538 ms (Native replay), all below 20 ms. The base Native full run measured 9.7122 ms and its storage test passed, but the binary exited 101 after five other tests failed on missing bridge and corpus fixtures in the read-only base checkout. The full-run p95 values therefore reflect different work alongside storage.

Device-loss recovery passed ten fresh runs per engine, exit 0 on all 20. Each run executed three top-level tests covering editing, drawing, the shared texture and export. These replays gave 60 passing top-level tests.

### CPU picture parity

Base and Final returned 0 for all 80 photo-and-edit pairs. All 2,336 matched frame comparisons had zero unequal values in RGB and alpha. The eight cameras were D750, D850, X-T5, Canon EOS 6D, Sony DSLR-A200, Pentax K10D, Panasonic LX7 and Olympus E-10. Each ran default, sharpening off, sharpening maximum, contrast plus saturation plus highlights and a drawn exposure mask, AgX, Filmic, and Mixer chroma/effect smoothing sizes 1, 2, 4 and 8. Fit, own-size and half-size render, and comparable visible detail and Loupe crops were checked. Default and maximum sharpening also included the full linear frame used by the app's capture-sharpened export route. On X-Trans the base's full-frame fallback did not produce a separate larger published-region buffer. The visible crops exist on both sides and passed the exact comparison.

### Resized Final GPU export versus Final CPU

Each render process exited 0. Full, 0.25×, 0.50× and 0.75× export passed the strict pixel gate on all three cameras. D850 also passed at 0.31× and a 2048-pixel long edge. The independent Rec.2020-to-Lab comparator found the following remaining exceptions. The interior column excludes the last six columns and still includes the other image boundaries.

| Camera and size | Whole max linear difference | Whole max ΔE00 | Pixels at ΔE00 ≥ 0.5 | Right six columns max ΔE00 | Interior max ΔE00 |
| --- | ---: | ---: | ---: | ---: | ---: |
| D750 0.31× | 0.000648245215 | 0.551917718 | 2 | 0.405110000 | 0.551917718 |
| D750 long edge 2048 | 0.000680979341 | 0.672158894 | 12 | 0.174362305 | 0.672158894 |
| X-T5 0.31× | 0.0112579167 | 2.26991458 | 485 | 2.26991458 | 0.000221012174 |
| X-T5 long edge 2048 | 0.00389456749 | 1.62290499 | 159 | 0.303991846 | 1.62290499 |

The X-T5 0.31× exceptions were confined to the right six columns. At a 2048-pixel long edge the report's above-threshold discrepancies were at most two pixels from an image edge and occurred outside the right six columns. The D750 0.31× exceptions were at the boundary. The X-T5 differences can be visible when inspecting the border at 1:1. All reported outliers are confined to the perimeter. The direct pixel-limit comparison returned 1 for these four cases and the perceptual gate returned 22.

All four failures repeated with the same error maxima and pixel counts. The replay's left-six-column maxima, in table order, were 0.160436573, 0.211580529, 0.00015706934 and 0.260593993 ΔE00. This places the 2048-long-edge outliers at the top or bottom boundary. The separate masked X-T5 own-size export repeated its strict-gate departure on the precise shader path, with nine RGB values over 1e-5 and two 16-bit codes of difference. Its measured maximum ΔE00 was 0.00579250648, exit 0 on the perceptual comparator. The forced fallback replay hit the 100 ms X-Trans tile-batch limit before producing that export.

The common visible Fit, zoom, pan and Loupe rectangles passed in these three fixtures. The first diagnostic also attempted cross-engine comparisons of the larger published context buffers, which have deliberately different dimensions on Bayer. Its `size differs` lines refer to those context buffers. The comparison of the same visible rectangle remains valid.

### Masked routes and Library

- The forced-GPU D850 case repeats `invalid Shadows and highlights GPU extent` because the full image crosses the 8,192-pixel limit in `lx-pipe/src/gpu/pipe/shadhi.rs`. The app rendered masked Fit and zoom, then logged that reason and saved the TIFF on CPU, exit 0. The app also rendered masked X-T5 Fit and zoom and saved the TIFF, exit 0. The forced fallback fixtures still reproduce 100 ms tile-batch errors on both Bayer cameras and X-T5. They bypass the app's CPU fallback. These are genuine forced-GPU route limits. The missing pictures from those direct calls do not reproduce a missing picture in the app probes.
- Both builds imported and scanned all 69 RAWs, producing identical catalogue hashes. Both produced 49 thumbnails from 56 requests and matched the bytes and colour-signature digest. Midway scan and import cancellations left zero catalogue records. An exclusively locked file returned Windows error 32 and zero records on each. Both returned `File changed during scan` and rolled back a changed file. A stable retry stored its matching hash and size of 48,382,641 bytes. Both final Library fault-case runs exited 0.
- With no input after the operation started, base and Final repainted 135 and 13 times during import, with eight and five status transitions. During TIFF export to the same path they repainted 593 and 160 times, with four status transitions each. All four commands exited 0. Both builds cancelled while the TIFF job reported `Encoding`, exited 0, and left zero published or temporary files. The offscreen replay used Final's production pacing logic. Desktop power and mechanical or network disk behavior remain outside the measured coverage.
- The same-destination TIFFs were 228,723,589 bytes each. Compressed and decompressed strip hashes agreed. Exactly two bytes differed, one in TIFF DateTime and one in the profile creation time. After neutralising those times each file had SHA-256 `358de83fca7118d2f67116ec8f818cb11dfd6e54e208347eb6b05b0ed53aebe2`. The first replay used different destinations and changed the DocumentName tag. That harness discrepancy disappeared at a common publication path.

### A verdict

**Hold the merge.** CPU pictures and the signed-zero fix passed independently. The 20 offscreen device-loss runs, Library parity and cancellation, TIFF publication and storage tests also passed their stated checks. The two hard-coded app capture destinations prevent a clean full integration gate. The four repeated uneven-size GPU export differences exceed the pixel and perceptual limits at the perimeter. Those failures apply to resized GPU export. Speed testing can proceed on the independently checked common render and app boundaries.

## B. Speed and memory

The matrix uses seven alternated triplets and checks stored base and darktable series with three current runs where available. All LUMINEXIS revisions in a given executable comparison run from the same path. A fixed low-duty offscreen GPU workload runs for all engines on GPU rows, and NVML readings record the clock and power state around each measured process. Timed intervals exclude setup, file copies and picture proof.

The first quiet D750 CPU 1080p Fit series did not retain the older references. The three darktable check runs returned 175.437, 195.651 and 172.976 ms against 165.688 ms previously, and the base checks returned 217.667, 219.045 and 221.414 ms against 206.628 ms previously. Both check medians were outside 5%. The matrix therefore took fresh seven-run series for all three engines. Final's 117.793 ms median saved 103.118 ms against base and 66.578 ms against darktable.

The machine became quiet enough for D750 GPU Fit at 4.44% background CPU load. The GPU pacing process exited 0. All 62 sampled clock states were P0, P2, P3 or P5, with no P8 sample. Final still ranged from 85.545 to 180.162 ms in its second series, a 54.9% min–max spread around the 172.387 ms median. The equal wake-up procedure did not remove this row's variance. The previous darktable series passed all three checks and was retained at 98.126 ms median. Base's check median was outside 5%, so its displayed 199.609 ms median comes from fresh samples.

Resume from the same checkout. The matrix reads the committed report ledger and reuses completed Final rows. `--resume-final` retries interrupted rows. A busy-machine exit is 3, and the gate is released before the command returns.

```powershell
& C:/msys64/ucrt64/bin/python.exe bench/p844/verify_final.py prepare-speed
& C:/msys64/ucrt64/bin/python.exe bench/p844/run.py develop-final d750 d850 xt5 --cases fit,exposure,contrast,saturation,highlights,zoom,pan,loupe,export-render --windows 1080p,4k --backends cpu,gpu --minutes 180 --resume-final
& C:/msys64/ucrt64/bin/python.exe bench/p844/verify_final.py app-speed library-speed demosaic
```

### Stopped at the 20-minute busy-machine limit

The base D750 isolated RCD series compared 24,321,024 RGB pixels in every pair with zero unequal values. The seven-sample series was noisy. Darktable minimum / median / maximum was 40.091 / 54.307 / 60.163 ms, and base was 30.256 / 33.953 / 40.577 ms. The repeat never cleared the 5% idle check during its 20-minute wait. The queued 1080p matrix, the 4K matrix and the Final demosaic series had not started. The terminal returned -1 after stopping our waiting job. Gate release exited 0. No other process was stopped.

The two completed Final timing rows are D750 CPU and GPU Fit at 1080p. The other matched rows, five-fresh-run offscreen app measurements, timed Library repeat and Final isolated D750/X-T5 measurements remain pending. The A result and its merge hold are independent of this interruption.

### Final input and scratch check

All eight picture fixtures matched their before and after hashes. The final control hash of the S2Pro also matched the recorded original. The task folder held 22,611,464,253 bytes after cleanup. The Final target held 18,367,225,562 bytes and the base target held 3,990,763,947 bytes. The eight retained sandbox-failure case folders and the empty interrupted demosaic folder were removed. No large float render or TIFF comparison dumps remained. Group logs and build artifacts remain available for resume.

| Photo | SHA-256 after verification |
| --- | --- |
| D750 | `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665` |
| D850 | `0c9438258ddae5260b9f5a1aace6658a723f1cb1acace3a6cb507116dc6da4f2` |
| X-T5 | `b2a067e7fda16338f15c2532caa12b238b2415dc1c75a96a6d24d3445cfd0ae3` |
| S2Pro | `9fe1bf1361f015d9db862228e4a26b23d69e81015ed4a032eaefb8242ae9ad42` |
| Canon 6D | `360842779d08fe4805b4a2fe4979f06fdc6da982c85c3acb181f25bcf4c9f536` |
| Sony A200 | `04eacd403d92e0c90da9d91b87615af8eda1afc963350d3ab774557c36763eef` |
| Pentax K10D | `e35ae4154a468be3154f5f462e884ba5941f010d3e8f23d347fbec14809f44d3` |
| Panasonic LX7 | `c24a103e579089ef845c347e08b7e969f574a1c9efdfde54af51f2e1a4fc0900` |
| Olympus E-10 | `2bfdade72439017a60a47aad1e5bbcb1aca36f2be7a21e94a4257a678fb6f4da` |

### Matched matrix checkpoint

- d750 cpu fit 1080p. measurement verified. Min/median/max ns {"dt": [172976000, 184371000, 195651000], "base": [212774400, 220910300, 232140000], "lx": [112908400, 117792700, 122968700]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-qjk8qv76/fit-d750-cpu-1080p.log.

- d750 gpu fit 1080p. noisy. Min/median/max ns {"base": [191968700, 199608900, 205675900], "lx": [85545200, 172387300, 180162100], "dt": [97173000, 98126000, 101016000]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-qjk8qv76/fit-d750-gpu-1080p.log.

- d750 cpu exposure 1080p. measurement verified. Min/median/max ns {"dt": [33329000, 35449000, 36433000], "lx": [14507400, 15206700, 15278500], "base": [26043600, 26414800, 26796100]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/exposure-d750-cpu-1080p.log.

- d750 cpu contrast 1080p. measurement verified. Min/median/max ns {"dt": [27063000, 27635000, 30346000], "base": [17267500, 17646800, 18128800], "lx": [7550400, 7606300, 7948400]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/contrast-d750-cpu-1080p.log.

- d750 cpu saturation 1080p. measurement verified. Min/median/max ns {"dt": [27461000, 28016000, 28489000], "base": [17366000, 17720300, 18149600], "lx": [7475500, 7678400, 8556600]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/saturation-d750-cpu-1080p.log.

- d750 cpu highlights 1080p. measurement verified. Min/median/max ns {"dt": [13453000, 14238000, 14615000], "base": [5588200, 5976200, 6307600], "lx": [4792200, 5165000, 5471300]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/highlights-d750-cpu-1080p.log.

- d750 cpu zoom 1080p. measurement verified. Min/median/max ns {"dt": [39465000, 40895000, 44636000], "lx": [21845900, 22642600, 24508100], "base": [33542600, 34504000, 35839000]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/zoom-d750-cpu-1080p.log.

- d750 cpu pan 1080p. measurement verified. Min/median/max ns {"dt": [39582000, 42159000, 44302000], "base": [32377800, 33979500, 36213900], "lx": [21621600, 22398700, 23275900]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/pan-d750-cpu-1080p.log.

- d750 cpu loupe 1080p. measurement verified. Min/median/max ns {"dt": [14414000, 14812000, 15035000], "base": [11567000, 11773800, 12309800], "lx": [8613600, 8846100, 9753800]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/loupe-d750-cpu-1080p.log.

- d750 cpu export-render sensor. measurement verified. Min/median/max ns {"dt": [839172000, 849846000, 878453000], "base": [682980700, 696159200, 708845100], "lx": [357146400, 361475300, 364809200]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/export-render-d750-cpu-1080p.log.

- d750 gpu exposure 1080p. noisy. Min/median/max ns {"dt": [22397000, 23013000, 23615000], "base": [6985500, 7293600, 7493400], "lx": [4709700, 5127400, 5488800]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/exposure-d750-gpu-1080p.log.

- d750 gpu contrast 1080p. measurement verified. Min/median/max ns {"base": [5416600, 5468800, 5611000], "lx": [4177600, 4611300, 4833000], "dt": [14732000, 15994000, 16453000]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/contrast-d750-gpu-1080p.log.

- d750 gpu saturation 1080p. measurement verified. Min/median/max ns {"dt": [15496000, 16121000, 16635000], "base": [5146000, 5356700, 5884700], "lx": [4397700, 4603200, 4897900]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/saturation-d750-gpu-1080p.log.

- d750 gpu highlights 1080p. noisy. Min/median/max ns {"base": [5899200, 6231000, 6742100], "lx": [5012600, 5408800, 6005600], "dt": [95341000, 98074000, 99963000]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/highlights-d750-gpu-1080p.log.

- d750 gpu zoom 1080p. measurement verified. Min/median/max ns {"dt": [40948000, 42093000, 43224000], "base": [14110100, 15220600, 15909700], "lx": [12629600, 13126000, 13524200]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/zoom-d750-gpu-1080p.log.

- d750 gpu pan 1080p. measurement verified. Min/median/max ns {"dt": [41703000, 42582000, 43808000], "base": [10076800, 10405500, 11265100], "lx": [7520100, 7940400, 8430200]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/pan-d750-gpu-1080p.log.

- d750 gpu loupe 1080p. measurement verified. Min/median/max ns {"base": [8089800, 8191000, 9314700], "lx": [7404800, 7995400, 8507600], "dt": [32186000, 32739000, 34709000]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/loupe-d750-gpu-1080p.log.

- d750 gpu export-render sensor. noisy. Min/median/max ns {"base": [363669100, 366634700, 372765700], "lx": [204163700, 207433400, 212818000], "dt": [291989000, 308736000, 367319000]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/export-render-d750-gpu-1080p.log.

- d850 cpu fit 1080p. measurement verified. Min/median/max ns {"dt": [259947000, 264591000, 272021000], "base": [323272000, 344160300, 349066500], "lx": [153466700, 159774000, 164779800]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/fit-d850-cpu-1080p.log.

- d850 cpu exposure 1080p. measurement verified. Min/median/max ns {"base": [28109900, 28391700, 29409100], "lx": [15345400, 15483600, 17067600], "dt": [33890000, 35071000, 36305000]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/exposure-d850-cpu-1080p.log.

- d850 cpu contrast 1080p. measurement verified. Min/median/max ns {"dt": [27393000, 27935000, 29254000], "base": [18356800, 18639200, 19819900], "lx": [7615600, 7814900, 8476300]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/contrast-d850-cpu-1080p.log.

- d850 cpu saturation 1080p. measurement verified. Min/median/max ns {"base": [18591200, 18708400, 20603600], "lx": [7569200, 7773800, 8406600], "dt": [25933000, 27522000, 30043000]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/saturation-d850-cpu-1080p.log.

- d850 cpu highlights 1080p. measurement verified. Min/median/max ns {"dt": [11159000, 11922000, 12651000], "base": [5477400, 5733500, 6171000], "lx": [4380800, 4689300, 4978500]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/highlights-d850-cpu-1080p.log.

- d850 cpu zoom 1080p. measurement verified. Min/median/max ns {"dt": [41067000, 42733000, 44734000], "base": [33964400, 35474000, 36466600], "lx": [21985000, 22735300, 23589900]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/zoom-d850-cpu-1080p.log.

- d850 cpu pan 1080p. measurement verified. Min/median/max ns {"dt": [41637000, 43078000, 43999000], "base": [33695900, 35097200, 36137200], "lx": [21727800, 22248300, 23311700]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/pan-d850-cpu-1080p.log.

- d850 cpu loupe 1080p. measurement verified. Min/median/max ns {"dt": [13851000, 14169000, 14528000], "base": [11460600, 12035100, 12764200], "lx": [8103400, 8483400, 8985500]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/loupe-d850-cpu-1080p.log.

- d850 cpu export-render sensor. measurement verified. Min/median/max ns {"dt": [1553072000, 1564901000, 1587161000], "base": [1286029800, 1289764600, 1312235700], "lx": [631500000, 633720300, 652266600]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/export-render-d850-cpu-1080p.log.

- d850 gpu fit 1080p. measurement verified. Min/median/max ns {"dt": [158963000, 160580000, 166441000], "base": [118167800, 121108800, 122747100], "lx": [102878600, 103145500, 106045100]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/fit-d850-gpu-1080p.log.

- d850 gpu exposure 1080p. noisy. Min/median/max ns {"dt": [20402000, 20524000, 20604000], "base": [7151100, 7229200, 7485100], "lx": [5361200, 5631700, 6241000]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/exposure-d850-gpu-1080p.log.

- d850 gpu contrast 1080p. measurement verified. Min/median/max ns {"dt": [14447000, 14739000, 14999000], "base": [5948800, 6120100, 6311200], "lx": [5236600, 5460500, 5940400]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/contrast-d850-gpu-1080p.log.

- d850 gpu saturation 1080p. measurement verified. Min/median/max ns {"dt": [14461000, 14889000, 15711000], "base": [5952900, 6222900, 6623400], "lx": [5168200, 5698300, 5946900]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/saturation-d850-gpu-1080p.log.

- d850 gpu highlights 1080p. noisy. Min/median/max ns {"dt": [155149000, 158066000, 159557000], "base": [6286700, 6360800, 7436400], "lx": [5391800, 5797000, 6381900]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/highlights-d850-gpu-1080p.log.

- d850 gpu zoom 1080p. measurement verified. Min/median/max ns {"dt": [57168000, 57451000, 58500000], "base": [18691300, 19042500, 19463800], "lx": [16966000, 17592500, 17948700]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/zoom-d850-gpu-1080p.log.

- d850 gpu pan 1080p. measurement verified. Min/median/max ns {"dt": [56404000, 57265000, 58319000], "base": [10102300, 10579600, 11116000], "lx": [8246000, 8457600, 9342400]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/pan-d850-gpu-1080p.log.

- d850 gpu loupe 1080p. measurement verified. Min/median/max ns {"dt": [47318000, 48159000, 49624000], "base": [10532200, 10703400, 11337300], "lx": [10498900, 10876900, 11297600]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/loupe-d850-gpu-1080p.log.

- d850 gpu export-render sensor. measurement verified. Min/median/max ns {"dt": [522764000, 528879000, 543334000], "base": [696012000, 707340400, 728847900], "lx": [382482400, 390636800, 394720500]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/export-render-d850-gpu-1080p.log.

- xt5 cpu fit 1080p. measurement verified. Min/median/max ns {"dt": [297179000, 307915000, 316129000], "base": [472891300, 485908400, 493614400], "lx": [280999000, 284315100, 294331000]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/fit-xt5-cpu-1080p.log.

- xt5 cpu exposure 1080p. measurement verified. Min/median/max ns {"dt": [33174000, 34064000, 37530000], "base": [27640600, 28145500, 28296800], "lx": [16242400, 17281900, 17940900]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/exposure-xt5-cpu-1080p.log.

- xt5 cpu contrast 1080p. measurement verified. Min/median/max ns {"dt": [26364000, 27461000, 28814000], "base": [18545800, 18595600, 18658700], "lx": [8036000, 8221400, 8967300]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/contrast-xt5-cpu-1080p.log.

- xt5 cpu saturation 1080p. measurement verified. Min/median/max ns {"dt": [26557000, 27351000, 28831000], "base": [18639400, 18674000, 19309000], "lx": [8082800, 8644400, 8869500]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/saturation-xt5-cpu-1080p.log.

- xt5 cpu highlights 1080p. measurement verified. Min/median/max ns {"dt": [11050000, 11318000, 11781000], "base": [5949500, 6189600, 6312800], "lx": [5530000, 5826500, 5957000]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/highlights-xt5-cpu-1080p.log.

- xt5 cpu zoom 1080p. blocked. [Errno 13] Permission denied: 'D:/Dev-temp/luminexis/P8-44/target/final/pinned/p844_develop.exe'. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/zoom-xt5-cpu-1080p.log.

- xt5 cpu pan 1080p. noisy. Min/median/max ns {"dt": [44193000, 44819000, 52382000], "base": [2233200, 2283800, 2480200], "lx": [44678600, 46488100, 48275600]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/pan-xt5-cpu-1080p.log.

- xt5 cpu loupe 1080p. measurement verified. Min/median/max ns {"dt": [14139000, 14538000, 16087000], "base": [1214332500, 1228179800, 1238757200], "lx": [22225600, 22929100, 25197500]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/loupe-xt5-cpu-1080p.log.

- xt5 cpu export-render sensor. blocked. [Errno 13] Permission denied: 'D:/Dev-temp/luminexis/P8-44/target/final/pinned/p844_develop.exe', [Errno 13] Permission denied: 'D:/Dev-temp/luminexis/P8-44/target/final/pinned/p844_develop.exe'. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/export-render-xt5-cpu-1080p.log.

- xt5 gpu fit 1080p. measurement verified. Min/median/max ns {"dt": [238772000, 238992000, 245956000], "base": [153351300, 155232600, 156291500], "lx": [139734400, 141059300, 148015800]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/fit-xt5-gpu-1080p.log.

- xt5 gpu exposure 1080p. measurement verified. Min/median/max ns {"dt": [20104000, 20293000, 20817000], "base": [6371700, 6676400, 6775000], "lx": [4397300, 4744900, 5083300]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/exposure-xt5-gpu-1080p.log.

- xt5 gpu contrast 1080p. measurement verified. Min/median/max ns {"dt": [14467000, 14755000, 14968000], "base": [5928100, 6174400, 6630600], "lx": [5261200, 5490600, 5879900]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/contrast-xt5-gpu-1080p.log.

- xt5 gpu saturation 1080p. measurement verified. Min/median/max ns {"dt": [14545000, 14719000, 15331000], "base": [5973100, 6109500, 6306800], "lx": [5123300, 5464200, 5885900]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/saturation-xt5-gpu-1080p.log.

- xt5 gpu highlights 1080p. measurement verified. Min/median/max ns {"dt": [235201000, 235747000, 237439000], "base": [6194000, 6595200, 7123800], "lx": [5385400, 5987400, 6069400]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/highlights-xt5-gpu-1080p.log.

- xt5 gpu zoom 1080p. blocked. reproduced proof failure: step 1 darktable departs from CPU full crop: P844_DE2000 pixels=786432 max=1.82265248 at_or_over_0.5=36 P844_DISTANCE max_linear=0.00867980719 linear_pixels=379683 linear_depth=383 perceptual_depth=293
step 1 paired picture differs: P844_DE2000 pixels=786432 max=1.82271453 at_or_over_0.5=36 P844_DISTANCE max_linear=0.00867986679 linear_pixels=380038 linear_depth=383 perceptual_depth=293. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/zoom-xt5-gpu-1080p.log.

- xt5 gpu pan 1080p. blocked. reproduced proof failure: step 1 darktable departs from CPU full crop: P844_DE2000 pixels=786432 max=1.82265248 at_or_over_0.5=36 P844_DISTANCE max_linear=0.00867980719 linear_pixels=379683 linear_depth=383 perceptual_depth=293
step 1 paired picture differs: P844_DE2000 pixels=786432 max=1.82271453 at_or_over_0.5=36 P844_DISTANCE max_linear=0.00867986679 linear_pixels=380038 linear_depth=383 perceptual_depth=293
step 2 darktable departs from CPU full crop: P844_DE2000 pixels=786432 max=1.22126667 at_or_over_0.5=30 P844_DISTANCE max_linear=0.00969672203 linear_pixels=355702 linear_depth=383 perceptual_depth=342
step 2 paired picture differs: P844_DE2000 pixels=786432 max=1.22132037 at_or_over_0.5=30 P844_DISTANCE max_linear=0.00969612598 linear_pixels=356785 linear_depth=383 perceptual_depth=342. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/pan-xt5-gpu-1080p.log.

- xt5 gpu loupe 1080p. blocked. reproduced proof failure: [Errno 22] Invalid argument: 'D:/Dev-temp/luminexis/P8-44/target/final/pinned/p844_develop.exe', [Errno 22] Invalid argument: 'D:/Dev-temp/luminexis/P8-44/target/final/pinned/p844_develop.exe'. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/loupe-xt5-gpu-1080p.log.

- xt5 gpu export-render sensor. measurement verified. Min/median/max ns {"dt": [554380000, 558276000, 572750000], "base": [647352500, 653169700, 663038700], "lx": [365832000, 369418800, 378982900]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-zchnmee6/export-render-xt5-gpu-1080p.log.

- xt5 cpu zoom 1080p. measurement verified. Min/median/max ns {"dt": [44347000, 45826000, 49169000], "base": [1213783100, 1220699400, 1239455200], "lx": [45712500, 47584800, 48637100]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-8tocrk1y/zoom-xt5-cpu-1080p.log.

- xt5 cpu export-render sensor. measurement verified. Min/median/max ns {"dt": [1378416000, 1387548000, 1417022000], "base": [1280338000, 1291013500, 1303535500], "lx": [656925800, 676433200, 684896000]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-8tocrk1y/export-render-xt5-cpu-1080p.log.

- xt5 gpu zoom 1080p. blocked. reproduced proof failure: step 1 darktable departs from CPU full crop: P844_DE2000 pixels=786432 max=1.82265248 at_or_over_0.5=36 P844_DISTANCE max_linear=0.00867980719 linear_pixels=379683 linear_depth=383 perceptual_depth=293
step 1 paired picture differs: P844_DE2000 pixels=786432 max=1.82271453 at_or_over_0.5=36 P844_DISTANCE max_linear=0.00867986679 linear_pixels=380038 linear_depth=383 perceptual_depth=293. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-8tocrk1y/zoom-xt5-gpu-1080p.log.

- xt5 gpu loupe 1080p. blocked. reproduced proof failure: step 1 darktable departs from CPU full crop: P844_DE2000 pixels=147456 max=1.35392188 at_or_over_0.5=7 P844_DISTANCE max_linear=0.00592574477 linear_pixels=78154 linear_depth=189 perceptual_depth=154
step 1 paired picture differs: P844_DE2000 pixels=147456 max=1.35392014 at_or_over_0.5=7 P844_DISTANCE max_linear=0.00592574477 linear_pixels=78162 linear_depth=189 perceptual_depth=154. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-8tocrk1y/loupe-xt5-gpu-1080p.log.

- d750 gpu fit 1080p. measurement verified. Min/median/max ns {"dt": [97173000, 98126000, 101016000], "base": [64754400, 64973100, 65961500], "lx": [53941000, 55073400, 55685200]}. Log D:/Dev-temp/luminexis/P8-44/target/develop-final-6h6nueuo/fit-d750-gpu-1080p.log.

<!-- P845 final timings -->


**Correction:** the app-*-gpu-* summaries above this line ran the CPU engine (LX_TEST_RENDER_ENGINE was not set) and are void as GPU timings. The rows below replace them.
