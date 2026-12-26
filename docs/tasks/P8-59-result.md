# P8-59 — LUMINEXIS and darktable 5.6.2: every whole action, and six CPU modules

## 0. Correction and final results (26 December 2026)

This section replaces the timings in sections 1 to 3. The pictures, methods and proofs below still stand.

**The GPU timings below are wrong for LUMINEXIS.** They were taken inside the restricted sandbox of the benchmark agent. The same binary
was run again outside it: D750 first Fit takes 57 ms instead of 152, D850 108 instead of 220, X-T5 149 instead of 236, each within a few
milliseconds over seven runs. darktable's times did not change. Why the sandbox slows our Vulkan program is not known. All 51 GPU rows were
measured again outside it.

**The CPU rows were measured again after a fix.** Small helpers in the AVX2 kernels of colorout, colorin and sigmoid were compiled as
separate functions without AVX2, so every operator in them was a call. They are written out now (`each3!` in `lx-vmath`). colorout alone:
535 → 38 ms on one thread at 24 MP. All 51 CPU rows report the same picture agreement with darktable as before the fix.

**Result: LUMINEXIS is faster in all 80 rows with a verdict** (51 CPU, 29 GPU). In the other 22 GPU rows darktable's OpenCL picture and
ours differ by more than the limit; [P8-61](P8-61-result.md) judged them against darktable's CPU picture. darktable → LUMINEXIS, milliseconds, median of seven pairs.

1080p window:

| | D750 CPU | D750 GPU | D850 CPU | D850 GPU | X-T5 CPU | X-T5 GPU |
|---|---:|---:|---:|---:|---:|---:|
| First Fit | 169 → 105 | 104 → 57 | 269 → 154 | 166 → 108 | 320 → 275 | 247 → 148 |
| Exposure | 35 → 8.4 | 23 → 6.2 | 36 → 8.7 | 22 → 6.2 | 35 → 8.9 | 22 → 6.2 |
| Contrast | 28 → 6.3 | 17 → 5.7 | 28 → 6.6 | 16 → 6.1 | 28 → 7.1 | 16 → 6.0 |
| Saturation | 28 → 6.3 | 17 → 6.2 | 28 → 6.6 | 16 → 5.9 | 29 → 7.1 | 16 → 5.6 |
| Highlights | 12 → 4.2 | 101 → 6.4 | 12 → 4.2 | 162 → 6.1 | 12 → 4.7 | 242 → 6.2 |
| First 100 % view | 43 → 12 | 45 → 14 | 43 → 12 | 60 → 19 | 47 → 22 | no fair row |
| Pan at 100 % | 43 → 12 | 45 → 9.3 | 42 → 12 | 60 → 8.8 | 49 → 21 | no fair row |
| Loupe | 14 → 3.6 | 35 → 8.1 | 15 → 4.1 | 51 → 11 | 15 → 7.0 | no fair row |
| Full-size export, no file | 837 → 287 | no fair row | 1565 → 515 | no fair row | 1445 → 548 | no fair row |

4K window:

| | D750 CPU | D750 GPU | D850 CPU | D850 GPU | X-T5 CPU | X-T5 GPU |
|---|---:|---:|---:|---:|---:|---:|
| First Fit | 302 → 136 | no fair row | 381 → 185 | 207 → 142 | 444 → 305 | no fair row |
| Exposure | 174 → 39 | no fair row | 176 → 41 | 82 → 25 | 176 → 41 | no fair row |
| Contrast | 142 → 31 | no fair row | 142 → 33 | 65 → 24 | 142 → 34 | no fair row |
| Saturation | 141 → 32 | no fair row | 143 → 34 | 64 → 24 | 143 → 33 | no fair row |
| Highlights | 53 → 21 | no fair row | 52 → 21 | 213 → 27 | 52 → 21 | no fair row |
| First 100 % view | 145 → 41 | no fair row | 146 → 42 | 90 → 41 | 155 → 66 | no fair row |
| Pan at 100 % | 147 → 41 | no fair row | 142 → 44 | 91 → 27 | 152 → 67 | no fair row |
| Loupe | 22 → 4.5 | no fair row | 22 → 4.4 | 51 → 13 | 23 → 7.4 | no fair row |

For the GPU Highlights rows the (neutral) Shadows & Highlights module is already on in the first Fit in both programs. The CPU rows were
measured before the last change to colorout (non-temporal stores), which only applies to whole pictures above 64 MB.

**Modules alone, D750 CPU, final code:** colorout full size 12.6 → 13.1 ms (was 21.6) and Fit 0.4 → 0.4 ms (was 1.0): level. exposure full
size 14.9 → 15.3 ms: level. X-T5 whole-sensor demosaic 143.6 → 150.1 ms with overlapping ranges.

**Graphics memory, first Fit at 1080p, sampled peak:** D750 1.2 → 1.8 GB (one run sampled 0.9), D850 2.4 → 2.9 GB, X-T5 5.0 → 2.8 GB.
D850 at 4K 2.6 → 2.9 GB.

**Still open:** the graphics memory above, the 22 rows without a verdict, the modules in section C that are not measured, all GPU modules,
and JPEG export with the file.

## 1. Verdict of the first run (GPU timings withdrawn)

The whole-action matrix is complete. Pipeline attribution and isolated module coverage are partial. This build includes “CPU detail views of X-Trans photos” on top of `0a652c1`. Stage 1 timings were withdrawn after a machine-wide slowdown. The original checkpoint is preserved as `whole-actions-stage1.json`.

The three X-T5 CPU detail actions pass at 1080p. From darktable to LUMINEXIS, first 100% takes 46.9 → 24.9 ms, pan takes 47.9 → 23.7 ms and Loupe takes 15.1 → 8.1 ms. All three return bit-identical RGB. The output rectangles are 1,024 × 768 for first 100% and pan and 384 × 384 for Loupe, at scale 1 and with the same 32-pixel outer context. The reference full-image crop stays outside the timed interval.

All 27 CPU rows at 1080p and sensor-size export passed, and LUMINEXIS had the lower median in each. It also had lower median private commit and working set for CPU Fit and export on all three cameras. The cross-build check matches all 15 requested CPU outputs bit for bit.

All 24 CPU window rows at 4K also passed, with lower LUMINEXIS medians throughout. Of all 102 whole-action cases, 76 qualified for comparison. Six X-T5 GPU detail cases have diagnostic timings with unequal pictures, 16 failed the picture gate before timing, and four GPU Highlights series failed the cache review.

LUMINEXIS falls short of the every-action and every-memory target. D750 GPU first Fit takes 50.9 ms longer at the median in the matched replay. GPU Fit peak working set is higher on all three cameras, and sampled dedicated graphics memory is higher on both Nikons.

Isolation found two further gaps in D750 CPU Color Output, at Fit and full size. Eighteen CPU module cases across rawprepare, temperature, demosaic, Exposure, Sigmoid and Color Output had exact RGB or mosaic agreement. Four native-only sharpening cases also ran. The remaining module coverage and unassigned stage work are listed below.

## 2. Gaps of the first run (closed or withdrawn, see section 0)

<!-- P859 GAPS BEGIN -->
- d750 gpu 1080p fit adds 50.912 ms at the median (1.502×). Stage cause is open.
- colorout/d750/export-render CPU adds 9.198 ms at the median (1.743×). Stage cause is open.
- colorout/d750/fit CPU adds 0.613 ms at the median (2.463×). Stage cause is open.
<!-- P859 GAPS END -->

## 3. A. Whole actions, first run (GPU timings withdrawn)

The tables use fresh common-history replays. The timings cover the render to a host float buffer with identical requested output. The default four-control sharpening, application paint, and production JPEG file publication fall outside that match.

X-T5 GPU first Fit is still sensitive to launch order. LUMINEXIS took 212.6–235.6 ms when darktable ran first and 262.5–357.3 ms when LUMINEXIS ran first. Darktable stayed within 247.4–250.4 ms. Pair processor medians were 168.1–170.6%, including 168.1% for both the fastest and slowest LUMINEXIS samples. The CPU counter does not explain this variation. The observed median and range are reported without a stable speed verdict. LUMINEXIS used less private commit and dedicated graphics memory and had a higher peak working set on this row.

D750 GPU first Fit was slower on LUMINEXIS in all seven pairs, with medians of 152.4 ms on Vulkan and 101.5 ms on OpenCL. All seven pairs passed the processor check. The replay used the same output ROI and working settings, with shader initialization outside the render interval. The largest output difference was ΔE2000 0.276. The working-set medians were 424.8 and 366.9 MiB, and sampled dedicated graphics memory medians were 1,845.3 and 1,190.1 MiB, respectively.

D850 GPU Fit had a 55.6 ms median deficit on Vulkan, with a 137.0 ms Vulkan range that overlaps OpenCL. The spread rule leaves this row without a stable speed verdict.

At 4K, D850 Vulkan Fit also spans both sides of the OpenCL range (202.5–376.3 ms versus 203.7–210.7 ms). Its private commit, working set and sampled dedicated memory medians are all higher. The dedicated medians are 3,679.3 MiB on Vulkan and 1,946.2 MiB on OpenCL.

The X-T5 GPU 4K Fit picture fails the gate at ΔE2000 1.699, with 101 of 5,168,960 pixels at or above 0.5. D750 GPU 4K Fit fails at 1.019, with one of 5,182,885 pixels at or above 0.5. The D750 pixel is within two pixels of the output edge. Fit edits that inherit these primes have no speed verdict. The GPU sensor-size exports also failed. Cross-program maximum ΔE2000 was 2.176 on D750, 1.787 on D850 and 9.097 on X-T5. Vulkan stayed below 0.006 against the corresponding CPU export on all three cameras. OpenCL against CPU had 25, 10 and 3,539 pixels at or above 0.5, in camera order.

<!-- P859 A BEGIN -->
Of 102 requested rows, 76 passed, 6 have unequal pictures, 16 were blocked, 4 failed cache review and 0 remain unattempted.
The 1080p group, including sensor-size export, has 54/54 recorded dispositions. The 4K group has 48/48.
Each cell gives min/median/max in ms or MiB. Log paths are relative to the task directory.

| Camera | Backend | Window | Action | darktable ms | LUMINEXIS ms | LX / DT | Proof / disposition |
| --- | --- | --- | --- | ---: | ---: | ---: | --- |
| xt5 | cpu | 1080p | zoom | 46.264/46.895/57.336 | 24.084/24.866/25.862 | 0.530 | verified, max linear 0 (wide min–max range). [0 faults] `whole-b8osrlxw/1080p-cpu-xt5-zoom.log` |
| xt5 | cpu | 1080p | pan | 45.588/47.869/52.316 | 22.915/23.727/24.798 | 0.496 | verified, max linear 0. [0 faults] `whole-b8osrlxw/1080p-cpu-xt5-pan.log` |
| xt5 | cpu | 1080p | loupe | 14.121/15.108/15.943 | 6.911/8.109/8.686 | 0.537 | verified, max linear 0 (wide min–max range). [0 faults] `whole-b8osrlxw/1080p-cpu-xt5-loupe.log` |
| xt5 | cpu | 1080p | fit | 300.487/307.274/323.349 | 279.729/283.068/283.687 | 0.921 | verified, max linear 0. [0 faults] `whole-asj7ezj2/1080p-cpu-xt5-fit.log` |
| xt5 | cpu | 1080p | exposure | 33.506/35.474/38.555 | 12.196/12.455/12.918 | 0.351 | verified, max linear 2.18279e-09. [0 faults] `whole-asj7ezj2/1080p-cpu-xt5-exposure.log` |
| xt5 | cpu | 1080p | contrast | 26.704/28.419/29.594 | 8.285/8.688/9.336 | 0.306 | verified, max linear 0. [0 faults] `whole-asj7ezj2/1080p-cpu-xt5-contrast.log` |
| xt5 | cpu | 1080p | saturation | 27.647/27.822/30.512 | 8.269/8.807/9.042 | 0.317 | verified, max linear 2.96859e-09. [0 faults] `whole-g722a_sq/1080p-cpu-xt5-saturation.log` |
| xt5 | cpu | 1080p | highlights | 10.536/11.632/12.818 | 5.502/5.820/6.338 | 0.500 | verified, max linear 5.36442e-07 (wide min–max range). [0 faults] `whole-asj7ezj2/1080p-cpu-xt5-highlights.log` |
| xt5 | cpu | sensor | export-render | 1426.104/1447.428/1460.495 | 675.856/684.712/726.457 | 0.473 | verified, max linear 0. [0 faults] `whole-g722a_sq/1080p-cpu-xt5-export-render.log` |
| d750 | cpu | 1080p | fit | 158.609/166.151/170.485 | 104.349/108.221/112.589 | 0.651 | verified, max linear 4.17233e-06. [0 faults] `whole-asj7ezj2/1080p-cpu-d750-fit.log` |
| d750 | cpu | 1080p | exposure | 33.556/35.173/37.985 | 11.548/11.915/13.939 | 0.339 | verified, max linear 4.17233e-06 (wide min–max range). [0 faults] `whole-asj7ezj2/1080p-cpu-d750-exposure.log` |
| d750 | cpu | 1080p | contrast | 26.675/27.545/28.196 | 7.616/8.141/8.418 | 0.296 | verified, max linear 4.17233e-06. [0 faults] `whole-asj7ezj2/1080p-cpu-d750-contrast.log` |
| d750 | cpu | 1080p | saturation | 27.055/27.763/29.546 | 7.571/8.093/8.239 | 0.292 | verified, max linear 4.64916e-06. [0 faults] `whole-asj7ezj2/1080p-cpu-d750-saturation.log` |
| d750 | cpu | 1080p | highlights | 11.010/11.959/13.993 | 4.827/5.298/5.477 | 0.443 | verified, max linear 4.35114e-06 (wide min–max range). [0 faults] `whole-asj7ezj2/1080p-cpu-d750-highlights.log` |
| d750 | cpu | 1080p | zoom | 41.314/42.196/44.987 | 14.892/15.259/16.149 | 0.362 | verified, max linear 4.17233e-06. [0 faults] `whole-asj7ezj2/1080p-cpu-d750-zoom.log` |
| d750 | cpu | 1080p | pan | 40.694/41.575/46.301 | 14.957/15.348/16.039 | 0.369 | verified, max linear 4.17233e-06. [0 faults] `whole-asj7ezj2/1080p-cpu-d750-pan.log` |
| d750 | cpu | 1080p | loupe | 13.538/14.279/16.595 | 4.244/4.520/4.659 | 0.317 | verified, max linear 4.17233e-06 (wide min–max range). [0 faults] `whole-asj7ezj2/1080p-cpu-d750-loupe.log` |
| d750 | cpu | sensor | export-render | 826.461/842.750/850.781 | 353.315/371.871/386.963 | 0.441 | verified, max linear 3.63588e-06. [0 faults] `whole-asj7ezj2/1080p-cpu-d750-export-render.log` |
| d850 | cpu | 1080p | fit | 255.921/271.866/278.567 | 154.526/159.712/171.071 | 0.587 | verified, max linear 3.25963e-09. [0 faults] `whole-asj7ezj2/1080p-cpu-d850-fit.log` |
| d850 | cpu | 1080p | exposure | 33.614/35.918/39.663 | 11.816/11.920/12.677 | 0.332 | verified, max linear 3.37604e-09 (wide min–max range). [0 faults] `whole-g722a_sq/1080p-cpu-d850-exposure.log` |
| d850 | cpu | 1080p | contrast | 27.165/28.607/30.472 | 7.734/8.626/8.874 | 0.302 | verified, max linear 3.49246e-09. [0 faults] `whole-g722a_sq/1080p-cpu-d850-contrast.log` |
| d850 | cpu | 1080p | saturation | 26.648/27.989/29.405 | 8.142/8.467/8.688 | 0.303 | verified, max linear 3.49246e-09. [0 faults] `whole-g722a_sq/1080p-cpu-d850-saturation.log` |
| d850 | cpu | 1080p | highlights | 11.193/11.827/12.490 | 4.823/4.984/5.537 | 0.421 | verified, max linear 3.8743e-07. [0 faults] `whole-g722a_sq/1080p-cpu-d850-highlights.log` |
| d850 | cpu | 1080p | zoom | 41.167/42.862/47.477 | 15.240/15.489/16.029 | 0.361 | verified, max linear 1.49012e-06. [0 faults] `whole-g722a_sq/1080p-cpu-d850-zoom.log` |
| d850 | cpu | 1080p | pan | 40.707/42.235/45.048 | 15.367/15.473/16.334 | 0.366 | verified, max linear 1.49012e-06. [0 faults] `whole-g722a_sq/1080p-cpu-d850-pan.log` |
| d850 | cpu | 1080p | loupe | 13.037/14.539/15.225 | 4.432/4.577/4.963 | 0.315 | verified, max linear 1.13249e-06 (wide min–max range). [0 faults] `whole-g722a_sq/1080p-cpu-d850-loupe.log` |
| d850 | cpu | sensor | export-render | 1553.247/1584.813/1646.327 | 651.307/666.000/757.811 | 0.420 | verified, max linear 8.9407e-08 (wide min–max range). [0 faults] `whole-g722a_sq/1080p-cpu-d850-export-render.log` |
| xt5 | gpu | 1080p | zoom | 58.401/60.171/69.026 | 22.053/25.850/29.822 | — | not equal work, max linear 0.00867987, max ΔE2000 1.82271. [0 faults] `whole-g722a_sq/1080p-gpu-xt5-zoom.log` |
| xt5 | gpu | 1080p | pan | 57.807/58.660/61.641 | 17.168/18.118/26.257 | — | not equal work, max linear 0.00969672, max ΔE2000 1.82271. [0 faults] `whole-g722a_sq/1080p-gpu-xt5-pan.log` |
| xt5 | gpu | 1080p | loupe | 48.627/49.031/49.710 | 17.062/20.685/21.943 | — | not equal work, max linear 0.00592574, max ΔE2000 1.35392. [0 faults] `whole-g722a_sq/1080p-gpu-xt5-loupe.log` |
| xt5 | gpu | 1080p | fit | 247.364/249.638/250.366 | 212.588/235.623/357.269 | 0.944 | verified, max linear 0.000729322, max ΔE2000 0.357837 (wide min–max range). [0 faults] `whole-g722a_sq/1080p-gpu-xt5-fit.log` |
| xt5 | gpu | 1080p | exposure | 21.320/21.651/22.037 | 5.741/6.737/10.193 | 0.311 | verified, max linear 0.000729322, max ΔE2000 0.357837 (wide min–max range). [0 faults] `whole-g722a_sq/1080p-gpu-xt5-exposure.log` |
| xt5 | gpu | 1080p | contrast | 15.440/15.908/16.577 | 5.699/6.870/9.889 | 0.432 | verified, max linear 0.000733629, max ΔE2000 0.365307 (wide min–max range). [0 faults] `whole-g722a_sq/1080p-gpu-xt5-contrast.log` |
| xt5 | gpu | 1080p | saturation | 15.324/16.114/16.402 | 5.853/6.058/8.966 | 0.376 | verified, max linear 0.000761896, max ΔE2000 0.369442 (wide min–max range). [0 faults] `whole-wdz6nb24/1080p-gpu-xt5-saturation.log` |
| xt5 | gpu | 1080p | highlights | — | — | — | Withheld after audit. darktable missed the edit checkpoint while LUMINEXIS retained its uploaded mosaic and camera result. [0 faults] `whole-wdz6nb24/1080p-gpu-xt5-highlights.log` |
| xt5 | gpu | sensor | export-render | — | — | — | OpenCL and Vulkan export pictures differ. [0 faults] `whole-wdz6nb24/1080p-gpu-xt5-export-render.log` |
| d750 | gpu | 1080p | fit | 100.337/101.461/102.741 | 131.524/152.373/161.992 | 1.502 | verified, max linear 0.000166762, max ΔE2000 0.275594 (wide min–max range). [0 faults] `whole-wdz6nb24/1080p-gpu-d750-fit.log` |
| d750 | gpu | 1080p | exposure | 21.773/22.300/24.384 | 7.284/13.030/14.710 | 0.584 | verified, max linear 0.000166762, max ΔE2000 0.275594 (wide min–max range). [0 faults] `whole-wdz6nb24/1080p-gpu-d750-exposure.log` |
| d750 | gpu | 1080p | contrast | 15.536/16.163/17.269 | 8.421/10.284/13.327 | 0.636 | verified, max linear 0.000180578, max ΔE2000 0.289713 (wide min–max range). [0 faults] `whole-wdz6nb24/1080p-gpu-d750-contrast.log` |
| d750 | gpu | 1080p | saturation | 15.287/15.798/16.319 | 6.131/12.111/14.366 | 0.767 | verified, max linear 0.000175702, max ΔE2000 0.284192 (wide min–max range). [0 faults] `whole-wdz6nb24/1080p-gpu-d750-saturation.log` |
| d750 | gpu | 1080p | highlights | — | — | — | Withheld after audit. darktable missed the edit checkpoint while LUMINEXIS retained its uploaded mosaic and camera result. [0 faults] `whole-wdz6nb24/1080p-gpu-d750-highlights.log` |
| d750 | gpu | 1080p | zoom | 42.622/43.859/44.866 | 21.671/24.363/26.322 | 0.555 | verified, max linear 0.000166762, max ΔE2000 0.275594 (wide min–max range). [0 faults] `whole-wdz6nb24/1080p-gpu-d750-zoom.log` |
| d750 | gpu | 1080p | pan | 42.466/43.336/44.425 | 9.310/13.446/19.781 | 0.310 | verified, max linear 0.000185169, max ΔE2000 0.275594 (wide min–max range). [0 faults] `whole-wdz6nb24/1080p-gpu-d750-pan.log` |
| d750 | gpu | 1080p | loupe | 32.505/34.150/35.186 | 8.983/10.059/13.118 | 0.295 | verified, max linear 0.000166762, max ΔE2000 0.275594 (wide min–max range). [0 faults] `whole-wdz6nb24/1080p-gpu-d750-loupe.log` |
| d750 | gpu | sensor | export-render | — | — | — | OpenCL and Vulkan export pictures differ. [0 faults] `whole-wdz6nb24/1080p-gpu-d750-export-render.log` |
| d850 | gpu | 1080p | fit | 163.793/164.734/167.492 | 145.511/220.379/282.513 | 1.338 | verified, max linear 0.000137061, max ΔE2000 0.09163 (wide min–max range). [0 faults] `whole-wdz6nb24/1080p-gpu-d850-fit.log` |
| d850 | gpu | 1080p | exposure | 21.331/22.093/22.665 | 5.700/6.505/14.453 | 0.294 | verified, max linear 0.000137061, max ΔE2000 0.09163 (wide min–max range). [0 faults] `whole-wdz6nb24/1080p-gpu-d850-exposure.log` |
| d850 | gpu | 1080p | contrast | 15.289/15.670/16.916 | 5.723/6.739/9.993 | 0.430 | verified, max linear 0.000137806, max ΔE2000 0.0991683 (wide min–max range). [0 faults] `whole-wdz6nb24/1080p-gpu-d850-contrast.log` |
| d850 | gpu | 1080p | saturation | 15.585/15.876/16.650 | 5.295/6.876/11.956 | 0.433 | verified, max linear 0.000141382, max ΔE2000 0.0921936 (wide min–max range). [0 faults] `whole-wdz6nb24/1080p-gpu-d850-saturation.log` |
| d850 | gpu | 1080p | highlights | — | — | — | Withheld after audit. darktable missed the edit checkpoint while LUMINEXIS retained its uploaded mosaic and camera result. [0 faults] `whole-wdz6nb24/1080p-gpu-d850-highlights.log` |
| d850 | gpu | 1080p | zoom | 59.440/61.203/62.910 | 19.272/21.381/26.888 | 0.349 | verified, max linear 0.00226589, max ΔE2000 0.386358 (wide min–max range). [0 faults] `whole-wdz6nb24/1080p-gpu-d850-zoom.log` |
| d850 | gpu | 1080p | pan | 57.634/59.649/60.512 | 8.523/11.230/16.365 | 0.188 | verified, max linear 0.00226589, max ΔE2000 0.386358 (wide min–max range). [0 faults] `whole-wdz6nb24/1080p-gpu-d850-pan.log` |
| d850 | gpu | 1080p | loupe | 47.873/50.426/53.447 | 11.487/13.035/14.697 | 0.258 | verified, max linear 0.000137061, max ΔE2000 0.09163 (wide min–max range). [0 faults] `whole-wdz6nb24/1080p-gpu-d850-loupe.log` |
| d850 | gpu | sensor | export-render | — | — | — | OpenCL and Vulkan export pictures differ. [0 faults] `whole-wdz6nb24/1080p-gpu-d850-export-render.log` |
| xt5 | cpu | 4k | zoom | 148.841/154.275/159.737 | 77.455/79.017/80.967 | 0.512 | verified, max linear 3.52156e-09. [0 faults] `whole-b37imsbn/4k-cpu-xt5-zoom.log` |
| xt5 | cpu | 4k | pan | 149.411/151.849/156.772 | 74.869/77.657/80.342 | 0.511 | verified, max linear 3.52156e-09. [0 faults] `whole-b37imsbn/4k-cpu-xt5-pan.log` |
| xt5 | cpu | 4k | loupe | 19.752/21.406/24.288 | 8.152/8.702/11.036 | 0.407 | verified, max linear 3.52156e-09 (wide min–max range). [0 faults] `whole-b37imsbn/4k-cpu-xt5-loupe.log` |
| xt5 | cpu | 4k | fit | 423.589/436.684/444.132 | 317.026/339.118/348.880 | 0.777 | verified, max linear 3.52156e-09. [0 faults] `whole-b37imsbn/4k-cpu-xt5-fit.log` |
| xt5 | cpu | 4k | exposure | 171.719/174.561/179.423 | 59.527/61.512/63.674 | 0.352 | verified, max linear 6.70552e-08. [0 faults] `whole-b37imsbn/4k-cpu-xt5-exposure.log` |
| xt5 | cpu | 4k | contrast | 140.688/143.839/151.152 | 42.397/42.973/43.728 | 0.299 | verified, max linear 3.52156e-09. [0 faults] `whole-b37imsbn/4k-cpu-xt5-contrast.log` |
| xt5 | cpu | 4k | saturation | 141.042/144.053/150.719 | 42.481/42.748/43.840 | 0.297 | verified, max linear 3.52156e-09. [0 faults] `whole-b37imsbn/4k-cpu-xt5-saturation.log` |
| xt5 | cpu | 4k | highlights | 49.041/52.361/54.516 | 23.504/24.141/27.223 | 0.461 | verified, max linear 5.96046e-07 (wide min–max range). [0 faults] `whole-b37imsbn/4k-cpu-xt5-highlights.log` |
| d750 | cpu | 4k | fit | 288.582/297.604/309.749 | 148.218/157.594/163.087 | 0.530 | verified, max linear 3.57628e-06. [0 faults] `whole-b37imsbn/4k-cpu-d750-fit.log` |
| d750 | cpu | 4k | exposure | 165.476/174.738/182.957 | 57.455/58.314/59.929 | 0.334 | verified, max linear 4.47035e-06. [0 faults] `whole-b37imsbn/4k-cpu-d750-exposure.log` |
| d750 | cpu | 4k | contrast | 138.821/142.717/145.923 | 40.168/40.529/41.589 | 0.284 | verified, max linear 3.8743e-06. [0 faults] `whole-b37imsbn/4k-cpu-d750-contrast.log` |
| d750 | cpu | 4k | saturation | 136.404/145.317/149.653 | 40.807/41.636/42.251 | 0.287 | verified, max linear 6.3777e-06. [0 faults] `whole-b37imsbn/4k-cpu-d750-saturation.log` |
| d750 | cpu | 4k | highlights | 50.401/51.625/55.454 | 23.930/24.745/25.751 | 0.479 | verified, max linear 3.75509e-06. [0 faults] `whole-b37imsbn/4k-cpu-d750-highlights.log` |
| d750 | cpu | 4k | zoom | 137.263/138.748/150.163 | 50.165/51.689/54.328 | 0.373 | verified, max linear 3.57628e-06. [0 faults] `whole-b37imsbn/4k-cpu-d750-zoom.log` |
| d750 | cpu | 4k | pan | 137.968/146.905/148.995 | 50.035/53.588/56.052 | 0.365 | verified, max linear 3.57628e-06. [0 faults] `whole-b37imsbn/4k-cpu-d750-pan.log` |
| d750 | cpu | 4k | loupe | 20.090/22.120/23.392 | 4.878/4.944/5.334 | 0.223 | verified, max linear 3.57628e-06. [0 faults] `whole-b37imsbn/4k-cpu-d750-loupe.log` |
| d850 | cpu | 4k | fit | 369.444/374.272/402.372 | 201.032/204.892/208.683 | 0.547 | verified, max linear 7.45058e-08. [0 faults] `whole-b37imsbn/4k-cpu-d850-fit.log` |
| d850 | cpu | 4k | exposure | 171.493/175.703/198.329 | 58.835/59.601/60.837 | 0.339 | verified, max linear 7.45058e-08 (wide min–max range). [0 faults] `whole-b37imsbn/4k-cpu-d850-exposure.log` |
| d850 | cpu | 4k | contrast | 136.537/140.324/150.105 | 42.104/42.364/42.845 | 0.302 | verified, max linear 1.04308e-07. [0 faults] `whole-b37imsbn/4k-cpu-d850-contrast.log` |
| d850 | cpu | 4k | saturation | 141.941/143.701/154.483 | 42.310/42.943/43.835 | 0.299 | verified, max linear 7.45058e-08. [0 faults] `whole-b37imsbn/4k-cpu-d850-saturation.log` |
| d850 | cpu | 4k | highlights | 49.952/53.468/57.358 | 24.084/24.447/25.389 | 0.457 | verified, max linear 4.76837e-07. [0 faults] `whole-b37imsbn/4k-cpu-d850-highlights.log` |
| d850 | cpu | 4k | zoom | 140.715/145.955/147.466 | 53.588/53.944/64.819 | 0.370 | verified, max linear 1.49012e-06 (wide min–max range). [0 faults] `whole-b37imsbn/4k-cpu-d850-zoom.log` |
| d850 | cpu | 4k | pan | 145.210/148.962/164.232 | 52.490/53.633/55.659 | 0.360 | verified, max linear 1.49012e-06. [0 faults] `whole-b37imsbn/4k-cpu-d850-pan.log` |
| d850 | cpu | 4k | loupe | 21.632/23.068/24.332 | 4.995/5.326/5.559 | 0.231 | verified, max linear 1.13249e-06. [0 faults] `whole-b37imsbn/4k-cpu-d850-loupe.log` |
| xt5 | gpu | 4k | zoom | 96.216/98.726/100.560 | 65.377/67.282/70.758 | — | not equal work, max linear 0.012403, max ΔE2000 1.89204. [0 faults] `whole-b37imsbn/4k-gpu-xt5-zoom.log` |
| xt5 | gpu | 4k | pan | 93.844/96.307/97.549 | 40.859/43.315/51.288 | — | not equal work, max linear 0.0152076, max ΔE2000 1.89204. [0 faults] `whole-b37imsbn/4k-gpu-xt5-pan.log` |
| xt5 | gpu | 4k | loupe | 47.681/50.098/55.406 | 18.079/18.523/19.838 | — | not equal work, max linear 0.00592574, max ΔE2000 1.69901. [0 faults] `whole-b37imsbn/4k-gpu-xt5-loupe.log` |
| xt5 | gpu | 4k | fit | — | — | — | step 0 paired picture differs: P844_DE2000 pixels=5168960 max=1.69900911 at_or_over_0.5=101 P844_DISTANCE max_linear=0.00540401042 linear_pixels=778596 linear_depth=927 perceptual_depth=897. [0 faults] `whole-b37imsbn/4k-gpu-xt5-fit.log` |
| xt5 | gpu | 4k | exposure | — | — | — | step 0 paired picture differs: P844_DE2000 pixels=5168960 max=1.69900911 at_or_over_0.5=101 P844_DISTANCE max_linear=0.00540401042 linear_pixels=778596 linear_depth=927 perceptual_depth=897 step 1 paired picture differs: P844_DE2000 pixels=5168960 max=1.52149764 at_or_over_0.5=60 P844_DISTANCE max_linear=0.0034038201 linear_pixels=557743 linear_depth=927 perceptual_depth=897 step 2 paired picture differs: P844_DE2000 pixels=5168960 max=1.57663801 at_or_over_0.5=71 P844_DISTANCE max_linear=0.00388663262 linear_pixels=640099 linear_depth=927 perceptual_depth=897 step 3 paired picture differs: P844_DE2000 pixels=5168960 max=1.62793663 at_or_over_0.5=84 P844_DISTANCE max_linear=0.00441583991 linear_pixels=719818 linear_depth=927 perceptual_depth=897. [0 faults] `whole-b37imsbn/4k-gpu-xt5-exposure.log` |
| xt5 | gpu | 4k | contrast | — | — | — | step 0 paired picture differs: P844_DE2000 pixels=5168960 max=1.69900911 at_or_over_0.5=101 P844_DISTANCE max_linear=0.00540401042 linear_pixels=778596 linear_depth=927 perceptual_depth=897 step 1 paired picture differs: P844_DE2000 pixels=5168960 max=1.70026338 at_or_over_0.5=105 P844_DISTANCE max_linear=0.00545243919 linear_pixels=763832 linear_depth=927 perceptual_depth=897 step 2 paired picture differs: P844_DE2000 pixels=5168960 max=1.6997559 at_or_over_0.5=104 P844_DISTANCE max_linear=0.00543291867 linear_pixels=769895 linear_depth=927 perceptual_depth=897 step 3 paired picture differs: P844_DE2000 pixels=5168960 max=1.69921185 at_or_over_0.5=102 P844_DISTANCE max_linear=0.00541365147 linear_pixels=775421 linear_depth=927 perceptual_depth=897. [0 faults] `whole-b37imsbn/4k-gpu-xt5-contrast.log` |
| xt5 | gpu | 4k | saturation | — | — | — | step 0 paired picture differs: P844_DE2000 pixels=5168960 max=1.69900911 at_or_over_0.5=101 P844_DISTANCE max_linear=0.00540401042 linear_pixels=778596 linear_depth=927 perceptual_depth=897 step 1 paired picture differs: P844_DE2000 pixels=5168960 max=1.70568019 at_or_over_0.5=102 P844_DISTANCE max_linear=0.00543084741 linear_pixels=782985 linear_depth=927 perceptual_depth=897 step 2 paired picture differs: P844_DE2000 pixels=5168960 max=1.73195602 at_or_over_0.5=108 P844_DISTANCE max_linear=0.00553742051 linear_pixels=801834 linear_depth=927 perceptual_depth=897 step 3 paired picture differs: P844_DE2000 pixels=5168960 max=1.75813688 at_or_over_0.5=111 P844_DISTANCE max_linear=0.0056438148 linear_pixels=820091 linear_depth=927 perceptual_depth=897. [0 faults] `whole-b37imsbn/4k-gpu-xt5-saturation.log` |
| xt5 | gpu | 4k | highlights | — | — | — | step 0 paired picture differs: P844_DE2000 pixels=5168960 max=1.69900911 at_or_over_0.5=101 P844_DISTANCE max_linear=0.00540401042 linear_pixels=778596 linear_depth=927 perceptual_depth=897 step 1 paired picture differs: P844_DE2000 pixels=5168960 max=1.69900911 at_or_over_0.5=101 P844_DISTANCE max_linear=0.00540401042 linear_pixels=779034 linear_depth=927 perceptual_depth=897 step 2 paired picture differs: P844_DE2000 pixels=5168960 max=1.69900911 at_or_over_0.5=101 P844_DISTANCE max_linear=0.00540401042 linear_pixels=778345 linear_depth=927 perceptual_depth=897 step 3 paired picture differs: P844_DE2000 pixels=5168960 max=1.69900911 at_or_over_0.5=101 P844_DISTANCE max_linear=0.00540401042 linear_pixels=777168 linear_depth=927 perceptual_depth=897. [0 faults] `whole-b37imsbn/4k-gpu-xt5-highlights.log` |
| d750 | gpu | 4k | fit | — | — | — | step 0 paired picture differs: P844_DE2000 pixels=5182885 max=1.01881858 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000599195249 linear_pixels=44871 linear_depth=930 perceptual_depth=2. [0 faults] `whole-b37imsbn/4k-gpu-d750-fit.log` |
| d750 | gpu | 4k | exposure | — | — | — | step 0 paired picture differs: P844_DE2000 pixels=5182885 max=1.01881858 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000599195249 linear_pixels=44871 linear_depth=930 perceptual_depth=2 step 1 paired picture differs: P844_DE2000 pixels=5182885 max=0.604675883 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000338182785 linear_pixels=27637 linear_depth=930 perceptual_depth=2 step 2 paired picture differs: P844_DE2000 pixels=5182885 max=0.701166076 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000395252835 linear_pixels=32748 linear_depth=930 perceptual_depth=2 step 3 paired picture differs: P844_DE2000 pixels=5182885 max=0.822328979 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000461842399 linear_pixels=38942 linear_depth=930 perceptual_depth=2. [0 faults] `whole-b37imsbn/4k-gpu-d750-exposure.log` |
| d750 | gpu | 4k | contrast | — | — | — | step 0 paired picture differs: P844_DE2000 pixels=5182885 max=1.01881858 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000599195249 linear_pixels=44871 linear_depth=930 perceptual_depth=2 step 1 paired picture differs: P844_DE2000 pixels=5182885 max=1.06934957 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000649779104 linear_pixels=44650 linear_depth=930 perceptual_depth=2 step 2 paired picture differs: P844_DE2000 pixels=5182885 max=1.04873061 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000629032962 linear_pixels=44653 linear_depth=930 perceptual_depth=2 step 3 paired picture differs: P844_DE2000 pixels=5182885 max=1.02869328 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000609013252 linear_pixels=44719 linear_depth=930 perceptual_depth=2. [0 faults] `whole-b37imsbn/4k-gpu-d750-contrast.log` |
| d750 | gpu | 4k | saturation | — | — | — | step 0 paired picture differs: P844_DE2000 pixels=5182885 max=1.01881858 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000599195249 linear_pixels=44871 linear_depth=930 perceptual_depth=2 step 1 paired picture differs: P844_DE2000 pixels=5182885 max=1.02230064 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000602899585 linear_pixels=45183 linear_depth=930 perceptual_depth=2 step 2 paired picture differs: P844_DE2000 pixels=5182885 max=1.03632335 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000617776532 linear_pixels=46422 linear_depth=930 perceptual_depth=2 step 3 paired picture differs: P844_DE2000 pixels=5182885 max=1.0503859 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000632673036 linear_pixels=47693 linear_depth=930 perceptual_depth=2. [0 faults] `whole-b37imsbn/4k-gpu-d750-saturation.log` |
| d750 | gpu | 4k | highlights | — | — | — | step 0 paired picture differs: P844_DE2000 pixels=5182885 max=1.01881858 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000599195249 linear_pixels=44871 linear_depth=930 perceptual_depth=2 step 1 paired picture differs: P844_DE2000 pixels=5182885 max=1.01881858 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000599195249 linear_pixels=44880 linear_depth=930 perceptual_depth=2 step 2 paired picture differs: P844_DE2000 pixels=5182885 max=1.01881858 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000599195249 linear_pixels=44877 linear_depth=930 perceptual_depth=2 step 3 paired picture differs: P844_DE2000 pixels=5182885 max=1.01881858 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000599195249 linear_pixels=44837 linear_depth=930 perceptual_depth=2. [0 faults] `whole-b37imsbn/4k-gpu-d750-highlights.log` |
| d750 | gpu | 4k | zoom | — | — | — | step 0 paired picture differs: P844_DE2000 pixels=5182885 max=1.01881858 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000599195249 linear_pixels=44871 linear_depth=930 perceptual_depth=2. [0 faults] `whole-b37imsbn/4k-gpu-d750-zoom.log` |
| d750 | gpu | 4k | pan | — | — | — | step 0 paired picture differs: P844_DE2000 pixels=5182885 max=1.01881858 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000599195249 linear_pixels=44871 linear_depth=930 perceptual_depth=2. [0 faults] `whole-b37imsbn/4k-gpu-d750-pan.log` |
| d750 | gpu | 4k | loupe | — | — | — | step 0 paired picture differs: P844_DE2000 pixels=5182885 max=1.01881858 at_or_over_0.5=1 P844_DISTANCE max_linear=0.000599195249 linear_pixels=44871 linear_depth=930 perceptual_depth=2. [0 faults] `whole-b37imsbn/4k-gpu-d750-loupe.log` |
| d850 | gpu | 4k | fit | 203.730/204.374/210.669 | 202.512/298.125/376.344 | 1.459 | verified, max linear 0.00071916, max ΔE2000 0.303326 (wide min–max range). [0 faults] `whole-b37imsbn/4k-gpu-d850-fit.log` |
| d850 | gpu | 4k | exposure | 81.555/82.777/85.784 | 23.963/25.215/34.834 | 0.305 | verified, max linear 0.00071916, max ΔE2000 0.303326 (wide min–max range). [0 faults] `whole-b37imsbn/4k-gpu-d850-exposure.log` |
| d850 | gpu | 4k | contrast | 62.335/64.505/65.877 | 23.336/23.681/25.154 | 0.367 | verified, max linear 0.000720412, max ΔE2000 0.32236. [0 faults] `whole-b37imsbn/4k-gpu-d850-contrast.log` |
| d850 | gpu | 4k | saturation | 62.811/64.450/65.890 | 23.060/23.905/24.888 | 0.371 | verified, max linear 0.000740141, max ΔE2000 0.304762. [0 faults] `whole-b37imsbn/4k-gpu-d850-saturation.log` |
| d850 | gpu | 4k | highlights | — | — | — | Withheld after audit. darktable missed the edit checkpoint while LUMINEXIS retained its uploaded mosaic and camera result. [0 faults] `whole-b37imsbn/4k-gpu-d850-highlights.log` |
| d850 | gpu | 4k | zoom | 88.166/90.923/95.266 | 41.446/42.494/50.775 | 0.467 | verified, max linear 0.00226589, max ΔE2000 0.386358 (wide min–max range). [0 faults] `whole-b37imsbn/4k-gpu-d850-zoom.log` |
| d850 | gpu | 4k | pan | 89.057/90.836/91.784 | 26.194/27.338/28.091 | 0.301 | verified, max linear 0.00226589, max ΔE2000 0.386358. [0 faults] `whole-b37imsbn/4k-gpu-d850-pan.log` |
| d850 | gpu | 4k | loupe | 49.487/49.923/50.949 | 12.231/12.877/14.856 | 0.258 | verified, max linear 0.00071916, max ΔE2000 0.303326 (wide min–max range). [0 faults] `whole-b37imsbn/4k-gpu-d850-loupe.log` |

| Camera | Backend | Window | Action | Peak (MiB) | darktable | LUMINEXIS |
| --- | --- | --- | --- | --- | ---: | ---: |
| xt5 | cpu | 1080p | fit | peak_private_commit | 1302.531/1302.645/1302.977 | 1057.559/1057.738/1057.977 |
| xt5 | cpu | 1080p | fit | peak_working_set | 1268.363/1268.820/1269.266 | 1069.883/1069.973/1070.004 |
| xt5 | cpu | sensor | export-render | peak_private_commit | 1474.172/1474.512/1474.699 | 1347.004/1347.094/1347.309 |
| xt5 | cpu | sensor | export-render | peak_working_set | 1386.250/1387.133/1387.562 | 1359.016/1359.176/1359.277 |
| d750 | cpu | 1080p | fit | peak_private_commit | 831.629/831.711/832.000 | 633.969/634.484/634.852 |
| d750 | cpu | 1080p | fit | peak_working_set | 804.051/804.836/805.688 | 647.105/647.492/647.586 |
| d750 | cpu | sensor | export-render | peak_private_commit | 916.656/916.918/917.078 | 804.742/805.094/805.762 |
| d750 | cpu | sensor | export-render | peak_working_set | 883.238/883.613/884.473 | 817.859/818.078/818.227 |
| d850 | cpu | 1080p | fit | peak_private_commit | 1445.242/1445.539/1445.875 | 1166.113/1166.453/1166.969 |
| d850 | cpu | 1080p | fit | peak_working_set | 1416.664/1417.496/1417.684 | 1177.645/1177.758/1178.266 |
| d850 | cpu | sensor | export-render | peak_private_commit | 1626.445/1626.797/1626.844 | 1499.957/1501.254/1502.641 |
| d850 | cpu | sensor | export-render | peak_working_set | 1577.805/1578.605/1579.371 | 1511.895/1512.980/1513.512 |
| xt5 | gpu | 1080p | fit | peak_private_commit | 6064.844/6068.562/6107.766 | 3590.090/3616.449/3664.965 |
| xt5 | gpu | 1080p | fit | peak_working_set | 428.438/429.199/430.027 | 461.543/465.809/497.445 |
| xt5 | gpu | 1080p | fit | dedicated | 4524.176/4916.176/5080.180 | 2847.773/2975.773/3107.789 |
| xt5 | gpu | 1080p | fit | shared | 73.668/73.672/73.672 | 110.301/110.301/118.301 |
| d750 | gpu | 1080p | fit | peak_private_commit | 2280.844/2287.328/2288.477 | 2269.852/2271.320/2273.164 |
| d750 | gpu | 1080p | fit | peak_working_set | 366.199/366.930/367.363 | 422.777/424.836/426.270 |
| d750 | gpu | 1080p | fit | dedicated | 1190.148/1190.148/1190.148 | 1589.312/1845.316/1845.316 |
| d750 | gpu | 1080p | fit | shared | 73.668/73.668/73.672 | 106.301/106.301/106.301 |
| d850 | gpu | 1080p | fit | peak_private_commit | 3670.465/3670.730/3672.508 | 3486.504/3534.395/3537.609 |
| d850 | gpu | 1080p | fit | peak_working_set | 448.332/448.598/449.539 | 518.410/548.250/551.926 |
| d850 | gpu | 1080p | fit | dedicated | 1472.152/1946.152/2640.160 | 2945.035/2949.051/2949.051 |
| d850 | gpu | 1080p | fit | shared | 73.668/73.668/73.672 | 118.301/126.301/126.301 |
| xt5 | cpu | 4k | fit | peak_private_commit | 1367.672/1367.941/1368.211 | 1121.328/1121.523/1121.906 |
| xt5 | cpu | 4k | fit | peak_working_set | 1313.410/1314.359/1314.648 | 1133.660/1133.738/1133.793 |
| d750 | cpu | 4k | fit | peak_private_commit | 992.418/993.086/994.230 | 924.020/924.535/924.941 |
| d750 | cpu | 4k | fit | peak_working_set | 973.078/973.641/974.141 | 935.465/935.555/936.195 |
| d850 | cpu | 4k | fit | peak_private_commit | 1510.930/1511.016/1511.203 | 1372.090/1372.633/1372.805 |
| d850 | cpu | 4k | fit | peak_working_set | 1482.352/1482.965/1483.691 | 1382.586/1382.672/1382.852 |
| d850 | gpu | 4k | fit | peak_private_commit | 3734.559/3736.270/3737.762 | 4203.312/4287.320/4290.219 |
| d850 | gpu | 4k | fit | peak_working_set | 447.668/448.578/449.559 | 552.676/612.703/615.520 |
| d850 | gpu | 4k | fit | dedicated | 1552.152/1946.152/2640.160 | 3028.801/3679.277/3685.305 |
| d850 | gpu | 4k | fit | shared | 73.668/73.668/73.672 | 112.301/126.301/126.301 |
<!-- P859 A END -->

### B. Pipeline stages

Twenty of 24 endpoints passed. All three GPU exports and X-T5 GPU 100% failed the picture gate. The matched CPU groups account for 90.2–98.4% of a single Exposure edit and 65.5–93.1% of full export. Fit, detail and GPU still have larger unassigned shares for the reasons below.

The common history orders rawprepare, temperature, highlights reconstruction, demosaic, exposure, colorin, channelmixerrgb, colorbalancergb, optional shadhi, sigmoid and colorout. The file open and RAW decode precede this history. Upload precedes the device work and read-back completes the GPU endpoint. The render route determines where scaling occurs. The export history includes finalscale at native size. The float terminal bypasses gamma, JPEG encode and file write. Cached steps need explicit reuse evidence. First Fit and export in the inherited runner start after RAW decode and GPU prewarm. Decode and initialization need separate clocks.

The CPU stock Fit wall counter in `raw_prefix/stock/strips.rs::render_default` covers the fused exposure-through-colorout walk, including Lab conversions and checkpoint writes. Darktable's matching group requires contiguous executed spans with the same input and output boundaries. `LX_FIT_TIMELINE` sums worker time and cannot be added to wall time. The transient detail path returns before that wall counter. This leaves the detail suffix grouped with the rest of the timed render until a compatible boundary is available. The OpenCL profiler needs a queue created with profiling enabled. Even then its aggregate event names can span several modules, and host wrapper times cannot stand in for device completion times.

The full CPU export uses `raw_prefix/stock/strips.rs::run_points` through identity finalscale and a separate colorout clock. These two spans are added together and compared with darktable's consecutive Exposure-through-Color Output stages. The group contains the Lab handoff on both sides. Publishing a separate colorout ratio would require matching which clock covers that handoff.

The CPU remainder includes the early RAW and camera work. The smallest missing native wall boundaries are the rawprepare and temperature calls in `raw_prefix.rs::process`, and highlights, demosaic and the Fit resampler in `raw_prefix/bayer.rs::camera_rgb_roi`. The existing Markesteijn-only clock omits the resampler that darktable includes in its Fit demosaic span. CPU detail returns from `render_default` at the `transient` branch before printing the suffix clock. RAW open and decode happen before either render timer. GPU accounting needs module ownership for OpenCL events around `pixelpipe_hb.c`'s `module->process_cl` dispatch and matching native dispatch and transfer boundaries.

The X-T5 GPU Fit profile demonstrates the scope problem. OpenCL reported 64.3 ms of aggregate device events inside a 252.6 ms render. Its 192 ms demosaic wrapper also covered host waits and the resampler. Vulkan reported 330.1 ms in the graph, 11.8 ms in commit/upload and 9.2 ms in the combined colorout/readback call. Its stage list also contains markers for disabled stages. These are diagnostic clocks. The native submission probe can insert waits, and the unprofiled and profiled pairs use opposite engine order. The 128.0 ms increase on this Vulkan replay therefore cannot be assigned to profiling alone.

The scope review checked the D750 and D850 CPU export groups, where the assigned times differ most, and the X-T5 CPU Exposure edit. Both exports ran the full sensor ROI with unit-scale finalscale and a host-float terminal. Each darktable module in the group ran once, while LUMINEXIS logged the fused walk through finalscale and the terminal conversion separately. The Exposure pair used the first edit after the same Fit prime. Darktable logged an upstream checkpoint hit and LUMINEXIS retained its RAW and demosaic results. The group includes only the six stages executed after that checkpoint. These are single-pair attributions.

<!-- P859 B BEGIN -->
One alternating pair per setting. Values are diagnostic wall times in ms.

| Backend / camera / action | darktable off → on (Δ) | LUMINEXIS off → on (Δ) | Log |
| --- | ---: | ---: | --- |
| cpu/xt5/fit | 323.707 → 312.835 (-10.872) | 281.107 → 288.084 (+6.978) | endpoint verified. `profile-5co_lv1o/cpu-xt5-fit.log` |
| cpu/xt5/exposure | 39.000 → 35.561 (-3.439) | 12.501 → 12.988 (+0.488) | endpoint verified. `profile-5co_lv1o/cpu-xt5-exposure.log` |
| cpu/xt5/zoom | 46.476 → 46.301 (-0.175) | 24.886 → 24.851 (-0.035) | endpoint verified. `profile-5co_lv1o/cpu-xt5-zoom.log` |
| cpu/xt5/export-render | 1453.515 → 1440.043 (-13.472) | 677.642 → 701.953 (+24.311) | endpoint verified. `profile-5co_lv1o/cpu-xt5-export-render.log` |
| cpu/d750/fit | 167.426 → 164.351 (-3.075) | 107.761 → 107.449 (-0.311) | endpoint verified. `profile-5co_lv1o/cpu-d750-fit.log` |
| cpu/d750/exposure | 38.812 → 33.356 (-5.456) | 11.624 → 11.985 (+0.361) | endpoint verified. `profile-5co_lv1o/cpu-d750-exposure.log` |
| cpu/d750/zoom | 44.580 → 41.246 (-3.334) | 16.154 → 15.633 (-0.521) | endpoint verified. `profile-5co_lv1o/cpu-d750-zoom.log` |
| cpu/d750/export-render | 846.218 → 840.322 (-5.896) | 359.046 → 364.375 (+5.329) | endpoint verified. `profile-5co_lv1o/cpu-d750-export-render.log` |
| cpu/d850/fit | 268.528 → 262.458 (-6.070) | 151.677 → 162.766 (+11.088) | endpoint verified. `profile-5co_lv1o/cpu-d850-fit.log` |
| cpu/d850/exposure | 32.811 → 35.201 (+2.390) | 11.989 → 11.599 (-0.390) | endpoint verified. `profile-5co_lv1o/cpu-d850-exposure.log` |
| cpu/d850/zoom | 42.389 → 43.648 (+1.259) | 16.398 → 16.263 (-0.135) | endpoint verified. `profile-5co_lv1o/cpu-d850-zoom.log` |
| cpu/d850/export-render | 1553.508 → 1620.368 (+66.860) | 690.662 → 653.100 (-37.562) | endpoint verified. `profile-5co_lv1o/cpu-d850-export-render.log` |
| gpu/xt5/fit | 245.705 → 252.592 (+6.887) | 223.213 → 351.260 (+128.047) | endpoint verified. `profile-5co_lv1o/gpu-xt5-fit.log` |
| gpu/xt5/exposure | 21.589 → 22.343 (+0.754) | 9.637 → 7.583 (-2.053) | endpoint verified. `profile-5co_lv1o/gpu-xt5-exposure.log` |
| gpu/xt5/zoom | — | — | step 1 darktable departs from CPU full crop: P844_DE2000 pixels=786432 max=1.82265248 at_or_over_0.5=36 P844_DISTANCE max_linear=0.00867980719 linear_pixels=379683 linear_depth=383 perceptual_depth=293 step 1 paired picture differs: P844_DE2000 pixels=786432 max=1.82271453 at_or_over_0.5=36 P844_DISTANCE max_linear=0.00867986679 linear_pixels=380038 linear_depth=383 perceptual_depth=293. `profile-5co_lv1o/gpu-xt5-zoom.log` |
| gpu/xt5/export-render | — | — | OpenCL and Vulkan export pictures differ. `profile-5co_lv1o/gpu-xt5-export-render.log` |
| gpu/d750/fit | 101.983 → 102.404 (+0.421) | 159.591 → 218.826 (+59.234) | endpoint verified. `profile-5co_lv1o/gpu-d750-fit.log` |
| gpu/d750/exposure | 22.762 → 24.507 (+1.745) | 13.851 → 15.742 (+1.891) | endpoint verified. `profile-5co_lv1o/gpu-d750-exposure.log` |
| gpu/d750/zoom | 42.983 → 45.052 (+2.069) | 21.811 → 19.992 (-1.818) | endpoint verified. `profile-5co_lv1o/gpu-d750-zoom.log` |
| gpu/d750/export-render | — | — | OpenCL and Vulkan export pictures differ. `profile-5co_lv1o/gpu-d750-export-render.log` |
| gpu/d850/fit | 166.834 → 168.743 (+1.909) | 278.409 → 347.190 (+68.781) | endpoint verified. `profile-5co_lv1o/gpu-d850-fit.log` |
| gpu/d850/exposure | 21.524 → 23.648 (+2.124) | 10.215 → 8.031 (-2.184) | endpoint verified. `profile-5co_lv1o/gpu-d850-exposure.log` |
| gpu/d850/zoom | 59.607 → 58.624 (-0.983) | 18.233 → 22.754 (+4.521) | endpoint verified. `profile-5co_lv1o/gpu-d850-zoom.log` |
| gpu/d850/export-render | — | — | OpenCL and Vulkan export pictures differ. `profile-5co_lv1o/gpu-d850-export-render.log` |

| Backend / camera / action | Group | darktable ms (share) | LUMINEXIS ms (share) |
| --- | --- | ---: | ---: |
| cpu/xt5/fit | exposure + colorin + channelmixerrgb + colorbalancergb + sigmoid + colorout | 35.000 (11.2%) | 14.540 (5.0%) |
| cpu/xt5/fit | not assigned | 277.835 (88.8%) | 273.544 (95.0%) |
| cpu/xt5/exposure | exposure + colorin + channelmixerrgb + colorbalancergb + sigmoid + colorout | 35.000 (98.4%) | 11.720 (90.2%) |
| cpu/xt5/exposure | not assigned | 0.561 (1.6%) | 1.268 (9.8%) |
| cpu/xt5/zoom | not assigned | 46.301 (100.0%) | 24.851 (100.0%) |
| cpu/xt5/export-render | exposure + colorin + channelmixerrgb + colorbalancergb + sigmoid + finalscale + colorout | 1247.000 (86.6%) | 459.867 (65.5%) |
| cpu/xt5/export-render | not assigned | 193.043 (13.4%) | 242.086 (34.5%) |
| cpu/d750/fit | exposure + colorin + channelmixerrgb + colorbalancergb + sigmoid + colorout | 31.000 (18.9%) | 11.530 (10.7%) |
| cpu/d750/fit | not assigned | 133.351 (81.1%) | 95.919 (89.3%) |
| cpu/d750/exposure | exposure + colorin + channelmixerrgb + colorbalancergb + sigmoid + colorout | 32.000 (95.9%) | 10.960 (91.4%) |
| cpu/d750/exposure | not assigned | 1.356 (4.1%) | 1.025 (8.6%) |
| cpu/d750/zoom | not assigned | 41.246 (100.0%) | 15.633 (100.0%) |
| cpu/d750/export-render | exposure + colorin + channelmixerrgb + colorbalancergb + sigmoid + finalscale + colorout | 765.000 (91.0%) | 262.159 (71.9%) |
| cpu/d750/export-render | not assigned | 75.322 (9.0%) | 102.216 (28.1%) |
| cpu/d850/fit | exposure + colorin + channelmixerrgb + colorbalancergb + sigmoid + colorout | 33.000 (12.6%) | 12.740 (7.8%) |
| cpu/d850/fit | not assigned | 229.458 (87.4%) | 150.026 (92.2%) |
| cpu/d850/exposure | exposure + colorin + channelmixerrgb + colorbalancergb + sigmoid + colorout | 33.000 (93.7%) | 10.660 (91.9%) |
| cpu/d850/exposure | not assigned | 2.201 (6.3%) | 0.939 (8.1%) |
| cpu/d850/zoom | not assigned | 43.648 (100.0%) | 16.263 (100.0%) |
| cpu/d850/export-render | exposure + colorin + channelmixerrgb + colorbalancergb + sigmoid + finalscale + colorout | 1508.000 (93.1%) | 499.280 (76.4%) |
| cpu/d850/export-render | not assigned | 112.368 (6.9%) | 153.820 (23.6%) |
| gpu/xt5/fit | not assigned | 252.592 (100.0%) | 351.260 (100.0%) |
| gpu/xt5/exposure | not assigned | 22.343 (100.0%) | 7.583 (100.0%) |
| gpu/d750/fit | not assigned | 102.404 (100.0%) | 218.826 (100.0%) |
| gpu/d750/exposure | not assigned | 24.507 (100.0%) | 15.742 (100.0%) |
| gpu/d750/zoom | not assigned | 45.052 (100.0%) | 19.992 (100.0%) |
| gpu/d850/fit | not assigned | 168.743 (100.0%) | 347.190 (100.0%) |
| gpu/d850/exposure | not assigned | 23.648 (100.0%) | 8.031 (100.0%) |
| gpu/d850/zoom | not assigned | 58.624 (100.0%) | 22.754 (100.0%) |
<!-- P859 B END -->

### C. Module inventory

Historical port data are excluded. Each entry below gives the outstanding measurement dependency. The full-frame isolated CPU demosaic driver captures the actual post-highlights CFA from darktable, verifies the same hash and CFA geometry on both sides, warms each implementation once, then times the module call with fixture I/O and zeroing outside the clock.

On the X-T5 whole sensor, one-pass Markesteijn is slightly behind on LUMINEXIS. It took longer in 16 of 21 pairs and added 3.2 ms at the median of the paired differences. The paired median time ratio was 1.022, with a 95% interval from 1.002 to 1.080. All 39,814,656 RGB pixels matched exactly. This is a directional result. The difference does not meet the report's requirement for a ranked gap to exceed the run spread.

For the rawprepare and temperature rows, the benchmark copy of darktable's CPU pipe captures the incoming mosaic, committed settings and output. Both kernels get one warm-up with matching input and preallocated output. The native Bayer temperature call uses its normal in-place route. Its input is restored outside the clock. X-Trans uses a separate output. A row records the actual stage ROI during the Fit or export replay. Those pre-demosaic ROIs can be much larger than the final Fit image.

For each camera, the Fit and export captures of rawprepare and temperature had identical hashes, including the inputs, settings and reference outputs. X-T5 temperature's small direction change across the two render routes occurred on identical work. The measured ranges overlap. D750 Sigmoid Fit used its actual 1,169 × 781 Rec.2020 input and the stock 1,024-pixel CPU strip kernel. Its output agreed on every RGB lane.

The D750 Exposure driver replayed the effective default and the +0.15 EV history setting with the actual camera-RGB input. The Color Output check used the actual Lab input, a linear Rec.2020 matrix, relative colorimetric intent and no soft proof. Both Color Output sizes used 32 workers and one warm-up with preallocated buffers. The timed call excludes the upstream Lab handoff and buffer I/O. Both ranges are disjoint. Full size adds 9.198 ms and Fit adds 0.613 ms at the median with exact RGB. The native matrix route has an AVX2/FMA implementation with 1,024-pixel work bands. The replay confirms the cost of the module call, while the reason for the difference within that call remains open.

The module scope review checked both Color Output cases and full-size Sigmoid. Sigmoid received the captured linear Rec.2020 buffer after grading and the identical active settings. The full-frame call used the sensor-size ROI at scale 1. It ran once, with no cache reuse during the clock, and matched all RGB lanes. The production export fuses Sigmoid into the group reported in Part B, so this isolated measurement describes the kernel and its scheduling in the standalone call.

Four-control sharpening used a common stock linear Rec.2020 input hash for each size, default controls and 32 host workers. The CPU timing includes its conversion and sharpening. Vulkan reports the resident Sharpen device span and later reads the packed display buffer separately. The two endpoints have different output formats. The recordings establish repeatability for each backend and show that active sharpening changes the image. Setup was about 210 ms on Vulkan, and the first active warm-up took 249.5 ms at Fit and 261.0 ms at full size. This warm-up includes deferred initialization and was excluded from the seven samples. Separate upload was 8.8 and 168.3 ms respectively. Median display read-back was 1.1 and 27.2 ms respectively.

The two standalone GPU demosaic probes compared the same real post-highlights CFA on the same RTX 4090 at full extent. Both exceeded the linear threshold. Their camera-RGB outputs need a common camera-to-working-space transform for a perceptual comparison. A resident-device timing also needs a different interface because the current standalone driver includes host transfers.

<!-- P859 C BEGIN -->
| Camera | CPU method | darktable ms | LUMINEXIS ms | Max linear error | Log |
| --- | --- | ---: | ---: | ---: | --- |
| xt5 | Markesteijn 1-pass | 134.542/143.641/170.908 | 142.229/150.055/159.412 | 0 over 39814656 pixels | LUMINEXIS behind, 95% paired median interval 1.002 to 1.080 (21 pairs). `demosaic-glw386c3/xt5.log` |
| d750 | RCD | 41.312/41.919/49.922 | 28.012/29.562/33.632 | 0 over 24321024 pixels | LUMINEXIS ahead, 95% paired median interval 0.585 to 0.765 (7 pairs). `demosaic-glw386c3/d750.log` |

| Module / camera / CPU route | Stage ROI | darktable ms | LUMINEXIS ms | Proof / disposition |
| --- | --- | ---: | ---: | --- |
| temperature/d750/fit | 6032 × 4032, scale 1 | 3.160/3.706/3.752 | 2.438/2.629/2.811 | max linear 0, 0 unequal samples. `cpu-modules-9tltn21b/temperature-d750-fit.log` |
| temperature/d750/export-render | 6032 × 4032, scale 1 | 2.952/3.441/4.131 | 2.513/2.603/2.754 | max linear 0, 0 unequal samples. `cpu-modules-9tltn21b/temperature-d750-export-render.log` |
| temperature/xt5/fit | 7728 × 5152, scale 1 | 5.576/5.912/6.780 | 6.052/6.722/7.008 | max linear 0, 0 unequal samples. `cpu-modules-9tltn21b/temperature-xt5-fit.log` |
| temperature/xt5/export-render | 7728 × 5152, scale 1 | 5.856/6.317/6.488 | 5.628/6.084/6.481 | max linear 0, 0 unequal samples. `cpu-modules-9tltn21b/temperature-xt5-export-render.log` |
| rawprepare/d750/fit | 6032 × 4032, scale 1 | 3.236/3.488/4.036 | 2.352/2.843/3.308 | max linear 0, 0 unequal samples. `cpu-modules-9tltn21b/rawprepare-d750-fit.log` |
| rawprepare/d750/export-render | 6032 × 4032, scale 1 | 3.237/3.411/3.581 | 2.727/2.835/3.416 | max linear 0, 0 unequal samples. `cpu-modules-9tltn21b/rawprepare-d750-export-render.log` |
| rawprepare/xt5/fit | 7728 × 5152, scale 1 | 5.888/6.104/6.775 | 4.532/4.968/6.782 | max linear 0, 0 unequal samples. `cpu-modules-9tltn21b/rawprepare-xt5-fit.log` |
| rawprepare/xt5/export-render | 7728 × 5152, scale 1 | 5.906/6.248/6.535 | 4.578/5.305/5.799 | max linear 0, 0 unequal samples. `cpu-modules-9tltn21b/rawprepare-xt5-export-render.log` |
| sigmoid/d750/fit | 1169 × 781, scale 0.1937997 | 3.047/3.696/4.790 | 1.459/1.839/2.379 | max linear 0, 0 unequal samples. `cpu-modules-9tltn21b/sigmoid-d750-fit.log` |
| sigmoid/d750/export-render | 6032 × 4032, scale 1 | 81.524/85.300/88.730 | 28.318/28.946/29.801 | max linear 0, 0 unequal samples. `cpu-modules-9tltn21b/sigmoid-d750-export-render.log` |
| exposure/d750/fit | 1169 × 781, scale 0.1937997 | 0.273/0.377/0.571 | 0.161/0.247/0.408 | max linear 0, 0 unequal samples. `cpu-modules-tqg0nuxg/exposure-d750-fit.log` |
| exposure/d750/export-render | 6032 × 4032, scale 1 | 14.310/14.688/14.996 | 15.021/15.362/16.120 | max linear 0, 0 unequal samples. `cpu-modules-tqg0nuxg/exposure-d750-export-render.log` |
| exposure-active/d750/fit | 1169 × 781, scale 0.1937997 | 0.290/0.331/0.462 | 0.116/0.242/0.514 | max linear 0, 0 unequal samples. `cpu-modules-tqg0nuxg/exposure-active-d750-fit.log` |
| exposure-active/d750/export-render | 6032 × 4032, scale 1 | 14.790/15.153/15.468 | 15.034/15.618/16.427 | max linear 0, 0 unequal samples. `cpu-modules-tqg0nuxg/exposure-active-d750-export-render.log` |
| colorout/d750/fit | 1169 × 781, scale 0.1937997 | 0.339/0.419/0.484 | 0.881/1.032/1.426 | max linear 0, 0 unequal samples. `cpu-modules-tqg0nuxg/colorout-d750-fit.log` |
| colorout/d750/export-render | 6032 × 4032, scale 1 | 12.001/12.386/13.376 | 21.219/21.584/22.089 | max linear 0, 0 unequal samples. `cpu-modules-tqg0nuxg/colorout-d750-export-render.log` |

| Four-control sharpening | Stage ROI | LUMINEXIS ms | Scope / status |
| --- | --- | ---: | --- |
| d750/fit/cpu | 1169 × 781, scale 0.1937997 | 7.520/7.735/8.600 | no darktable counterpart. Seven outputs repeated exactly on this backend. `native-sharpen-q9abu67p/fit-cpu.log` |
| d750/fit/gpu | 1169 × 781, scale 0.1937997 | 0.161/0.162/0.177 | no darktable counterpart. Seven outputs repeated exactly on this backend. `native-sharpen-q9abu67p/fit-gpu.log` |
| d750/full/cpu | 6032 × 4032, scale 1 | 84.473/87.878/91.397 | no darktable counterpart. Seven outputs repeated exactly on this backend. `native-sharpen-q9abu67p/full-cpu.log` |
| d750/full/gpu | 6032 × 4032, scale 1 | 6.157/6.185/6.842 | no darktable counterpart. Seven outputs repeated exactly on this backend. `native-sharpen-q9abu67p/full-gpu.log` |

Standalone full-sensor GPU demosaic proof. The available driver includes host transfers, so it supplies picture evidence only.
- d750 had picture differs, max linear 0.00101805, 83 lanes above 1e-5 across 24321024 pixels. `demosaic-h38l0myi/d750.log`
- xt5 had picture differs, max linear 0.0175617, 4386 lanes above 1e-5 across 39814656 pixels. `demosaic-h38l0myi/xt5.log`
<!-- P859 C END -->

| Module | Fresh status |
| --- | --- |
| rawprepare | Measured on CPU at the D750 and X-T5 stage ROIs used for Fit and export. A resident GPU comparison needs the same packed RAW and effective settings. |
| temperature | Measured on CPU at the D750 and X-T5 stage ROIs used for Fit and export. GPU needs resident calls with a completion barrier on both sides. |
| highlights | Unmeasured. The stage needs the same white-balanced CFA, clipping settings and requested extent. Opposed also needs a matching cold or retained whole-sensor estimate before timing. The other six methods each need their actual context and parameters. |
| Bayer demosaic | D750 full-sensor CPU RCD measured. GPU RCD exceeded the linear agreement limit. Fit needs a matched demosaic-plus-resampling boundary. PPG, VNG4, LMMSE, AMaZE, dual, monochrome, photosite color and preview modes need matched dispatch and supported ROI definitions. |
| X-Trans demosaic | X-T5 full-sensor CPU Markesteijn 1-pass measured. Its standalone GPU proof exceeded the linear agreement limit. Fit needs a matched demosaic-plus-resampling boundary. The alternate Markesteijn, VNG, dual and FDC paths need matched context, worker counts and device execution. |
| denoiseprofile | Unmeasured. Needs post-demosaic buffer, per-camera noise profile and wavelets and non-local means (including auto modes). |
| lens correction | Unmeasured. Needs matched lens database, metadata and correction mode (Lensfun, embedded or vignette), with the same expanded input ROI. |
| rotatepixels | Unmeasured. D750 and X-T5 are not diagonal sensors. Active use needs a diagonal Fuji input and matched transformed ROI. |
| ashift | Unmeasured. Needs matched active keystone geometry and interpolation at the same padded input ROI. |
| flip | Unmeasured. Needs active orientation with the same oriented ROI. |
| crop | Unmeasured. Needs active crop and matching input and output offsets. |
| exposure | Measured on D750 CPU at Fit and full size with default and +0.15 EV history values. All RGB lanes matched. The resident GPU comparison remains open. |
| colorin | Unmeasured. Needs matching camera matrix or ICC LUT and input/output profile buffers. |
| channelmixerrgb | Unmeasured. Needs shared working RGB and identical adaptation context. |
| colorbalancergb | Unmeasured. Needs shared working RGB and matching grading parameters and profile. |
| colorequal | Unmeasured. Needs common working RGB, scale, profile and an active hue edit. |
| rgbcurve | Unmeasured. Needs common working RGB, matching curve, LUT and profile. |
| toneequal | Unmeasured. Needs common working RGB and luminance mask setup. Darktable has no OpenCL path. |
| shadhi | Unmeasured. Needs common Lab data with matching Gaussian and bilateral support and scale. |
| bilat | Unmeasured. Local contrast needs common input and matching Laplacian and bilateral settings and context. |
| atrous | Unmeasured. Needs common Lab input and matching wavelet settings, extent and scale. |
| sharpen | Native four-control sharpening measured on D750 at Fit and full size, on CPU and Vulkan. No darktable counterpart for the complete control. The shared USM component needs common Lab data and matched radius, amount and threshold. |
| hazeremoval | Unmeasured. Darktable's module needs a common input and matching image statistics. The product Dehaze control needs a native-only measurement wherever it uses different work. |
| basecurve | Unmeasured. Needs common working RGB, matching LUT, fusion modes and documented thread-sensitive behavior. |
| filmicrgb | Unmeasured. Needs common working RGB, matching profile, current and alternate color science and highlight reconstruction states. |
| sigmoid | The D750 default CPU mode was measured at Fit and full size. The replay uses captured linear Rec.2020 and effective parameter bytes. Fit uses the stock strip routine. The isolated full-frame clock uses the whole-image entry point, while stock export can fuse the module into the strip group measured in Part B. Other methods and the resident GPU path are open. |
| AgX | Unmeasured. Needs common working RGB, matching gamut, display and look parameters. |
| finalscale | Unmeasured. Needs matched source pixels, exact resampling ROI and ratio, and each of the four filters. |
| colorout | D750 CPU Lab-to-linear Rec.2020 matrix route measured at Fit and full size. The resident GPU comparison and ICC variants remain open. Soft proof and gamut check require matching proof profile settings. |
| gamma | Unmeasured. Needs common input and a comparable display-buffer boundary. The float Develop terminal bypasses gamma. |
| Texture | Unmeasured. No darktable counterpart. The atrous component needs a shared Lab input and matching wavelet settings. The complete product control also retains only the luma result. |
| Clarity | Unmeasured. No darktable counterpart. The bilat component needs matching local Laplacian context and settings. |
| Dehaze | Unmeasured. No darktable counterpart for the adaptive product control. The shared hazeremoval calculation needs a matching input and atmospheric estimate. |
| Defringe | Unmeasured. No darktable counterpart. Needs a native replay with the same colour profile, fringe regions and dispatch as Develop. |
| Masks and blending | Unmeasured. Needs common pre/post-module inputs, same mask and blend state and geometry. |
| AI masks and denoise | Unmeasured. No darktable counterpart for the product models. Needs installed weights and a native driver. |

## 4. Open work

All requested whole-action slots have a disposition. The stage work still needs matched CPU RAW and detail boundaries, per-module ownership of GPU events, and separate RAW decode, transfer and terminal clocks. The module inventory records the fixtures, geometry and processing boundaries still needed for each entry. The standalone resident GPU tool has been demonstrated for native sharpening. It has no equivalent darktable interface in this benchmark yet.

JPEG with file publication requires an equivalent production render and encode route. Darktable exposes explicit chroma subsampling in its JPEG format module. The inherited benchmark publishes float TIFF only. JPEG needs a verified common profile, quality, subsampling, dimensions, and equivalent encode and file boundaries before timing.

Both products offer explicit 4:4:4 and q95. Darktable's JPEG path consumes a packed 8-bit buffer after its output conversion and writes optimized scanlines. The production LUMINEXIS path normally includes four-control sharpening, then runs its own RGB conversion and optimized JPEG encoder before synced temporary publication. The common-history float driver uses the Lab export route with sharpening disabled. Matching JPEG settings alone does not establish equivalent quantized input or write semantics, so this task has no JPEG-to-file ratio.

## 5. Reproduction and proof

The worktree is based on `0a652c1fdf403723780735a8f45a9ef0d759f445` and includes the X-Trans CPU detail update. The machine has an i9-13900K with 32 logical CPUs and an RTX 4090. The shipped `libdarktable.dll` used by the headless driver has SHA-256 `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`. The sibling P8-44 harness supplied the method and archived geometry. Every timing series in this report was started fresh in this task.

The controller hashes originals and each task-local copy before and after a row. The proof checks decoded mosaic dimensions and SHA-256, enabled module order and parameter hashes, ROI and scale, 32 host workers, physical adapter, the float terminal and per-step RGB. The float comparators accept max linear error at most 1e-5 or maximum Delta E 2000 below 0.5. Float outputs have no 16-bit quantization step in this run. Each of the seven timed pairs supplies fresh output hashes and must agree with the proof, including its own cache counters and route.

The 1080p audit reconstructed 51 seven-pair series from their logs. Three GPU Highlights series failed cache review and the three GPU export proofs failed before timing. The three largest admitted speed differences were D850 GPU pan, D850 GPU Loupe and D750 CPU Saturation. The D850 GPU detail replays used the same RTX 4090, 32 workers, scale 1 and 32-pixel outer context. Both drew a new rectangle after the same prelude. The native camera render counter advanced once per request while its uploaded source stayed resident. Darktable had no pipe checkpoint hits for the new rectangles. The maximum differences were ΔE2000 0.14931 for pan and 0.00715 for Loupe. On D750 CPU Saturation both engines ran the three effective saturation values at 1,169 × 781. Darktable had one upstream checkpoint hit per edit and the native RAW and demosaic counts stayed constant. The worst linear difference over the edit sequence was 4.65e-6.

The full audit reconstructed 86 seven-pair series. D850 GPU pan at 1080p and both Nikon CPU Loupe rows at 4K had the largest relative differences. Both 4K Loupe replays requested the same 384 × 384 rectangle with a 448 × 448 context after Fit. Darktable logged one retained checkpoint hit on each camera. LUMINEXIS reused its Bayer sensor checkpoint, with no new full-frame demosaic. D750 Loupe was bit-identical and D850 differed by at most 1.14e-6 in linear RGB.

- D750 original SHA-256 `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665`
- D850 original SHA-256 `0c9438258ddae5260b9f5a1aace6658a723f1cb1acace3a6cb507116dc6da4f2`
- X-T5 original SHA-256 `b2a067e7fda16338f15c2532caa12b238b2415dc1c75a96a6d24d3445cfd0ae3`

Run from the worktree root. The checkpoint skips completed rows. Resume with `whole` and the existing binaries. The controller refuses to combine rows across a binary change. Use `--retry-blocked` to retry a recorded failure. Raw logs and checkpoints stay in `D:/Dev-temp/luminexis/P8-59`.

```powershell
$P859Python = 'C:/msys64/ucrt64/bin/python.exe'
& $P859Python bench/p859/run.py build
& $P859Python bench/p859/run.py build-proof
& $P859Python bench/p859/run.py whole --windows 1080p
& $P859Python bench/p859/run.py audit
& $P859Python bench/p859/run.py report
& $P859Python bench/p859/run.py isolated --cameras d750 xt5
& $P859Python bench/p859/run.py build-cpu-modules
& $P859Python bench/p859/run.py cpu-modules
& $P859Python bench/p859/run.py build-profile
& $P859Python bench/p859/run.py profile
& $P859Python bench/p859/run.py whole --windows 4k
& $P859Python bench/p859/run.py build-cpu-points
& $P859Python bench/p859/run.py cpu-points
& $P859Python bench/p859/run.py gpu-demosaic-proof --cameras d750 xt5
& $P859Python bench/p859/run.py native-sharpen
& $P859Python bench/p859/run.py cpu-parity
& $P859Python bench/p859/run.py cpu-cache-check
```

The Develop replay uses archived physical Fit bounds of 1,169 × 782 and 2,785 × 1,862, for the 1080p and 4K windows respectively. The 100% and pan requests are 1,024 × 768 for 1080p and 2,048 × 1,536 for 4K. Loupe is 384 × 384. The order alternates for seven fresh process pairs. Fit measures the cold retained pipe after decode and device setup. Edits report the median of three successive steps per process pair. Export runs at the sensor extent once per camera/backend.

The common XMP sets linear Rec.2020 output and relative colorimetric intent. Its baseline colorbalancergb sets contrast to 0.035 and global saturation to 0.015. After the Fit prime, the edit cases set Exposure to 0.15, 0.30 and 0.45 EV, Contrast to 0.01, 0.02 and 0.03, Saturation to 0.02, 0.04 and 0.06, or Shadows and Highlights' highlights control to −2, −4 and −6 with shadows neutral. The replay compares those exact parameter bytes across both engines.

Both engines use the same Win32 process lifetime peaks for private commit and working set. GPU runs additionally sample per-PID dedicated and shared WDDM bytes every 50 ms. These include process setup and teardown and can miss allocation spikes between samples. CPU-only runs have no graphics counter. The separate resources should not be summed. The inherited test configuration uses darktable's large resource level and a 3 GiB native buffer-pool budget. The results apply to those settings.

The controller samples `\Processor Information(_Total)\% Processor Performance` every 250 ms during a pair. It discards and repeats a row if any interval falls below 130% or the pair median falls below 145%. Each row starts with the same 32-worker compression reference, which runs at about 145% across all cores. Its median floor is 140% and its time ceiling is 125% of the median of three initial normal-speed reference runs. The ceiling is stored in `stage2-speed-reference-32.txt`. The first X-T5 detail rows passed the earlier, stricter 145% floor for each individual interval, with the shorter reference workload. Engine order alternates over seven admitted whole-action pairs.

The optional proof executable parallelizes the existing ΔE2000 calculation outside the render clocks. On the first distinct comparison at each endpoint it must reproduce the serial comparator's complete output and exit status. Both timed executables and the perceptual thresholds stay the same.

### X-Trans CPU source review

- Opposed highlights keeps four chroma floats, a clipped flag and a hash in the document's `StockCache`. A detail call copies that entry into its local cache by value. The upstream key includes the effective RAW prepare, temperature, highlights and demosaic history. Rebinding to a different decoded source clears the cache. The explicit reference-worker count is part of the cache lookup because it can change the reduction order. The cached estimate covers the whole sensor, so switching detail windows does not require a different estimate.
- One-pass Markesteijn retains scratch in a process-wide mutex. Each render takes ownership of the available pool and workers borrow separate buffers. Concurrent renders can allocate independent pools and replace each other's spare pool on completion. This can change temporary memory use and reuse, while the pixel buffers remain separately owned. Three-pass Markesteijn has a local pool. The data consumed by the one-pass tile jobs are overwritten for each tile, including the derivative and score neighbourhoods. The job split depends on worker count and retains the same tile grid and final border interpolation.
- The one-pass spare pool outlives a photo and remains until a subsequent render replaces it or the process exits. Each scratch entry contains 19 f32 planes and four byte planes of 122 × 122 entries. At 32 entries that is 38,103,040 bytes (36.34 MiB) of vector payload, plus allocator and vector overhead. Two simultaneous renders can allocate comparable scratch sets. This is a source-derived memory account. Fit/export process peaks are measured separately.

The independent cache driver exercised X-T5 highlights clip, white-balance red gain and the rawprepare white point. Each edit changed the returned window. The cold control matched the window both before and after a Fit prime. Switching the same cache to D750 and back to X-T5 matched controls at the same cache state. Two concurrent X-T5 windows matched their serial controls. All seven recorded output hashes agreed at 1, 8 and 32 workers. The D750 control compares cold with cold and Fit-primed with Fit-primed because the latter can reuse a Bayer sensor checkpoint. Evidence is in `stage2-cache-check.log` and `stage2-cache-check.json`.

<!-- P859 PARITY BEGIN -->
The Stage 1 and fresh CPU proofs have matching native float-buffer SHA-256 values for 15 of 15 checked actions. The failed clock period has no bearing on these output hashes. The groups include these render steps per replay.
- 1080p/cpu/xt5/zoom had 2 identical buffers.
- 1080p/cpu/xt5/pan had 3 identical buffers.
- 1080p/cpu/xt5/loupe had 2 identical buffers.
- 1080p/cpu/xt5/fit had 1 identical buffer.
- 1080p/cpu/xt5/export-render had 1 identical buffer.
- 1080p/cpu/d750/fit had 1 identical buffer.
- 1080p/cpu/d750/zoom had 2 identical buffers.
- 1080p/cpu/d750/pan had 3 identical buffers.
- 1080p/cpu/d750/loupe had 2 identical buffers.
- 1080p/cpu/d750/export-render had 1 identical buffer.
- 1080p/cpu/d850/fit had 1 identical buffer.
- 1080p/cpu/d850/zoom had 2 identical buffers.
- 1080p/cpu/d850/pan had 3 identical buffers.
- 1080p/cpu/d850/loupe had 2 identical buffers.
- 1080p/cpu/d850/export-render had 1 identical buffer.
<!-- P859 PARITY END -->

The Win32 process, free-memory and GPU counters stay in the bench controller. A macOS run would need Mach process and memory counters, a matching headless darktable build, and Metal command-buffer completion and device memory accounting. This work adds no dependency to the app.

The final audit reconstructed 86 seven-pair series from their logs. The ledgers recorded zero faults from the specified crash codes. All three original RAW hashes were checked again after the final run and matched the values above. The task directory occupied 4.350 GiB, including 1.756 GiB in `target`, after removing Stage 2 scratch files. The Stage 1 checkpoint, executable, logs and prior scratch were retained.
