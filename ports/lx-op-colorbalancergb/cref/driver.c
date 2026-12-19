/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "common/darktable.h"
#include "develop/develop.h"
#include "develop/pixelpipe_hb.h"
#include "common/iop_profile.h"
#include "common/iop_order.h"
#include <windows.h>
#include <xmmintrin.h>

typedef void (*process_fn)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, const void *, void *, const dt_iop_roi_t *, const dt_iop_roi_t *);
int main(int argc, char **argv)
{
  if(argc != 8) return 2;
  HMODULE dll = LoadLibraryA(argv[1]);
  if(!dll) { fprintf(stderr,"LoadLibrary %lu\n",GetLastError()); return 3; }
  process_fn process = (process_fn)(void *)GetProcAddress(dll,"process");
  if(!process) return 4;
  const int w=atoi(argv[5]), h=atoi(argv[6]);
  size_t count=(size_t)w*h*4;
  if(w<=0 || h<=0 || count>4*512*512) return 8;
  float *in=_aligned_malloc(count*4,64), *out=_aligned_malloc(count*4,64);
  float *lut=_aligned_malloc(512*4,64);
  FILE *f=fopen(argv[2],"rb");
  if(!f || fread(in,4,count,f)!=count) return 5;
  fclose(f);
  unsigned char snapshot[2396], data[256] __attribute__((aligned(64)))={0};
  f=fopen(argv[3],"rb");
  if(!f || fread(snapshot,1,sizeof snapshot,f)!=sizeof snapshot) return 6;
  fclose(f);
  memcpy(data,snapshot,164);
  memcpy(data+168,&lut,sizeof lut);
  memcpy(data+176,snapshot+164,4);
  memcpy(data+192,snapshot+168,36);
  memcpy(data+232,snapshot+204,12);
  memcpy(lut,snapshot+216,2048);
  dt_iop_order_iccprofile_info_t profile={0};
  memcpy(&profile.type,snapshot+2264,4);
  memcpy(profile.matrix_in,snapshot+2268,64);
  memcpy(profile.matrix_out,snapshot+2332,64);
  static dt_develop_t dev={0};
  static dt_dev_pixelpipe_t pipe={0};
  static dt_iop_module_t module={0};
  static dt_dev_pixelpipe_iop_t piece={0};
  dt_iop_order_entry_t entries[2]={{.o.iop_order=1,.operation="colorin"},{.o.iop_order=3,.operation="colorout"}};
  GList nodes[2]={{.data=&entries[0],.next=&nodes[1]},{.data=&entries[1],.prev=&nodes[0]}};
  dev.iop_order_list=nodes;
  module.dev=&dev; module.iop_order=2;
  pipe.type=DT_DEV_PIXELPIPE_EXPORT; pipe.work_profile_info=&profile;
  piece.pipe=&pipe; piece.data=data; piece.module=&module;
  dt_iop_roi_t roi={.width=w,.height=h,.scale=1.f};
  _mm_setcsr(strtoul(argv[7],NULL,16));
  process(&module,&piece,in,out,&roi,&roi);
  f=fopen(argv[4],"wb");
  if(!f || fwrite(out,4,count,f)!=count) return 7;
  fclose(f);
  float *trace=(float *)(void *)GetProcAddress(dll,"trace_stages");
  if(trace) { char path[4096]; snprintf(path,sizeof path,"%s.trace",argv[4]); f=fopen(path,"wb"); for(int s=0;s<14;s++) fwrite(trace+s*4*512*512,4,count,f); fclose(f); }
  return 0;
}



