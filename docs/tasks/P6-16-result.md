# P6-16 · Develop sharpening default

## Implementation

- New Develop edits use Amount 40, Radius 1, Detail 25, and Masking 55. Amount still spans 0–150. Detail control resets and Reset All use the same values.
- Catalogue V2 omits sharpening at its fixed defaults of Amount 40, Radius 1, Detail 25, and Masking 55. Other settings store all four values. A V1 edit that omitted sharpening decodes with Amount 0, Radius 1, Detail 25, and Masking 55. An explicit V1 value is retained. The decoder applies these versioned rules to each history step, including the root.
- The worker applies the semantic controls to preview and full-size export. Alt previews are cleared for export. Live-wheel advice searches using the sharpened input before grading and uses the canvas pipeline for cached sharpened previews so rounding agrees with Apply.
- The darktable 5.6.2 stock history and module parameters remain independent of the Develop controls. Clean Nikon D750 and PNG imports into the shipped bridge had no `sharpen` row. Manually adding it exposed Radius 2, Amount 0.5, and Threshold 0.5. The built-in RAW preset is enabled when selected and registers with auto-apply off. The app’s stock split test explicitly sets semantic Amount to zero. Existing native history and USM port gates retain their original comparison parameters and tolerances.

## Verification

Cargo ran offline with four build jobs, the debug profile without debug symbols or incremental state, and sequential test execution. Runtime tests used offscreen presentation and the shipped darktable bridge. Cargo artifacts were redirected to `D:\Dev-temp\luminexis\P6-16\target`.

- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-semantic --no-fail-fast -- --test-threads=1 --nocapture` passed 32 tests, with zero failures and zero ignored tests.
- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --no-fail-fast -- --test-threads=1 --nocapture` passed 115 tests, with zero failures and 22 pre-existing ignores.
- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app --no-fail-fast -- --test-threads=1 --nocapture` passed 90 tests, with zero failures and 17 pre-existing ignores.
- The targeted export regression passed against the shipped bridge. The migrated V1 export matched the stock float bit patterns. A new export and an export with explicit current defaults matched each other and differed from stock.
- The sparse V2 format passed the 500-edit catalogue gate with reopen p95 of 8.37 ms against the existing 20 ms limit. The earlier explicit-default encoding measured 25.05 ms and 22.98 ms in shared-host runs.
- The offscreen Detail panel test passed its edit, reopen, reset, Alt, Loupe, and export checks. Its 20 interactive Fit frames measured 28.07 ms median and 34.36 ms p95 against the existing 150 ms p95 gate. The advice Amount test passed its byte-for-byte preview-versus-Apply assertion after the canvas replay fix.
- The offscreen `develop_default_sharpens_fit_and_matches_gpu` test produced CPU digest `5f58dfa9583dabba` with both one and eight workers. Vulkan was bit-exact in both runs. DX12 had a maximum absolute error of `7.6293945e-6`, within the existing `1e-5` twin tolerance.
- `live_sharpen_matches_stock` passed the existing darktable CPU oracle, with zero differing RGB and alpha lanes for the built-in USM parameters on D750 and Leica M10 Fit and export. The stock USM GPU twin reported a maximum absolute error of zero on its fixtures and corpus. The app's stock split test passed with zero additional GPU uploads after setting semantic Amount to zero.
- The offline AI mask fixture passed after isolating its consent and inference catalogues. With a shared catalogue the inference succeeded on the second layer while the test inspected the first layer left by the consent subprocess.
- All 190 starting SHA-256 fingerprints, including the corpus, source photographs, and the shipped bridge DLL, matched after the suite runs. The final task target measured 8.44 GiB after removing the generated captures, copied inputs, and test scratch data. Console logs and Cargo's build cache remain in that target.

## Speed

One sample per configuration on the RTX 4090 using a synthetic 1600 × 1067 Lab frame at scale 0.35. The GPU was warmed and its time includes upload and readback. These debug-profile samples were taken while the suite was running.

| Develop sharpening | CPU workers | CPU elapsed | GPU elapsed |
| --- | ---: | ---: | ---: |
| Vulkan | 1 | 1,262.87 ms | 261.11 ms |
| Vulkan | 8 | 802.18 ms | 333.97 ms |
| DX12 | 8 | 936.89 ms | 274.66 ms |

The existing live stock USM gate times the same 1600-pixel export with the shipped darktable module and the native module swapped into its slot. These are five-sample medians on the shared host.

| Stock USM export | Darktable CPU | Native swap |
| --- | ---: | ---: |
| Nikon D750 | 422.5 ms | 380.4 ms |
| Leica M10 | 324.7 ms | 443.4 ms |

The Panasonic LX7 extended-mask Fit test used the existing native CPU path. Its five 1390 × 782 adjustment-drag renders had a median input-to-image time of 12.35 s.

## Remaining items

- OpenCL speed is unqualified. The pinned bridge disables OpenCL, and an equivalent full-pass reference would need the Develop Detail and Masking stages in addition to darktable's USM. The stock Leica M10 swap was slower than the darktable CPU reference in the measured run.
- Windows PowerShell `Remove-Item` reported access denied on the empty temporary directory `D:\Dev-temp\luminexis\P6-16\target\tmp\Intel` during cleanup. This directory and its parent remain.

## Proposed STATUS row

P6-16 · Develop sharpening defaults · New Develop edits start at Amount 40 on the 0–150 scale. Detail resets and Export use the Develop default. Saved edits retain their original sharpening.

## Proposed README text

Develop starts new edits with sharpening Amount 40, Radius 1, Detail 25, and Masking 55. The Detail controls can reset to those values, and Export uses the sharpening saved with each edit. Older edits keep their original appearance.
