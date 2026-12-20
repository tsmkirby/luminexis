/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "common/darktable.h"
#include "develop/develop.h"
#include "develop/pixelpipe_hb.h"
#include <windows.h>
#include <xmmintrin.h>

typedef void (*process_fn)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, const void *, void *, const dt_iop_roi_t *, const dt_iop_roi_t *);
static void load(FILE *f, void *p, size_t size) { if(fread(p,1,size,f)!=size) exit(6); }
static void dump(const char *stage, unsigned call, const float *data, size_t count)
{
  char path[4096];
  snprintf(path,sizeof path,"%s/%s%u.c.f32",getenv("LX_ORACLE_TRACE_DIR"),stage,call);
  FILE *f=fopen(path,"wb");
  if(!f || fwrite(data,4,count,f)!=count || fclose(f)) exit(9);
}
static void (*original_blur)(float *,float *,int,int,float,float,float,int);
static void traced_blur(float *in,float *out,int w,int h,float sigma,float min,float max,int ch)
{
  static unsigned call=0;
  dump("blur_input",call,in,(size_t)w*h*ch);
  original_blur(in,out,w,h,sigma,min,max,ch);
  dump("blur_output",call++,out,(size_t)w*h*ch);
}
static void (*original_box)(float *,size_t,size_t,uint32_t,size_t,uint32_t);
static void traced_box(float *buf,size_t h,size_t w,uint32_t ch,size_t radius,uint32_t iterations)
{
  static unsigned call=0;
  dump("box_input",call,buf,h*w*ch);
  original_box(buf,h,w,ch,radius,iterations);
  dump("box_output",call++,buf,h*w*ch);
}
static void hook(HMODULE dll,const char *name,void *replacement,void **original)
{
  unsigned char *base=(unsigned char *)dll;
  IMAGE_DOS_HEADER *dos=(IMAGE_DOS_HEADER *)base;
  IMAGE_NT_HEADERS *nt=(IMAGE_NT_HEADERS *)(base+dos->e_lfanew);
  IMAGE_IMPORT_DESCRIPTOR *imp=(IMAGE_IMPORT_DESCRIPTOR *)(base+nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT].VirtualAddress);
  for(;imp->Name;imp++)
  {
    IMAGE_THUNK_DATA *names=(IMAGE_THUNK_DATA *)(base+imp->OriginalFirstThunk);
    IMAGE_THUNK_DATA *slots=(IMAGE_THUNK_DATA *)(base+imp->FirstThunk);
    for(;names->u1.AddressOfData;names++,slots++)
    {
      if(IMAGE_SNAP_BY_ORDINAL(names->u1.Ordinal)) continue;
      IMAGE_IMPORT_BY_NAME *entry=(IMAGE_IMPORT_BY_NAME *)(base+names->u1.AddressOfData);
      if(strcmp((char *)entry->Name,name)) continue;
      DWORD old,unused;
      if(!VirtualProtect(slots,sizeof *slots,PAGE_READWRITE,&old)) exit(10);
      *original=(void *)slots->u1.Function;
      slots->u1.Function=(ULONG_PTR)replacement;
      if(!VirtualProtect(slots,sizeof *slots,old,&unused)) exit(10);
      return;
    }
  }
  exit(11);
}

int main(int argc, char **argv)
{
  SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
  if(argc!=5) return 2;
  HMODULE dll=LoadLibraryA(argv[1]);
  if(!dll) { fprintf(stderr,"LoadLibrary %lu\n",GetLastError()); return 3; }
  if(getenv("LX_ORACLE_TRACE_DIR"))
  {
    hook(dll,"dt_gaussian_fast_blur",traced_blur,(void **)&original_blur);
    hook(dll,"dt_box_mean",traced_box,(void **)&original_box);
  }
  process_fn process=(process_fn)(void *)GetProcAddress(dll,"process");
  if(!process) return 4;
  FILE *f=fopen(argv[3],"rb"); if(!f) return 5;
  static unsigned char data[48] __attribute__((aligned(64)));
  static dt_develop_t dev={0};
  static dt_dev_pixelpipe_t pipe={0};
  static dt_iop_module_t module={0};
  static dt_iop_module_so_t module_so={0};
  static dt_dev_pixelpipe_iop_t piece={0};
  dt_iop_roi_t roi={0};
  load(f,&roi.width,4); load(f,&roi.height,4); load(f,&roi.scale,4);
  load(f,&piece.filters,4); load(f,piece.xtrans,36);
  load(f,pipe.dsc.processed_maximum,16);
  load(f,pipe.dsc.temperature.coeffs,16);
  load(f,data,sizeof data); fclose(f);
  size_t n=(size_t)roi.width*roi.height;
  float *in=_aligned_malloc(n*4,64), *out=_aligned_malloc(n*4,64);
  f=fopen(argv[2],"rb"); if(!f) return 5; load(f,in,n*4); fclose(f);
  strcpy(module.op,"highlights"); strcpy(module_so.op,"highlights"); module.so=&module_so;
  module.flags=(void *)GetProcAddress(dll,"flags");
  module.name=(void *)GetProcAddress(dll,"name");
  module_so.flags=module.flags;
  module_so.gui_init=(void *)GetProcAddress(dll,"gui_init");
  if(!module.flags || !module.name) return 12;
  module.raster_mask.source.users=g_hash_table_new(g_direct_hash,g_direct_equal); piece.raster_masks=g_hash_table_new(g_direct_hash,g_direct_equal); module.dev=&dev; piece.module=&module; piece.pipe=&pipe; piece.colors=1; piece.data=data;
  piece.iscale=1.0f; pipe.iscale=1.0f; pipe.iwidth=roi.width; pipe.iheight=roi.height;
  pipe.type=DT_DEV_PIXELPIPE_EXPORT;
  darktable_t *state=(darktable_t *)(void *)GetProcAddress(GetModuleHandleA("libdarktable.dll"),"darktable");
  if(!state) return 8;
  state->num_openmp_threads=getenv("OMP_NUM_THREADS") ? atoi(getenv("OMP_NUM_THREADS")) : 32;
  _mm_setcsr(0x9fc0);
  process(&module,&piece,in,out,&roi,&roi);
  f=fopen(argv[4],"wb"); if(!f) return 7;
  fwrite(out,4,n,f); fclose(f);
  return 0;
}

