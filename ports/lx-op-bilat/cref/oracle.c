#include "common/darktable.h"
#include "develop/imageop.h"
#include "develop/pixelpipe.h"
#include <stdio.h>
#include <stdlib.h>
#include <omp.h>
#include <fcntl.h>
#include <io.h>

typedef struct {
  int mode;
  float sigma_r, sigma_s, detail, midtone;
} params_t;

extern void process(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, const void *, void *,
                    const dt_iop_roi_t *, const dt_iop_roi_t *);

int main(int argc, char **argv)
{
  if(argc != 11) return 2;
  int w = atoi(argv[1]), h = atoi(argv[2]);
  params_t p = { atoi(argv[3]), strtof(argv[4],0), strtof(argv[5],0),
                 strtof(argv[6],0), strtof(argv[7],0) };
  dt_dev_pixelpipe_iop_t piece = {0};
  piece.data = &p;
  piece.colors = 4;
  piece.iscale = strtof(argv[8],0);
  dt_iop_roi_t roi = {0};
  roi.width = w;
  roi.height = h;
  roi.scale = strtof(argv[9],0);
  const char *threads = getenv("BILAT_ORACLE_THREADS");
  int nthreads = threads ? atoi(threads) : 6;
  if(nthreads<1) return 2;
  darktable.num_openmp_threads = nthreads;
  omp_set_dynamic(0);
  omp_set_num_threads(nthreads);
  size_t n = (size_t)w*h*4;
  float *in = dt_alloc_align_float(n), *out = dt_alloc_align_float(n);
  FILE *f = fopen(argv[10],"rb");
  if(!in || !out || !f || fread(in,sizeof(float),n,f)!=n) return 3;
  fclose(f);
  for(size_t j=0;j<n;j++) out[j] = -123.0f;
  process(NULL,&piece,in,out,&roi,&roi);
  _setmode(_fileno(stdout), _O_BINARY);
  if(fwrite(out,sizeof(float),n,stdout)!=n) return 4;
  dt_free_align(in);
  dt_free_align(out);
  return 0;
}


