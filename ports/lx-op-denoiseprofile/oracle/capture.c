/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "common/darktable.h"
#include "common/opencl.h"
#include "common/eaw.h"
#include "common/nlmeans_core.h"
#include "develop/imageop.h"
#include "develop/pixelpipe.h"
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define PARAM_BYTES 416

typedef void (*init_pipe_fn)(dt_iop_module_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *);
typedef void (*commit_fn)(dt_iop_module_t *, dt_iop_params_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *);
typedef void (*process_fn)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, const void *, void *,
                           const dt_iop_roi_t *, const dt_iop_roi_t *);
typedef int (*process_cl_fn)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, cl_mem, cl_mem,
                             const dt_iop_roi_t *, const dt_iop_roi_t *);
typedef void (*global_fn)(dt_iop_module_so_t *);
typedef int (*migrate_fn)(dt_iop_module_t *, const void *, int, void *, int);
typedef int (*legacy_fn)(dt_iop_module_t *, const void *, int, void **, int32_t *, int *);

static void transfer(const char *path, void *buffer, size_t size, int write)
{
  FILE *file = fopen(path, write ? "wb" : "rb");
  if(!file || (write ? fwrite(buffer, 1, size, file) : fread(buffer, 1, size, file)) != size
      || (!write && fgetc(file) != EOF) || fclose(file))
  {
    fprintf(stderr, "cannot %s %zu bytes: %s\n", write ? "write" : "read", size, path);
    exit(2);
  }
}


/* Optional CPU stage taps in the capture process. The actual work still runs
 * through the installed libdarktable exports and the shipped plugin. */
static const char *trace_dir;
static unsigned band_index;

static void trace(const char *stage, unsigned band, const float *data, size_t lanes)
{
  char path[4096];
  const int length = snprintf(path, sizeof(path), "%s/%s-%u.f32", trace_dir, stage, band);
  if(length < 0 || (size_t)length >= sizeof(path)) exit(2);
  transfer(path, (void *)data, lanes * sizeof(float), 1);
}

static void trace_decompose(float *out, const float *in, float *detail, float *sum_squared,
                            int scale, float inv_sigma2, int width, int height)
{
  const size_t lanes = (size_t)width * height * 4;
  if(!scale) trace("vst", 0, in, lanes);
  eaw_dn_decompose(out, in, detail, sum_squared, scale, inv_sigma2, width, height);
  trace("coarse", scale, out, lanes);
  trace("detail", scale, detail, lanes);
  trace("sum", scale, sum_squared, 4);
  trace("inv-variance", scale, &inv_sigma2, 1);
}

static void trace_synthesize(float *out, const float *in, const float *detail,
                             const float *threshold, const float *boost, int width, int height)
{
  trace("threshold", band_index, threshold, 4);
  eaw_synthesize(out, in, detail, threshold, boost, width, height);
  trace("synthesized", band_index++, out, (size_t)width * height * 4);
}

static void trace_nlm(const float *in, float *out, const dt_iop_roi_t *roi_in,
                      const dt_iop_roi_t *roi_out, const dt_nlmeans_param_t *params)
{
  trace("vst", 0, in, (size_t)roi_in->width * roi_in->height * 4);
  nlmeans_denoise(in, out, roi_in, roi_out, params);
  trace("normalized", 0, out, (size_t)roi_out->width * roi_out->height * 4);
}

static void install_cpu_taps(HMODULE plugin)
{
  unsigned char *base = (unsigned char *)plugin;
  const IMAGE_DOS_HEADER *dos = (const IMAGE_DOS_HEADER *)base;
  const IMAGE_NT_HEADERS *nt = (const IMAGE_NT_HEADERS *)(base + dos->e_lfanew);
  const IMAGE_IMPORT_DESCRIPTOR *module = (const IMAGE_IMPORT_DESCRIPTOR *)
    (base + nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT].VirtualAddress);
  for(; module->Name; module++)
  {
    if(strcmp((const char *)base + module->Name, "libdarktable.dll")) continue;
    const IMAGE_THUNK_DATA *names = (const IMAGE_THUNK_DATA *)(base + module->OriginalFirstThunk);
    IMAGE_THUNK_DATA *slots = (IMAGE_THUNK_DATA *)(base + module->FirstThunk);
    unsigned count = 0;
    for(; names->u1.AddressOfData; names++, slots++)
    {
      if(IMAGE_SNAP_BY_ORDINAL(names->u1.Ordinal)) continue;
      const IMAGE_IMPORT_BY_NAME *entry = (const IMAGE_IMPORT_BY_NAME *)(base + names->u1.AddressOfData);
      const char *name = (const char *)entry->Name;
      ULONG_PTR tap;
      if(!strcmp(name, "eaw_dn_decompose")) tap = (ULONG_PTR)trace_decompose;
      else if(!strcmp(name, "eaw_synthesize")) tap = (ULONG_PTR)trace_synthesize;
      else if(!strcmp(name, "nlmeans_denoise")) tap = (ULONG_PTR)trace_nlm;
      else continue;
      DWORD previous, unused;
      if(!VirtualProtect(slots, sizeof(*slots), PAGE_READWRITE, &previous)) exit(6);
      slots->u1.Function = tap;
      if(!VirtualProtect(slots, sizeof(*slots), previous, &unused)) exit(6);
      count++;
    }
    if(count == 3) return;
    break;
  }
  fputs("could not locate all CPU stage imports\n", stderr);
  exit(6);
}

static int capture_band(int device, cl_mem src, cl_mem dst, int width, int height, const char *path)
{
  const float taps[] = {1.0f, 4.0f, 6.0f, 4.0f, 1.0f};
  float filter[25];
  for(int y = 0; y < 5; y++)
    for(int x = 0; x < 5; x++)
      filter[y * 5 + x] = taps[y] * taps[x] / 256.0f;

  const int decompose = dt_opencl_create_kernel(11, "denoiseprofile_decompose");
  const int synthesize = dt_opencl_create_kernel(11, "denoiseprofile_synthesize");
  const unsigned band = 1;
  const float inv_sigma2 = 1.0f;
  const dt_aligned_pixel_t threshold = {0.125f, 0.25f, 0.5f, 0.0f};
  const dt_aligned_pixel_t boost = {1.0f, 1.0f, 1.0f, 1.0f};
  cl_mem weights = dt_opencl_copy_host_to_device_constant(device, sizeof(filter), filter);
  cl_mem coarse = dt_opencl_alloc_device(device, width, height, 16);
  cl_mem detail = dt_opencl_alloc_device(device, width, height, 16);
  const size_t lanes = (size_t)width * height * 4;
  float *planes = dt_alloc_aligned(3 * lanes * sizeof(float));
  int err = -1;
  if(decompose >= 0 && synthesize >= 0 && weights && coarse && detail && planes)
  {
    err = dt_opencl_enqueue_kernel_2d_args(device, decompose, width, height, CLARG(src),
              CLARG(coarse), CLARG(detail), CLARG(width), CLARG(height), CLARG(band),
              CLARG(inv_sigma2), CLARG(weights));
    if(!err) err = dt_opencl_enqueue_kernel_2d_args(device, synthesize, width, height, CLARG(coarse),
              CLARG(detail), CLARG(dst), CLARG(width), CLARG(height), CLARG(threshold), CLARG(boost));
    if(!err) err = dt_opencl_copy_image_to_host(device, planes, coarse, width, height, 16);
    if(!err) err = dt_opencl_copy_image_to_host(device, planes + lanes, detail, width, height, 16);
    if(!err) err = dt_opencl_copy_image_to_host(device, planes + 2 * lanes, dst, width, height, 16);
    if(!err) transfer(path, planes, 3 * lanes * sizeof(float), 1);
  }
  dt_free_align(planes);
  dt_opencl_release_mem_object(weights);
  dt_opencl_release_mem_object(coarse);
  dt_opencl_release_mem_object(detail);
  if(decompose >= 0) dt_opencl_free_kernel(decompose);
  if(synthesize >= 0) dt_opencl_free_kernel(synthesize);
  return err;
}

int main(int argc, char **argv)
{
  if(argc != 9 && argc != 12 && argc != 13)
  {
    fprintf(stderr, "usage: %s plugin.dll params input output width height workers repeats\n", argv[0]);
    return 2;
  }
  HMODULE plugin = LoadLibraryA(argv[1]);
  if(!plugin)
  {
    fprintf(stderr, "LoadLibrary failed: %lu\n", GetLastError());
    return 2;
  }
  init_pipe_fn init_piece = (init_pipe_fn)GetProcAddress(plugin, "init_pipe");
  init_pipe_fn cleanup_piece = (init_pipe_fn)GetProcAddress(plugin, "cleanup_pipe");
  commit_fn commit_piece = (commit_fn)GetProcAddress(plugin, "commit_params");
  process_fn process_cpu = (process_fn)GetProcAddress(plugin, "process");
  migrate_fn migrate = (migrate_fn)GetProcAddress(plugin, "legacy_params_to11");
  if(!init_piece || !cleanup_piece || !commit_piece || !process_cpu || !migrate) return 2;

  const int width = atoi(argv[5]), height = atoi(argv[6]), workers = atoi(argv[7]);
  dt_iop_module_t module = {0};
  dt_dev_pixelpipe_t pipe = {0};
  dt_dev_pixelpipe_iop_t piece = {0};
  float params[PARAM_BYTES / sizeof(float)];
  float defaults[PARAM_BYTES / sizeof(float)];
  transfer(argv[2], params, sizeof(params), 0);
  memcpy(defaults, params, sizeof(params));
  module.default_params = (dt_iop_params_t *)defaults;
  if(!strcmp(argv[3], "legacy"))
  {
    if(width == 11)
    {
      legacy_fn legacy = (legacy_fn)GetProcAddress(plugin, "legacy_params");
      void *result = NULL;
      int32_t bytes = 0;
      int version = 0;
      if(!legacy || legacy(&module, params, 11, &result, &bytes, &version)
         || version != 12 || bytes != PARAM_BYTES) return 3;
      transfer(argv[4], result, bytes, 1);
      free(result);
      return 0;
    }
    // Use the shipped helper with the full physical struct extent on both sides.
    // This isolates the stray final word from the v11 serialized prefix.
    float result[PARAM_BYTES / sizeof(float)] = {0};
    if(migrate(&module, params, width, result, 11)) return 3;
    transfer(argv[4], result, PARAM_BYTES - 4, 1);
    return 0;
  }

  const gboolean use_cl = argc >= 12;
  if(use_cl)
  {
    char *dt_args[] = { argv[0], "--datadir", argv[9], "--configdir", argv[10],
                       "--cachedir", argv[11], "-d", "opencl", "--library", ":memory:", NULL };
    if(dt_init(11, dt_args, FALSE, FALSE, NULL)) return 4;
  }

  darktable.num_openmp_threads = workers;
  omp_set_dynamic(0);
  omp_set_num_threads(workers);
  pipe.type = DT_DEV_PIXELPIPE_EXPORT;
  pipe.dsc.temperature.coeffs[0] = 2.0f;
  pipe.dsc.temperature.coeffs[1] = 1.0f;
  pipe.dsc.temperature.coeffs[2] = 1.5f;
  pipe.dsc.processed_maximum[0] = 1.5f;
  pipe.dsc.processed_maximum[1] = 1.0f;
  pipe.dsc.processed_maximum[2] = 2.25f;
  piece.pipe = &pipe;
  piece.module = &module;
  piece.colors = 4;
  piece.iscale = 1.0f;
  dt_iop_roi_t roi = { .width = width, .height = height, .scale = 1.0f };
  piece.buf_in = roi;
  const char *geometry = getenv("P494_ROI");
  if(geometry && sscanf(geometry, "%d,%d,%f,%f", &piece.buf_in.width, &piece.buf_in.height,
                        &roi.scale, &piece.iscale) != 4) return 2;
  const size_t size = (size_t)4 * width * height * sizeof(float);
  float *input = dt_alloc_aligned(size);
  float *output = dt_alloc_aligned(size);
  if(!input || !output) return 2;
  transfer(argv[3], input, size, 0);
  init_piece(&module, &pipe, &piece);
  commit_piece(&module, (dt_iop_params_t *)params, &pipe, &piece);
  trace_dir = getenv("P494_CPU_TRACE");
  if(trace_dir && !use_cl)
  {
    install_cpu_taps(plugin);
    process_cpu(&module, &piece, input, output, &roi, &roi);
    transfer(argv[4], output, size, 1);
    cleanup_piece(&module, &pipe, &piece);
    dt_free_align(input);
    dt_free_align(output);
    return 0;
  }
  const int repeats = atoi(argv[8]);
  double elapsed;
  if(use_cl)
  {
    const int device = dt_opencl_lock_device(DT_DEV_PIXELPIPE_EXPORT);
    if(device < 0)
    {
      fputs("no locked OpenCL export device\n", stderr);
      return 5;
    }
    piece.pipe->devid = device;
    dt_opencl_check_tuning(device);
    dt_iop_module_so_t so = {0};
    global_fn init_plugin = (global_fn)GetProcAddress(plugin, "init_global");
    global_fn cleanup_plugin = (global_fn)GetProcAddress(plugin, "cleanup_global");
    process_cl_fn run_cl = (process_cl_fn)GetProcAddress(plugin, "process_cl");
    if(!init_plugin || !cleanup_plugin || !run_cl)
    {
      fputs("missing OpenCL module export\n", stderr);
      return 5;
    }
    init_plugin(&so);
    module.global_data = so.data;
    cl_mem src = dt_opencl_copy_host_to_image(device, input, width, height, 16);
    cl_mem dst = dt_opencl_alloc_device(device, width, height, 16);
    if(!src || !dst)
    {
      fprintf(stderr, "OpenCL image allocation on device %d: src=%p dst=%p\n", device, src, dst);
      return 5;
    }
    if(argc == 13)
    {
      const int error = capture_band(device, src, dst, width, height, argv[4]);
      dt_opencl_release_mem_object(src);
      dt_opencl_release_mem_object(dst);
      cleanup_plugin(&so);
      dt_opencl_unlock_device(device);
      cleanup_piece(&module, &pipe, &piece);
      dt_free_align(input);
      dt_free_align(output);
      dt_cleanup();
      return error ? 5 : 0;
    }
    int error = run_cl(&module, &piece, src, dst, &roi, &roi);
    dt_opencl_finish(device);
    const double start = omp_get_wtime();
    for(int i = 0; !error && i < repeats; i++)
    {
      error = run_cl(&module, &piece, src, dst, &roi, &roi);
      dt_opencl_finish(device);
    }
    elapsed = omp_get_wtime() - start;
    if(!error) error = dt_opencl_copy_image_to_host(device, output, dst, width, height, 16);
    dt_opencl_release_mem_object(src);
    dt_opencl_release_mem_object(dst);
    cleanup_plugin(&so);
    dt_opencl_unlock_device(device);
    if(error)
    {
      fprintf(stderr, "OpenCL capture failed: %d\n", error);
      return 5;
    }
  }
  else
  {
    process_cpu(&module, &piece, input, output, &roi, &roi);
    const double start = omp_get_wtime();
    for(int i = 0; i < repeats; i++)
      process_cpu(&module, &piece, input, output, &roi, &roi);
    elapsed = omp_get_wtime() - start;
  }
  fprintf(stdout, "%.6f ms\n", elapsed * 1000 / repeats);
  transfer(argv[4], output, size, 1);
  cleanup_piece(&module, &pipe, &piece);
  dt_free_align(input);
  dt_free_align(output);
  if(use_cl) dt_cleanup();
  return 0;
}
