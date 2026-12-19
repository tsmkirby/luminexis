/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "common/darktable.h"
#include "develop/develop.h"
#include "develop/pixelpipe_hb.h"
#include "common/iop_profile.h"
#include <windows.h>
#include <xmmintrin.h>

typedef void (*process_fn)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, const void *, void *, const dt_iop_roi_t *, const dt_iop_roi_t *);
static void load(FILE *f, void *p, size_t size) { if(fread(p,1,size,f)!=size) exit(6); }
static int profile_type = 4;
static char filename[] = "";
static void *get_profile_param(const void *params, const char *name)
{
  return !strcmp(name,"type_work") ? (void *)&profile_type : (void *)filename;
}
int main(int argc, char **argv)
{
  SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
  if(argc!=5) return 2;
  HMODULE dll=LoadLibraryA(argv[1]);
  if(!dll) { fprintf(stderr,"LoadLibrary %lu\n",GetLastError()); return 3; }
  process_fn process=(process_fn)(void *)GetProcAddress(dll,"process");
  if(!process) return 4;
  FILE *f=fopen(argv[3],"rb"); if(!f) return 5;
  static unsigned char data[8+8+65536*4+32] __attribute__((aligned(64)));
  static dt_iop_order_iccprofile_info_t work={0};
  static dt_develop_t dev={0}; static dt_dev_pixelpipe_t pipe={0};
  static dt_iop_module_t module={0}, colorin={0};
  static dt_iop_module_so_t colorin_so={0}, basecurve_so={0};
  static dt_dev_pixelpipe_iop_t piece={0};
  dt_iop_roi_t roi={0};
  load(f,&roi.width,4); load(f,&roi.height,4); load(f,&roi.scale,4); load(f,&piece.iscale,4);
  load(f,data+8,sizeof data-8);
  load(f,work.matrix_in,64); fclose(f);
  work.type=profile_type;
  size_t n=(size_t)roi.width*roi.height*4;
  float *in=_aligned_malloc(n*4,64), *out=_aligned_malloc(n*4,64);
  f=fopen(argv[2],"rb"); if(!f) return 5; load(f,in,n*4); fclose(f);
  strcpy(module.op,"basecurve"); strcpy(colorin.op,"colorin"); strcpy(colorin_so.op,"colorin");
  strcpy(basecurve_so.op,"basecurve"); module.so=&basecurve_so; colorin.so=&colorin_so;
  colorin_so.get_p=get_profile_param;
  module.dev=&dev; piece.module=&module; piece.pipe=&pipe; piece.colors=4; piece.data=data;
  pipe.type=DT_DEV_PIXELPIPE_EXPORT;
  dev.iop=g_list_append(NULL,&colorin); dev.iop=g_list_append(dev.iop,&module);
  dev.allprofile_info=g_list_append(NULL,&work);
  darktable_t *state=(darktable_t *)(void *)GetProcAddress(GetModuleHandleA("libdarktable.dll"),"darktable");
  if(!state) return 8;
  state->iop=g_list_append(NULL,&colorin_so); state->num_openmp_threads=getenv("OMP_NUM_THREADS") ? atoi(getenv("OMP_NUM_THREADS")) : 32;
  _mm_setcsr(0x9fc0);
  process(&module,&piece,in,out,&roi,&roi);
  f=fopen(argv[4],"wb"); if(!f) return 7;
  fwrite(out,4,n,f); fclose(f);
  return 0;
}
