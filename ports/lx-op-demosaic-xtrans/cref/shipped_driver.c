/* GPL-3.0-or-later. Driver for shipped X-Trans CPU kernels.
 * Markesteijn context recovered from process 0x2f9b6..0x2fad2 and worker 0xd330.
 */
#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include <malloc.h>
#include <omp.h>
#define TS 122
struct context {
  float *out;
  const float *in;
  const uint8_t (*xtrans)[6];
  short (*hex)[3][8];
  size_t padded;
  char *buffers;
  int width, height, passes, ndir, pad;
  unsigned short sgrow, sgcol;
};
_Static_assert(offsetof(struct context, width)==0x30, "context layout");
_Static_assert(offsetof(struct context, sgcol)==0x46, "context layout");
/* FDC context verified at process 0x310c1..0x31180 and worker 0x4400. */
struct fdc_context {
  float *out;
  const float *in;
  const uint8_t (*xtrans)[6];
  short (*hex)[3][8];
  size_t padded;
  char *buffers;
  const float *hybrid;
  int width, height, rowoffset, coloffset;
  unsigned short sgrow, sgcol;
};
_Static_assert(offsetof(struct fdc_context, hybrid)==0x30, "FDC context layout");
_Static_assert(offsetof(struct fdc_context, sgcol)==0x4a, "FDC context layout");
extern void worker(void *) __asm__("xtrans_markesteijn_interpolate._omp_fn.0");
extern void fdc_worker(void *) __asm__("xtrans_fdc_interpolate._omp_fn.0");
extern void _vng_lininterpolate(float *,const float *,int,int,uint32_t,const uint8_t (*)[6],int);
extern void vng_interpolate(float *,const float *,int,int,uint32_t,const uint8_t (*)[6],int);
extern void GOMP_parallel(void (*)(void *),void *,unsigned,unsigned);
void dt_iop_image_copy(float *out,const float *in,size_t n) { memcpy(out,in,n*sizeof(float)); }
static int fc(int r,int c,const uint8_t p[6][6]) {return p[(r+600)%6][(c+600)%6];}
static void hexmap(const uint8_t p[6][6],short hex[3][3][8],unsigned short *sgrow,unsigned short *sgcol) {
  const short orth[12]={1,0,0,1,-1,0,0,-1,1,0,0,1};
  const short patt[2][16]={{0,1,0,-1,2,0,-1,0,1,1,1,-1,0,0,0,0},{0,1,0,-2,1,0,-2,0,1,1,-2,-2,1,-1,-1,1}};
  for(int r=0;r<3;r++) for(int c=0;c<3;c++) for(int ng=0,d=0;d<10;d+=2) {
    int g=fc(r,c,p)==1;
    if(fc(r+orth[d],c+orth[d+2],p)==1) ng=0; else ng++;
    if(ng==4) {*sgrow=r;*sgcol=c;}
    if(ng==g+1) for(int k=0;k<8;k++) {
      int v=orth[d]*patt[g][2*k]+orth[d+1]*patt[g][2*k+1];
      int h=orth[d+2]*patt[g][2*k]+orth[d+3]*patt[g][2*k+1];
      hex[r][c][k^(g*2&d)]=h+v*TS;
    }
  }
}
static void *scratch_buffer(size_t padded) {
  size_t bytes=padded*omp_get_max_threads();
  void *buffer=_aligned_malloc(bytes,64);
  if(!buffer) abort();
  memset(buffer,0,bytes);
  return buffer;
}
static void run(float *out,const float *in,int w,int h,const uint8_t p[6][6],int passes) {
  short hex[3][3][8]={0};
  const int ndir=passes==1 ? 4 : 8;
  const int pad=passes==1 ? 12 : 17;
  const size_t scratch=TS*TS*(ndir*4+3)*sizeof(float);
  struct context ctx={out,in,p,hex,(scratch+63)&~(size_t)63,NULL,w,h,passes,ndir,pad,0,0};
  hexmap(p,hex,&ctx.sgrow,&ctx.sgcol);
  ctx.buffers=scratch_buffer(ctx.padded);
  GOMP_parallel(worker,&ctx,0,0);
  _aligned_free(ctx.buffers);
  _vng_lininterpolate(out,in,w,h,9,p,pad);
}
static void run_fdc(float *out,const float *in,int w,int h,const uint8_t p[6][6],int pure) {
  short hex[3][3][8]={0};
  const size_t scratch=TS*TS*23*sizeof(float);
  const float hybrid[2]={pure ? 0.0f : 1.0f,pure ? 1.0f : 0.0f};
  struct fdc_context ctx={out,in,p,hex,(scratch+63)&~(size_t)63,NULL,hybrid,w,h,0,0,0,0};
  hexmap(p,hex,&ctx.sgrow,&ctx.sgcol);
  for(int col=ctx.sgcol;col<6;col+=3) {
    if(fc(ctx.sgrow,col+1,p)==0) {
      ctx.rowoffset=24-ctx.sgrow;
      ctx.coloffset=24-col;
      break;
    }
  }
  ctx.buffers=scratch_buffer(ctx.padded);
  GOMP_parallel(fdc_worker,&ctx,0,0);
  _aligned_free(ctx.buffers);
}
int main(int argc,char **argv) {
  if(argc!=6 && argc!=7) return 2;
  const char *mode=argc==7 ? argv[6] : "1";
  int pure=strcmp(mode,"fdc-pure")==0;
  int fdc=pure || strcmp(mode,"fdc-hybrid")==0;
  if(!fdc && strcmp(mode,"1") && strcmp(mode,"3") && strcmp(mode,"vng")) return 2;
  int w=atoi(argv[2]),h=atoi(argv[3]);
  uint8_t p[6][6];
  if(w<24 || h<24 || strlen(argv[4])!=36) return 2;
  for(int i=0;i<36;i++) p[i/6][i%6]=argv[4][i]-'0';
  size_t n=(size_t)w*h;
  float *in=_aligned_malloc(n*4,64),*out=_aligned_malloc(n*16,64);
  FILE *f=fopen(argv[1],"rb"); if(!f || fread(in,4,n,f)!=n) return 1; fclose(f);
  memset(out,0,n*16);
  if(fdc)
    run_fdc(out,in,w,h,p,pure);
  else if(strcmp(mode,"vng")==0)
    vng_interpolate(out,in,w,h,9,p,0);
  else
    run(out,in,w,h,p,atoi(mode));
  f=fopen(argv[5],"wb"); if(!f || fwrite(out,16,n,f)!=n) return 1; fclose(f);
  _aligned_free(out); _aligned_free(in);
  return 0;
}
