#pragma once
/* `common/opencl.h` reduced to the `HAVE_OPENCL`-off spelling. `gaussian.c` wraps its OpenCL half
 * in `#ifdef HAVE_OPENCL`, and the toneequal oracle is CPU-only (`docs/tasks/P4-22-result.md`:
 * the bridge was built `--disable-opencl`), so the header only has to exist and to provide the
 * pixel type the Gaussian header names. */
#include "common/darktable.h"
