/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "common/darktable.h"
#include "develop/develop.h"
#include "develop/pixelpipe_hb.h"
#include "common/iop_profile.h"
#include "common/iop_order.h"
#include <windows.h>
#include <xmmintrin.h>
typedef void (*pipe_fn)(dt_iop_module_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *);
typedef void (*commit_fn)(dt_iop_module_t *, dt_iop_params_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *);
typedef void (*process_fn)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, const void *, void *, const dt_iop_roi_t *, const dt_iop_roi_t *);
int main(int argc, char **argv) {
  if(argc!=8) return 2;
  HMODULE dll=LoadLibraryA(argv[1]);
  if(!dll) { fprintf(stderr,"LoadLibrary %lu\n",GetLastError()); return 3; }
  pipe_fn init=(pipe_fn)(void *)GetProcAddress(dll,"init_pipe");
  commit_fn commit=(commit_fn)(void *)GetProcAddress(dll,"commit_params");
  process_fn process=(process_fn)(void *)GetProcAddress(dll,"process");
  if(!init || !commit || !process) return 4;
  int w=atoi(argv[5]), h=atoi(argv[6]);
  size_t n=(size_t)w*h*4;
  float *in=_aligned_malloc(n*4,64), *out=_aligned_malloc(n*4,64);
  FILE *f=fopen(argv[2],"rb"); if(!f || fread(in,4,n,f)!=n) return 5; fclose(f);
  unsigned char params[128] __attribute__((aligned(64)));
  static dt_iop_order_iccprofile_info_t profile={0};
  f=fopen(argv[3],"rb"); if(!f || fread(params,1,128,f)!=128 || fread(profile.matrix_in,1,64,f)!=64 || fread(profile.matrix_out,1,64,f)!=64) return 6; fclose(f);
  profile.type=4;
  static dt_develop_t dev={0}; static dt_dev_pixelpipe_t pipe={0}; static dt_iop_module_t module={0}; static dt_dev_pixelpipe_iop_t piece={0};
  dt_iop_order_entry_t entries[2]={{.o.iop_order=1,.operation="colorin"},{.o.iop_order=3,.operation="colorout"}};
  GList nodes[2]={{.data=&entries[0],.next=&nodes[1]},{.data=&entries[1],.prev=&nodes[0]}};
  dev.iop_order_list=nodes; module.dev=&dev; module.iop_order=2; module.default_params=params;
  pipe.type=DT_DEV_PIXELPIPE_EXPORT; pipe.work_profile_info=&profile;
  piece.pipe=&pipe; piece.module=&module; piece.colors=4; piece.iscale=1.f;
  dt_iop_roi_t roi={.width=w,.height=h,.scale=strtof(argv[7],NULL)};
  _mm_setcsr(0x9fc0);
  init(&module,&pipe,&piece); commit(&module,(dt_iop_params_t *)params,&pipe,&piece);
  process(&module,&piece,in,out,&roi,&roi);
  f=fopen(argv[4],"wb"); if(!f) return 7;
  fwrite(out,4,n,f);
  float **tables=piece.data;
  for(int i=0;i<4;i++) fwrite(tables[i],4,512,f);
  float *trace=(float *)(void *)GetProcAddress(dll,"trace_stages");
  if(trace) for(int i=0;i<4;i++) fwrite(trace+i*8*512*512,4,8*(size_t)w*h,f);
  fclose(f); return 0;
}

