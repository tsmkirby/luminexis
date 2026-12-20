# P5-26 Solved colour advice

## Baseline

P5-22 provided the legacy offscreen timing harness. P5-23's strict size gate rejected every size it tested. Its full-size sigmoid replay matched the displayed Fit, while the reduced-input CPU replay and GPU replay agreed with each other on the substantially different Z 6 II score. That evidence localizes the reported baseline error upstream of GPU score reduction. P5-24's least-squares endpoint conflicts establish that target distance alone cannot order Amount by fit.

Recorded SHA-256 for all 118 files in the two read-only corpus junctions before testing. The manifest is in luminexis/target/p526-originals-before.csv. The first offline build uses the single worktree target.

## Checkpoint diagnosis

On the RTX 4090 Vulkan device, both the tiny native-grade and tiny analysis gates passed. The grade gate measured zero identity error and a maximum active error of 3.5762787e-7.

The four-photo sizing rerun compared the same displayed Fit, the new GPU evaluator on its exact sample positions, and a 128 px reduction of the already-mapped Fit. Z 6 II measured 44.62341%, 44.62174% and 24.11677% respectively. Reducing before sigmoid gave 24.13247% and the previous 27.02535-point maximum trial error. The change persists when the box filter moves after sigmoid. Avoiding spatial averaging recovers the displayed score. The matching-size set is still empty for the legacy 128–512 px checks. The exact Fit baseline comparisons were D750 36.53941%/36.53939%, Leica 25.49727%/25.49726%, and Canon 47.26476%/47.26477%. See luminexis/target/p526-sizing.log.

An initial run on the first 12 files passed the real-render monotonic and 100% skin checks. It used the first GPU sweep implementation, before the final encoded-pixel confirmation and preview caching changes. This run includes examples on both sides of the latency goal, so neither target is established by it. See luminexis/target/p526-initial-corpus.log.

## Full-corpus timing and score comparison

The audit attempted all 104 RAW paths, including the camera-family directories under rawspeed and both junctions. It selected Square per photo and Complementary for the separate Canon CR3 fixture. Before is the legacy search plus its nine-point sweep from the first complete pass. After is the final batched implementation in a second pass using the same Fit bounds and selected relationships. Timings are wall-clock milliseconds. WB release includes the new Fit for a direct Tint commit. A live drag can reuse its already-rendered Fit. The worker timing excludes window presentation. Old fit is the legacy search's verified recommendation when it offered one. At 100% and Reachable are the final solver's confirmed fit scores, in percent.

```text
 #    Before    After  WB release    WB Fit  Old fit  At 100%  Reachable  Path below bench/work
  0   2710.76    73.10      134.59     61.95    47.91    49.11      49.11  corpus\canon.cr3
  1    448.23    67.15      180.98     63.98    37.38    45.90      45.90  corpus\d750.nef
  2   1799.84    80.04      158.22     51.20        -    25.50      29.57  corpus\leica.dng
  3   2643.33   101.70      154.57     59.40        -    44.62      59.73  corpus\z62.nef
  4    127.47    82.37      151.38     52.26        -    26.30      26.30  fullcorpus\fujifilm\Fujifilm_-_GFX100S_-_14bit_14bit_lossless_compressed_(4_3).RAF
  5   2765.79   107.59      166.59     57.78    63.75    67.78      67.78  fullcorpus\fujifilm\Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF
  6   4154.79   181.98      187.40     58.27    67.51    66.54      68.06  fullcorpus\hasselblad\Hasselblad_-_X2D_100C_-_16bit_(4_3).3FR
  7    501.91   100.38      194.50     56.30    37.38    45.90      45.90  fullcorpus\nikon\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF
  8   2247.56   119.46      178.31     60.06        -    44.74      51.16  fullcorpus\nikon\Nikon_-_D780_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF
  9    598.41   112.47      181.01     61.52    52.45    55.31      56.24  fullcorpus\nikon\Nikon_-_D850_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF
 10    537.78   126.42      169.04     53.71    53.29    56.63      56.63  fullcorpus\nikon\Nikon_-_Z_5_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF
 11   2669.28   117.32      174.51     63.66        -    44.62      59.73  fullcorpus\nikon\Nikon_-_Z_6_2_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF
 13   3018.23   158.19      157.86     57.08        -    56.34      64.89  fullcorpus\nikon\Nikon_-_Z_9_-_8bit_8bit_compressed_(3x2).NEF
 14   1266.86    91.25      156.15     60.72        -    27.07      27.07  fullcorpus\nikon\Nikon_-_Z_f_-_14bit_14bit_compressed_(3x2).NEF
 15    547.05    75.45      140.33     48.62        -    30.56      30.56  fullcorpus\rawspeed\canon\Canon_-_Canon_PowerShot_A610_-_10bit_10bit_CHDK_ver._1.5.1_(4_3).CRW
 17   3628.41   105.97      268.82    168.87        -    64.79      64.79  fullcorpus\rawspeed\canon\Canon_-_EOS_50D_-_sRAW1_(mRAW)_(3_2).CR2
 18     72.00   106.69      302.25    178.88        -    26.99      27.22  fullcorpus\rawspeed\canon\Canon_-_EOS_5D_Mark_III_-_sRAW1_(mRAW).CR2
 19   3618.85   101.13      142.64     60.89        -    52.41      53.73  fullcorpus\rawspeed\canon\Canon_-_EOS_6D_-_RAW.CR2
 20   3105.07   107.16      225.53    135.98        -    52.43      54.52  fullcorpus\rawspeed\canon\Canon_-_EOS_6D_-_sRAW2_(sRAW).CR2
 21    644.91   127.92      191.40     60.06        -    26.10      26.72  fullcorpus\rawspeed\canon\Canon_-_EOS_D30_-_RAW_(3_2).CRW
 22   2403.51   111.22      139.12     49.52        -    52.81      54.64  fullcorpus\rawspeed\canon\Canon_-_PowerShot_S2_IS_-_10bit_10bit_DNG__CHDK_ver._1.0.0-1504_(4_3).CR2
 23    148.12    86.76      142.32     53.13        -    25.02      25.02  fullcorpus\rawspeed\canon\Canon_-_PowerShot_SX220_HS_-_CRW.CRW
 24   2283.51    88.97      160.22     57.64        -    30.75      30.75  fullcorpus\rawspeed\canon\Canon_-_Powershot_A640_-_10bit_10bit_CHDK_raw_dump_(4_3).CRW
 25    118.86   130.30      221.60     58.17        -    25.24      25.24  fullcorpus\rawspeed\dng\Adobe_DNG_Converter_-_Canon_EOS_5D_Mark_III_-_16bit_16bit_uncompressed_(3_2).DNG
 26      0.00     1.81       56.22     54.01        -        -          -  fullcorpus\rawspeed\dng\Apple_-_iPhone_6s_Plus_-_16bit_(4_3).DNG
 27   1655.97   149.32      158.14     56.27        -    74.43      79.82  fullcorpus\rawspeed\dng\Canon_-_PowerShot_SX40_HS_-_12bit_12bit_CHDK_ver._1.0.0-1925_(4_3).DNG
 28   2605.67    91.70      160.81     67.30        -    46.44      47.74  fullcorpus\rawspeed\dng\LG_-_H815_-_10bit_(16_9).dng
 29   1915.00   127.94      208.30    103.26        -    48.17      48.17  fullcorpus\rawspeed\dng\Leica_-_M10-R_-_16bit_compressed_(3_2).DNG
 30   2521.33   176.68      206.58     68.27        -    48.42      52.58  fullcorpus\rawspeed\dng\Leica_-_SL2_-_14bit_uncompressed_(3_2).DNG
 31   1823.68   121.30      212.91    114.29        -    49.13      56.04  fullcorpus\rawspeed\dng\OnePlus_-_One_-_10bit_(4_3).dng
 32   1867.61   146.80      341.29    123.52        -    33.30      37.38  fullcorpus\rawspeed\dng\Pentax_-_K-r_-_12bit_(3_2).DNG
 33    413.71    75.91      137.91     65.57    60.81    73.22      73.62  fullcorpus\rawspeed\dng\Ricoh_-_GR_-_12bit_(4_3).DNG
 34    299.06    91.52      131.92     37.75        -    52.56      53.36  fullcorpus\rawspeed\dng\Samsung_-_SM-G950U_-_16bit_(16_9).dng
 35   1534.70   112.60      128.52     37.88        -    63.85      80.22  fullcorpus\rawspeed\fujifilm\Fujifilm_-_FinePix_S2Pro_-_3_2.RAF
 36   2697.22   129.03      160.57     58.49        -    67.18      68.36  fullcorpus\rawspeed\fujifilm\Fujifilm_-_FinePix_S5000_-_4_3.RAF
 37   1602.42   113.29      151.36     55.06        -    47.42      53.56  fullcorpus\rawspeed\fujifilm\Fujifilm_-_FinePix_X100_-_12bit_12bit_uncompressed_(3_2).RAF
 38      0.00     1.96      140.70     55.38        -        -          -  fullcorpus\rawspeed\fujifilm\Fujifilm_-_X-E5_-_14bit_lossless_compressed_(3_2).RAF
 41   1128.60    99.28      161.62     59.73        -    49.63      49.63  fullcorpus\rawspeed\fujifilm\Fujifilm_-_X-T30_III_-_14bit_uncompressed_(3_2).RAF
 42   3360.64   155.65      146.95     63.04        -    55.84      60.80  fullcorpus\rawspeed\fujifilm\Fujifilm_-_X-T4_-_14bit_14bit_lossless_compressed_(3_2).RAF
 43   2064.87    65.75      149.08     63.29    24.83    24.46      24.46  fullcorpus\rawspeed\fujifilm\Fujifilm_-_X100T_-_14bit_14bit_uncompressed_(3_2).RAF
 44    418.10    62.37      121.45     53.45    45.71    49.22      49.22  fullcorpus\rawspeed\fujifilm\Fujifilm_-_X30_-_12bit_12bit_uncompressed_(4_3).RAF
 45   2163.94    83.15      178.24     58.06        -    54.88      54.88  fullcorpus\rawspeed\nikon\Nikon_-_1_J2_-_12bit_12bit_compressed_(Lossy_(type_2))_(3_2).NEF
 46   3657.84   110.56      129.80     56.11    73.76    82.38      87.65  fullcorpus\rawspeed\nikon\Nikon_-_Coolpix_P7800_-_12bit_12bit_compressed_((7))_(4_3).NRW
 47   2613.10   113.44      182.03     61.28        -    32.80      35.25  fullcorpus\rawspeed\nikon\Nikon_-_D100_-_12bit_12bit_compressed_(Uncompressed)_(3_2).NEF
 48    907.58    83.79      144.41     56.11        -    48.80      49.62  fullcorpus\rawspeed\nikon\Nikon_-_D1X_-_12bit_12bit_compressed_(3.0422960725076).NEF
 49   2145.79   131.00      166.60     57.00        -    47.01      48.26  fullcorpus\rawspeed\nikon\Nikon_-_D1X_-_12bit_12bit_uncompressed_(3.0422960725076).NEF
 50   2469.04   133.85      150.02     63.53    51.95    45.06      56.25  fullcorpus\rawspeed\nikon\Nikon_-_D2X_-_12bit_uncompressed_(3_2).NEF
 51      0.00     2.14      136.95    134.72        -        -          -  fullcorpus\rawspeed\nikon\Nikon_-_D4S_-_12bit_12bit_compressed_((8))_(3_2).NEF
 52   3480.41   111.00      295.00    171.05        -    50.81      60.47  fullcorpus\rawspeed\nikon\Nikon_-_D810_-_12bit_12bit_compressed_((8))__small_raw_(3_2).NEF
 53   2495.89    64.78      127.02     60.23    64.84    69.17      69.17  fullcorpus\rawspeed\nikon\Nikon_-_Z_fc_-_12bit_compressed_(Lossless)_(3_2).NEF
 54   2498.76    66.90      118.63     51.08    67.39    68.67      68.67  fullcorpus\rawspeed\nikon\Nikon_-_Z_fc_-_14bit_compressed_(Lossless)_(3_2).NEF
 55   2294.40    87.25      134.57     57.05        -    55.86      55.86  fullcorpus\rawspeed\olympus\OLYMPUS_-_STYLUS1_1s_-_16bit_(4_3).ORF
 56   2381.86   107.73      146.56     55.08        -    34.33      34.51  fullcorpus\rawspeed\olympus\OM_System_-_TG-7_-_16bit_(4_3).ORF
 57   1235.96   114.44      167.44     59.65        -    26.27      27.95  fullcorpus\rawspeed\olympus\Olympus_-_C5060WZ_-_12bit_(4_3).ORF
 58   2276.97    97.18      149.04     55.80        -    49.10      49.10  fullcorpus\rawspeed\olympus\Olympus_-_E-10_-_16bit_(4_3).ORF
 59   4495.18    73.89       93.83     58.27    83.71    82.93      85.61  fullcorpus\rawspeed\olympus\Olympus_-_E-M5_Mark_II_-_16bit_16bit__high-res__(4_3).ORF
 60    115.14    78.47      136.80     58.82        -    24.88      24.88  fullcorpus\rawspeed\other\Epson_-_R-D1_-_12bit_(3_2).ERF
 61   1745.59   100.29      173.45     56.23        -    47.48      67.71  fullcorpus\rawspeed\other\Hasselblad_-_H3D_-_16bit_(4_3).3FR
 62    382.35   140.57      161.78     57.71    39.49    38.90      46.79  fullcorpus\rawspeed\other\Kodak_-_DCS760C_-_12bit_(3_2).DCR
 63   1192.15    84.65      158.25     64.03        -    26.16      26.39  fullcorpus\rawspeed\other\Kodak_-_EasyShare_Z981.KDC
 64   1695.79    87.63      147.14     60.16        -    47.14      50.71  fullcorpus\rawspeed\other\Kodak_-_KODAK_P712_ZOOM_DIGITAL_CAMERA_-_NAN.KDC
 65     79.62    66.47      110.02     44.10        -    24.95      24.95  fullcorpus\rawspeed\other\Sinarback_-_Sinarback_eVolution_75__Sinar_p3___f3_-_16bit_(4_3).sti
 66   3337.68    93.02      152.19     59.24        -    58.30      58.30  fullcorpus\rawspeed\panasonic\Leica_-_D-LUX_4_-_3_2.RWL
 67   2782.07   137.84      215.00    103.56        -    48.41      48.41  fullcorpus\rawspeed\panasonic\Leica_-_D-LUX_5_-_16_9.RWL
 68    331.77    89.00      146.13     52.03    51.61    53.40      53.40  fullcorpus\rawspeed\panasonic\Leica_-_D-LUX_5_-_1_1.RWL
 69   2773.81    74.90      141.68     58.59        -    54.67      54.67  fullcorpus\rawspeed\panasonic\Leica_-_D-LUX_5_-_4_3.RWL
 70   3776.87   103.76      158.23     56.80    72.07    71.93      72.57  fullcorpus\rawspeed\panasonic\Leica_-_V-Lux_4_-_RWL_(4_3).RWL
 71    716.90   130.65      137.42     51.45    45.51    48.94      52.55  fullcorpus\rawspeed\panasonic\Panasonic_-_DC-S1RM2_-_2.00.RW2
 72    702.98   109.38      143.27     59.45    44.98    49.50      52.45  fullcorpus\rawspeed\panasonic\Panasonic_-_DC-S1RM2_-_2.71.RW2
 73    532.20   187.03      178.84     64.69    28.18    28.36      31.96  fullcorpus\rawspeed\panasonic\Panasonic_-_DC-S5M2_-_12bit_(3_2).RW2
 74    492.24   158.10      156.39     57.71    27.59    27.25      30.30  fullcorpus\rawspeed\panasonic\Panasonic_-_DC-S5M2_-_14bit_(3_2).RW2
 75   2784.82   134.93      250.81    130.69        -    34.05      35.61  fullcorpus\rawspeed\panasonic\Panasonic_-_DMC-LX7_-_16_9.RW2
 76    482.53   121.18      252.75     84.30    44.93    46.45      59.72  fullcorpus\rawspeed\pentax\Pentax_-_645D_-_14bit_14bit_compressed_(4_3).PEF
 77     66.28   129.32      191.00     59.57        -    25.24      25.26  fullcorpus\rawspeed\pentax\Pentax_-_K-5_II_s_-_14bit_(3_2).PEF
 78    349.46   103.16      176.08     61.06    35.20    34.80      45.57  fullcorpus\rawspeed\pentax\Pentax_-_K-r_-_12bit_compressed_(3_2).PEF
 79   2835.86    76.72      151.49     60.56        -    71.66      71.66  fullcorpus\rawspeed\pentax\Pentax_-_K10D_-_12bit_12bit_compressed_(3_2).PEF
 80   1322.82   104.04      178.33     59.65        -    30.76      33.97  fullcorpus\rawspeed\pentax\Pentax_-__ist_DL_-_12bit_(3_2).PEF
 81   1126.64    86.11      148.17     61.33        -    56.61      57.95  fullcorpus\rawspeed\pentax\Pentax_-__ist_DS_-_12bit_12bit_uncompressed_(3_2).pef
 82   1315.32   112.38      135.12     53.84        -    30.58      30.83  fullcorpus\rawspeed\pentax\Samsung_-_GX-1L_-_12bit_(3_2).PEF
 84     21.71    90.96      114.60     57.67        -    34.71      34.71  fullcorpus\rawspeed\samsung-phaseone\Leaf_-_Credo_40_-_IIQ_L_(4_3).IIQ
 87    962.17    47.12      118.64     47.27        -    49.03      49.03  fullcorpus\rawspeed\samsung-phaseone\Phase_One_-_P20+_-_IIQ_L_(1_1).IIQ
 88   2280.05    60.48      117.68     55.98    80.76    87.27      87.27  fullcorpus\rawspeed\samsung-phaseone\Phase_One_-_P40+_-_IIQ_S_(4_3).IIQ
 89    354.52    65.00      121.04     57.06    38.93    50.11      50.11  fullcorpus\rawspeed\samsung-phaseone\Samsung_-_EX1_-_14bit_(4_3).SRW
 90    535.74    87.83      139.38     61.79    44.59    53.13      53.13  fullcorpus\rawspeed\samsung-phaseone\Samsung_-_NX1_-_14bit_(3_2).srw
 91     82.49   107.11      168.71     62.07        -    49.74      49.74  fullcorpus\rawspeed\samsung-phaseone\Samsung_-_NX500_-_12bit_12bit_lossless_compression_(3_2).SRW
 92    591.14   102.44      188.99     63.33        -    49.50      49.50  fullcorpus\rawspeed\samsung-phaseone\Samsung_-_NX500_-_12bit_12bit_normal_compression_(3_2).SRW
 94   1768.03   152.20      201.24     61.06        -    41.53      47.92  fullcorpus\rawspeed\sony\MINOLTA_-_DYNAX_5D_-_3_2.MRW
 95   3248.09    89.84      181.82     98.35        -    74.08      74.08  fullcorpus\rawspeed\sony\Minolta_-_DiMAGE_5_-_4_3.MRW
 96    294.17    96.11      165.58     55.39    51.03    51.03      52.06  fullcorpus\rawspeed\sony\Minolta_-_Dynax_7D_-_3_2.MRW
 97   1847.44    82.46      218.37     60.15        -    31.61      33.99  fullcorpus\rawspeed\sony\Sony_-_DSLR-A200_-_12bit_12bit_compressed_(3_2).ARW
 99   3391.72    91.34      165.54     62.69    85.95    86.59      86.59  fullcorpus\rawspeed\sony\Sony_-_ILCE-7RM3_-_12bit_12bit_uncompressed_(3_2).ARW
100    379.78   101.44      168.23     57.85    41.88    40.67      45.80  fullcorpus\rawspeed\sony\Sony_-_ILCE-7S_-_14bit_14bit_compressed_(3_2).ARW
102    620.53   135.75      156.68     52.35        -    26.27      26.70  fullcorpus\rawspeed\sony\Sony_-_ZV-E10M2_-_12bit_(4_3).ARW
103    133.06   110.44      179.99     63.66        -    25.33      25.42  fullcorpus\sony\Sony_-_ILCE-7RM5_-_14bit_14bit_compressed_(3_2).ARW
```

### RAW decode failures with no preview buffer

- fullcorpus\nikon\Nikon_-_Z_8_-_8bit_8bit_compressed_(3x2).NEF
- fullcorpus\rawspeed\canon\Canon_-_Canon_PowerShot_ELPH_180_-_CHDK_ver._1.5.0.CRW
- fullcorpus\rawspeed\fujifilm\Fujifilm_-_X-S10_-_14bit_14bit_compressed_(3_2).RAF
- fullcorpus\rawspeed\fujifilm\Fujifilm_-_X-T30_III_-_14bit_compressed_(3_2).RAF
- fullcorpus\rawspeed\samsung-phaseone\Leaf_-_Aptus_22_-_16bit_(4_3).mos
- fullcorpus\rawspeed\samsung-phaseone\Leaf_-_Credo_40_-_IIQ_Sv2_(4_3).IIQ
- fullcorpus\rawspeed\samsung-phaseone\Phase_One_-_IQ180_-_IIQ_Sv2_(4_3).IIQ
- fullcorpus\rawspeed\sony\Hasselblad_-_Lunar_-_12bit_(3_2).ARW
- fullcorpus\rawspeed\sony\Sony_-_ILCE-7M5_-_14bit_(3_2).ARW
- fullcorpus\rawspeed\sony\Sony_-_ILME-FX2_-_4_3.ARW

## Reproduction

Use the single worktree target and a worktree-owned LX_DATA directory. The audit copies and rehashes each source around its own run. On the pinned runtime these commands use Vulkan without opening a window.

```powershell
$env:CARGO_BUILD_JOBS = '6'
$env:LX_THREADS = '8'
$env:LX_QUIET_CRASH = '1'
$env:CARGO_TARGET_DIR = "$PWD\luminexis\target"
$env:LX_DATA = "$env:CARGO_TARGET_DIR\p526-data"
$env:LX_DEFAULT_RAW = (Get-ChildItem bench/work/fullcorpus/nikon -Filter 'Nikon_-_D750*.NEF' | Select-Object -First 1).FullName
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-pipe --test grade_twin grade_tiny_gpu_gate -- --ignored --nocapture --test-threads=1
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-pipe --lib analysis_tiny_gpu_gate -- --ignored --nocapture --test-threads=1
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app --lib solved_advice_full_corpus -- --ignored --nocapture --test-threads=1
$env:LX_SOLVED_ADVICE_SHOTS = "$PWD\docs\readme"
$env:LX_SOLVED_ADVICE_RAW = (Get-ChildItem bench/work/fullcorpus/nikon -Filter 'Nikon_-_D850*.NEF' | Select-Object -First 1).FullName
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app --test solved_advice -- --ignored --nocapture --test-threads=1
```

The optional LX_SOLVED_AUDIT_REUSE_BASELINE flag omits the unchanged legacy run when repeating the solved timings. Leave it unset to collect both in one run.


## Done

- Wired the worker to the joint S/M/H, Blending and Balance solve. It seeds from the relationship's ideal target and ranks refinements using the ChromaScope score on the GPU. The legacy ranked search remains available to the audit.
- Evaluated the original Fit sample positions after upstream rendering. The registered skin screen constrains the 0–100% branch. Above 100%, accepted grade changes increase the exact encoded-pixel fit. The curve holds a grade between accepted keys and when no higher score is reachable.
- Batched real Fit previews for the sweep and confirmed the selected Amount's fit. The card shows ideal, reachable and current fit, a fixed 100% marker, the measured best-fit marker, and the skin note past 100%.
- Kept advice visible and marked it out of date through drags. Release invalidates the old solve and starts fresh advice for the active relationship. Selecting a different relationship requests its own solve. Confirmed preview and Apply use the same semantic grade.
- Captured both 1920×1080 screenshots offscreen. [100% with the protection marker](../readme/advice-solved.png) and [200% with the skin note](../readme/advice-solved-200.png).

## Measured

- All 94 decodable RAWs completed the final GPU run. Ninety-one returned advice and passed the 100% skin gate. The real-render Amount audit found zero decreases above 100%. The same ten paths failed at RAW decode in both full-corpus passes. The explicit audit reported those failures and returned a failing status.
- After-Fit advice, sweep and marker took 1.81–187.03 ms. 42 of 94 met 100 ms. Direct WB release through Fit and advice took 56.22–341.29 ms. Two of 94 met 100 ms. Excluding the Fit render, 50 of 94 were under 100 ms. See the per-photo worker timings above.
- The D850 offscreen UI run took 151.27 ms from Fit readiness through the advice and marker paint and 134.27 ms after releasing an already-rendered WB drag. The offscreen test also passed for exposure, tone, Mixer, colour-strip and Rendering character edits. The screenshots show the confirmed Square fit of 55.3% at 100% and 56.2% at 200%.
- The final lx-app, lx-chroma and lx-grade offline release suites passed with 85 reported passes, including subprocess reports, and 19 ignores. The full lx-pipe suite passed with 80 passes and 18 ignores. Its final library rerun passed with 26 passes and one ignore. The explicit tiny GPU gates and shared-device advice verification passed. The shared-device chart measured 85.486% to 90.371% Analogous fit with byte-identical preview and Apply. The strength test still checks exact preview, Apply, gain and history values. Its D850 fixture exercises both branches and its Undo check uses the jointly solved crossover values.
- All 118 before and after SHA-256 entries matched. No GUI windows or junctions were created. No Git commands, test tolerance changes, GPU device faults, build-path Access Denied errors or ten-minute hangs occurred. The logs are under luminexis/target with the p526 prefix.

## Open

- The under-100-ms target is unmet across the corpus. The bridge Fit alone exceeded 100 ms on some direct WB commits, and some already-rendered WB drags still missed the target.
- Ten corpus RAWs had no preview buffer in the pinned decoder. Their fit, skin and latency results remain unavailable.
- ChromaScope scores and encoded pixels are discrete. Positions between accepted upper-branch keys can have equal fit, including files whose protected grade is already the best available fit.
