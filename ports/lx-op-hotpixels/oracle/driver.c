/* SPDX-License-Identifier: GPL-3.0-or-later
 * Test process only. Read and write native float planes without file conversion. */
#include "common/darktable.h"
#include "develop/develop.h"
#include "develop/imageop.h"
#include "develop/pixelpipe_hb.h"
#include <gmodule.h>
#include <omp.h>
#include <fcntl.h>
#include <io.h>

int main(int argc, char **argv)
{
  if(argc != 8) return 2;
  const int w = atoi(argv[2]), h = atoi(argv[3]);
  if(w < 32 || h < 32 || w > 20000 || h > 20000) return 3;
  const size_t count = (size_t)w*h;
  GModule *dll = g_module_open(argv[1], G_MODULE_BIND_LOCAL);
  __typeof__(((dt_iop_module_t *)0)->process_plain) process;
  if(!dll || !g_module_symbol(dll, "process", (gpointer *)&process))
  {
    fprintf(stderr, "%s\n", g_module_error());
    return 4;
  }
  static dt_dev_pixelpipe_t pipe;
  static dt_dev_pixelpipe_iop_t piece;
  static dt_iop_module_t module;
  struct { uint32_t filters; float threshold, multiplier; int permissive, mark, mono, pure; }
    data = {strtoul(argv[4],NULL,10), atof(argv[5]), 0.125f, atoi(argv[7]), 0, 0, 0};
  pipe.type = DT_DEV_PIXELPIPE_FULL;
  pipe.dsc.filters = piece.filters = data.filters;
  piece.pipe = &pipe;
  piece.data = &data;
  piece.colors = 1;
  const char *pattern = "121101010212121101101121212010101121";
  for(int i=0; i<36; i++) piece.xtrans[i/6][i%6] = pattern[i]-'0';
  piece.iscale = 1.f;
  dt_iop_roi_t roi = {.width=w, .height=h, .scale=1.f};
  darktable.num_openmp_threads = atoi(argv[6]);
  omp_set_num_threads(atoi(argv[6]));
  float *in = dt_alloc_align_float(count), *out = dt_alloc_align_float(count);
  _setmode(_fileno(stdin), _O_BINARY);
  _setmode(_fileno(stdout), _O_BINARY);
  if(!in || !out || fread(in,sizeof(float),count,stdin)!=count) return 5;
  double start = omp_get_wtime();
  process(&module, &piece, in, out, &roi, &roi);
  fprintf(stderr,"DLL %.3f ms\n", (omp_get_wtime()-start)*1000);
  return fwrite(out,sizeof(float),count,stdout)!=count;
}
