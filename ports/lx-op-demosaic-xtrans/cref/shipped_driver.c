/* GPL-3.0-or-later. Driver for the shipped outlined Markesteijn worker.
 * Context layout recovered from process 0x2f9b6..0x2fad2 and worker 0xd330.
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
extern void worker(void *) __asm__("xtrans_markesteijn_interpolate._omp_fn.0");
extern void _vng_lininterpolate(float *,const float *,int,int,uint32_t,const uint8_t (*)[6],int);
extern void GOMP_parallel(void (*)(void *),void *,unsigned,unsigned);
void dt_iop_image_copy(float *out,const float *in,size_t n) { memcpy(out,in,n*sizeof(float)); }
static int fc(int r,int c,const uint8_t p[6][6]) {return p[(r+600)%6][(c+600)%6];}
static void run(float *out,const float *in,int w,int h,const uint8_t p[6][6]) {
  const short orth[12]={1,0,0,1,-1,0,0,-1,1,0,0,1};
  const short patt[2][16]={{0,1,0,-1,2,0,-1,0,1,1,1,-1,0,0,0,0},{0,1,0,-2,1,0,-2,0,1,1,-2,-2,1,-1,-1,1}};
  short hex[3][3][8]={0};
  struct context ctx={out,in,p,hex,(TS*TS*19*4+63)&~63,NULL,w,h,1,4,12,0,0};
  for(int r=0;r<3;r++) for(int c=0;c<3;c++) for(int ng=0,d=0;d<10;d+=2) {
    int g=fc(r,c,p)==1;
    if(fc(r+orth[d],c+orth[d+2],p)==1) ng=0; else ng++;
    if(ng==4) {ctx.sgrow=r;ctx.sgcol=c;}
    if(ng==g+1) for(int k=0;k<8;k++) {
      int v=orth[d]*patt[g][2*k]+orth[d+1]*patt[g][2*k+1];
      int h=orth[d+2]*patt[g][2*k]+orth[d+3]*patt[g][2*k+1];
      hex[r][c][k^(g*2&d)]=h+v*TS;
    }
  }
  size_t bytes=ctx.padded*omp_get_max_threads();
  ctx.buffers=_aligned_malloc(bytes,64);
  if(!ctx.buffers) abort();
  memset(ctx.buffers,0,bytes);
  GOMP_parallel(worker,&ctx,0,0);
  _aligned_free(ctx.buffers);
  _vng_lininterpolate(out,in,w,h,9,p,12);
}
int main(int argc,char **argv) {
  if(argc!=6) return 2;
  int w=atoi(argv[2]),h=atoi(argv[3]);
  uint8_t p[6][6];
  if(w<24 || h<24 || strlen(argv[4])!=36) return 2;
  for(int i=0;i<36;i++) p[i/6][i%6]=argv[4][i]-'0';
  size_t n=(size_t)w*h;
  float *in=_aligned_malloc(n*4,64),*out=_aligned_malloc(n*16,64);
  FILE *f=fopen(argv[1],"rb"); if(!f || fread(in,4,n,f)!=n) return 1; fclose(f);
  memset(out,0,n*16);
  run(out,in,w,h,p);
  f=fopen(argv[5],"wb"); if(!f || fwrite(out,16,n,f)!=n) return 1; fclose(f);
  _aligned_free(out); _aligned_free(in);
  return 0;
}
