/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "common/darktable.h"
#include "develop/develop.h"
#include "develop/pixelpipe_hb.h"
#include "common/iop_profile.h"
#include "develop/imageop_math.h"
#include <windows.h>
#include <xmmintrin.h>
#include <lcms2.h>

typedef void (*process_fn)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, const void *, void *, const dt_iop_roi_t *, const dt_iop_roi_t *);
static void load(FILE *f, void *p, size_t size) { if(fread(p,1,size,f)!=size) exit(6); }
static void profile_load(FILE *f, dt_iop_order_iccprofile_info_t *p)
{
  load(f,&p->type,4);
  load(f,p->matrix_in,64); load(f,p->matrix_out,64);
  for(int i=0;i<4;i++) for(int j=0;j<4;j++) {
    p->matrix_in_transposed[i][j]=p->matrix_in[j][i];
    p->matrix_out_transposed[i][j]=p->matrix_out[j][i];
  }
  if(p->type==1) {
    double parameters[5]={2.4, 1./1.055, .055/1.055, 1./12.92, .04045};
    cmsToneCurve *curve=cmsBuildParametricToneCurve(NULL,4,parameters);
    p->lutsize=65536; p->nonlinearlut=3;
    for(int c=0;c<3;c++) {
      p->lut_in[c]=_aligned_malloc(p->lutsize*4,64);
      for(int k=0;k<p->lutsize;k++) p->lut_in[c][k]=cmsEvalToneCurveFloat(curve,(float)k/(p->lutsize-1));
      const dt_aligned_pixel_t x={.7f,.8f,.9f,1.f};
      const dt_aligned_pixel_t y={extrapolate_lut(p->lut_in[c],x[0],p->lutsize),extrapolate_lut(p->lut_in[c],x[1],p->lutsize),extrapolate_lut(p->lut_in[c],x[2],p->lutsize),extrapolate_lut(p->lut_in[c],x[3],p->lutsize)};
      dt_iop_estimate_exp(x,y,4,p->unbounded_coeffs_in[c]);
    }
    cmsFreeToneCurve(curve);
  }
}
int main(int argc, char **argv)
{
  if(argc!=5) return 2;
  HMODULE dll=LoadLibraryA(argv[1]);
  if(!dll) { fprintf(stderr,"LoadLibrary %lu\n",GetLastError()); return 3; }
  process_fn process=(process_fn)(void *)GetProcAddress(dll,"process");
  if(!process) return 4;
  FILE *f=fopen(argv[3],"rb"); if(!f) return 5;
  static unsigned char data[320] __attribute__((aligned(64)));
  static dt_iop_order_iccprofile_info_t work={0}, output={0};
  static dt_develop_t dev={0}; static dt_dev_pixelpipe_t pipe={0};
  static dt_iop_module_t module={0}; static dt_dev_pixelpipe_iop_t piece={0};
  dt_iop_roi_t roi={0}; int fast;
  load(f,&roi.width,4); load(f,&roi.height,4); load(f,&roi.scale,4);
  load(f,&piece.iscale,4); load(f,&piece.buf_in.width,4); load(f,&piece.buf_in.height,4); load(f,&fast,4);
  load(f,data,sizeof data); profile_load(f,&work); profile_load(f,&output); fclose(f);
  size_t n=(size_t)roi.width*roi.height*4;
  float *in=_aligned_malloc(n*4,64), *out=_aligned_malloc(n*4,64);
  f=fopen(argv[2],"rb"); if(!f) return 5; load(f,in,n*4); fclose(f);
  module.dev=&dev; piece.module=&module; piece.pipe=&pipe; piece.colors=4; piece.data=data;
  pipe.type=DT_DEV_PIXELPIPE_EXPORT | (fast ? DT_DEV_PIXELPIPE_FAST : 0);
  if(work.type>=0) pipe.work_profile_info=&work;
  if(output.type>=0) pipe.output_profile_info=&output;
  darktable_t *state=(darktable_t *)(void *)GetProcAddress(GetModuleHandleA("libdarktable.dll"),"darktable");
  if(!state) return 8;
  state->num_openmp_threads=1;
  _mm_setcsr(0x9fc0);
  size_t *trace_pixel=(size_t *)(void *)GetProcAddress(dll,"trace_pixel");
  if(trace_pixel && getenv("LX_TRACE_PIXEL")) *trace_pixel=strtoull(getenv("LX_TRACE_PIXEL"),NULL,10);
  process(&module,&piece,in,out,&roi,&roi);
  f=fopen(argv[4],"wb"); if(!f) return 7;
  for(size_t i=3;i<n;i+=4) out[i]=0.f;
  fwrite(out,4,n,f);
  float *trace=(float *)(void *)GetProcAddress(dll,"trace_values");
  if(trace) fwrite(trace,4,128*4,f);
  fclose(f);
  return 0;
}


