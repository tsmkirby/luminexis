/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "common/darktable.h"
#include "develop/develop.h"
#include "develop/pixelpipe_hb.h"
#include "common/iop_profile.h"
#include <windows.h>
#include <xmmintrin.h>

typedef void (*pipe_fn)(dt_iop_module_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *);
typedef void (*commit_fn)(dt_iop_module_t *, dt_iop_params_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *);
typedef void (*process_fn)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, const void *, void *, const dt_iop_roi_t *, const dt_iop_roi_t *);
static void load(FILE *f, void *p, size_t size) { if(fread(p,1,size,f)!=size) exit(6); }
int main(int argc, char **argv)
{
  if(argc!=7) return 2;
  HMODULE dll=LoadLibraryA(argv[1]);
  if(!dll) { fprintf(stderr,"LoadLibrary %lu\n",GetLastError()); return 3; }
  pipe_fn init=(pipe_fn)(void *)GetProcAddress(dll,"init_pipe");
  commit_fn commit=(commit_fn)(void *)GetProcAddress(dll,"commit_params");
  process_fn process=(process_fn)(void *)GetProcAddress(dll,"process");
  if(!init || !commit || !process) return 4;
  int w=atoi(argv[5]), h=atoi(argv[6]);
  size_t count=(size_t)w*h*4;
  float *in=_aligned_malloc(count*4,64), *out=_aligned_malloc(count*4,64);
  FILE *f=fopen(argv[2],"rb");
  if(!f) return 5;
  load(f,in,count*4); fclose(f);
  f=fopen(argv[3],"rb"); if(!f) return 5;
  unsigned char params[516] __attribute__((aligned(64)));
  load(f,params,516); fseek(f,532,SEEK_SET);
  static dt_iop_order_iccprofile_info_t profile={0};
  load(f,&profile.type,4);
  if(profile.type>=0) {
    load(f,profile.matrix_in,64); load(f,profile.matrix_out,64);
    for(int i=0;i<4;i++) for(int j=0;j<4;j++) {
      profile.matrix_in_transposed[i][j]=profile.matrix_in[j][i];
      profile.matrix_out_transposed[i][j]=profile.matrix_out[j][i];
    }
    load(f,&profile.nonlinearlut,4); load(f,&profile.lutsize,4);
    load(f,profile.unbounded_coeffs_in,36); load(f,profile.unbounded_coeffs_out,36);
    for(int c=0;c<3;c++) for(int direction=0;direction<2;direction++) {
      float **lut=direction ? profile.lut_out : profile.lut_in;
      lut[c]=_aligned_malloc(profile.lutsize*4,64);
      load(f,lut[c],4);
      if(lut[c][0]>=0) load(f,lut[c]+1,(profile.lutsize-1)*4);
    }
  }
  fclose(f);
  static dt_develop_t dev={0};
  static dt_dev_pixelpipe_t pipe={0};
  static dt_iop_module_t module={0};
  static dt_dev_pixelpipe_iop_t piece={0};
  module.dev=&dev; module.default_params=params;
  pipe.type=DT_DEV_PIXELPIPE_EXPORT;
  if(profile.type>=0) pipe.work_profile_info=&profile;
  piece.pipe=&pipe; piece.module=&module; piece.colors=4;
  dt_iop_roi_t roi={.width=w,.height=h,.scale=1.f};
  _mm_setcsr(0x9fc0);
  init(&module,&pipe,&piece); commit(&module,(dt_iop_params_t *)params,&pipe,&piece);
  process(&module,&piece,in,out,&roi,&roi);
  f=fopen(argv[4],"wb"); if(!f) return 7;
  fwrite(out,4,count,f);
  unsigned char *data=piece.data;
  fwrite(data+0xc0220,4,9,f);
  float *table=(float *)data;
  for(int i=0;i<3*65536;i++) { uint16_t code=table[i]*65536.f; fwrite(&code,2,1,f); }
  float *nodes=(float *)(void *)GetProcAddress(dll,"trace_nodes");
  if(nodes) fwrite(nodes,4,120,f);
  fclose(f);
  return 0;
}
