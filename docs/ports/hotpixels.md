# Hot pixels

Reference is darktable 5.6.2, src/iop/hotpixels.c, GPL-3.0-or-later.
common/iop_order.c lines 800–805 place it after highlights and sensor CA, before rawdenoise and demosaic.

* Lines 33–60 define v1, two floats in [0,1] and two gboolean flags, no legacy migration.
  Strength defaults to 0.25, threshold to 0.05, marking and permissive detection to false.
* commit_params (368–385) copies the threshold, halves strength in f32 and disables zero strength.
  Marking is a diagnostic overlay, excluded from both modes. Monochrome is outside this panel.
* process (327–356) copies the unscaled scene-linear mosaic then calls _process_bayer
  (105–157) or _process_xtrans (219–325). No profile, LUT, blend or OpenCL processing.
  Both skip the outer two rows and columns. Bayer reads ±2 horizontally and vertically.
  X-Trans takes the first four same-colour neighbours in the ordered list at lines 229–248,
  phased at the ROI origin. Never read a repaired neighbour.
* Both comparisons are strict. A centre above threshold needs four neighbours below
  centre × 0.125 (three in permissive mode). Replace by the maximum of only those
  qualifying values, starting from positive zero. NaNs never win a comparison.
* Oracle plan — invoke the installed module's process with committed data, compare f32
  bits for both modes, four Bayer phases and X-Trans, odd noisy planes, isolated and
  paired impulses, exact thresholds and untouched edges at one and eight workers.

## Verification

Build oracle/build.py with the s4_dt_build directory as its argument and CARGO_TARGET_DIR set.
The driver takes the installed libhotpixels.dll, width, height, filters, threshold, OpenMP width and
permissive flag. Its binary stdin and stdout are single-channel f32. Set LX_HOT_DRIVER and LX_HOT_DLL
to run the ignored oracle test. Set darktable.num_openmp_threads as well as the OpenMP runtime width
before calling process because the DLL copies the image through its parallel image helper.

With LX_THREADS=1 and 8, the 2049 × 1537 tests matched every f32 bit across all ten cases per run.
Aggressive uses threshold 0.02. Both 0.02 and 0.01 recovered the two injected 0.035 sites on the D850
and X100T and changed the same total numbers of samples. A 0.05 threshold missed them.

The ignored lx-pipe test hot_pixels_resident_mosaic uploaded one noisy 4937 × 3297 plane
and reused it for both sensor types and both modes. CPU and Vulkan outputs were bit exact.
Normal repaired 13,133 sites on each pattern. Aggressive repaired 41,270 on Bayer and
41,331 on X-Trans. The image borders contained injected bright samples.
