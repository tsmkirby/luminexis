/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "control/conf.h"
#include "develop/blend.h"
#include "develop/imageop.h"
#include <omp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

static void write_bytes(FILE *file, const void *data, size_t bytes)
{
  if(fwrite(data, 1, bytes, file) != bytes) exit(3);
}

static const char *fixture_name(void) { return "mask fixture"; }

static HMODULE load_geometry(dt_iop_module_t *module, const char *path)
{
  HMODULE plugin = LoadLibraryA(path);
  if(!plugin) exit(4);
  module->distort_transform = (void *)GetProcAddress(plugin, "distort_transform");
  module->distort_backtransform = (void *)GetProcAddress(plugin, "distort_backtransform");
  module->distort_mask = (void *)GetProcAddress(plugin, "distort_mask");
  module->modify_roi_out = (void *)GetProcAddress(plugin, "modify_roi_out");
  if(!module->distort_mask || !module->distort_transform || !module->distort_backtransform) exit(4);
  return plugin;
}

static void capture_lens(FILE *file, const char *lens_path, const char *flip_path)
{
  dt_conf_t conf = {0};
  dt_pthread_mutex_init(&conf.mutex, NULL);
  conf.table = g_hash_table_new(g_str_hash, g_str_equal);
  conf.override_entries = g_hash_table_new(g_str_hash, g_str_equal);
  g_hash_table_insert(conf.override_entries, "plugins/lighttable/export/pixel_interpolator_warp", "lanczos3");
  darktable.conf = &conf;

  dt_develop_t dev = {0};
  dt_pthread_mutex_init(&dev.history_mutex, NULL);
  dev.image_storage.p_width = 97;
  dev.image_storage.p_height = 83;
  dev.image_storage.exif_correction_type = CORRECTION_TYPE_SONY;
  dev.image_storage.exif_correction_data.sony.nc = 4;
  const int distortion[] = { 0, -55, -108, -210 };
  for(int i = 0; i < 4; i++) dev.image_storage.exif_correction_data.sony.distortion[i] = distortion[i];
  dt_dev_pixelpipe_t pipe = {0};
  dt_develop_blend_params_t blend = { .mask_mode = DEVELOP_MASK_ENABLED | DEVELOP_MASK_MASK };
  dt_iop_module_t modules[3] = {0};
  dt_iop_module_so_t shared_objects[3] = {0};
  dt_dev_pixelpipe_iop_t pieces[3] = {0};
  GList module_nodes[3] = {0}, piece_nodes[3] = {0};
  const char *names[] = { "fixture", "lens", "flip" };
  const dt_iop_roi_t in = { .width = 72, .height = 62, .scale = 0.75f };
  const dt_iop_roi_t warped = { .x = 7, .y = 11, .width = 55, .height = 43, .scale = 0.75f };
  const dt_iop_roi_t flipped = { .x = 3, .y = 4, .width = 43, .height = 55, .scale = 0.75f };
  const dt_iop_roi_t inputs[] = { in, in, warped };
  const dt_iop_roi_t outputs[] = { in, warped, flipped };
  for(int i = 0; i < 3; i++)
  {
    modules[i].dev = &dev;
    modules[i].name = fixture_name;
    modules[i].so = &shared_objects[i];
    modules[i].position = modules[i].iop_order = i + 1;
    modules[i].blend_params = &blend;
    g_strlcpy(modules[i].op, names[i], sizeof(modules[i].op));
    g_strlcpy(shared_objects[i].op, names[i], sizeof(shared_objects[i].op));
    pieces[i].hash = i + 1;
    pieces[i].module = &modules[i];
    pieces[i].pipe = &pipe;
    pieces[i].enabled = TRUE;
    pieces[i].iscale = 1.0f;
    pieces[i].buf_in = (dt_iop_roi_t){ .width = 97, .height = 83, .scale = 1.0f };
    pieces[i].processed_roi_in = inputs[i];
    pieces[i].processed_roi_out = outputs[i];
    module_nodes[i].data = &modules[i];
    piece_nodes[i].data = &pieces[i];
    if(i)
    {
      module_nodes[i - 1].next = &module_nodes[i];
      module_nodes[i].prev = &module_nodes[i - 1];
      piece_nodes[i - 1].next = &piece_nodes[i];
      piece_nodes[i].prev = &piece_nodes[i - 1];
    }
  }
  pipe.iop = module_nodes;
  pipe.nodes = piece_nodes;
  const HMODULE lens = load_geometry(&modules[1], lens_path);
  load_geometry(&modules[2], flip_path);
  void (*init_pipe)(dt_iop_module_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *)
    = (void *)GetProcAddress(lens, "init_pipe");
  void (*commit_params)(dt_iop_module_t *, dt_iop_params_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *)
    = (void *)GetProcAddress(lens, "commit_params");
  void (*cleanup_pipe)(dt_iop_module_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *)
    = (void *)GetProcAddress(lens, "cleanup_pipe");
  if(!init_pipe || !commit_params || !cleanup_pipe) exit(4);
  // The lens v10 ABI uses the same 356 bytes as LensParams.
  union { float f[89]; int32_t i[89]; } params = {0};
  params.i[0] = 0; // embedded metadata
  params.i[1] = 7; // all correction flags
  for(int i = 304 / 4; i <= 320 / 4; i++) params.f[i] = 1.0f;
  params.i[324 / 4] = 1; // metadata algorithm v2
  params.f[328 / 4] = 1.1f;
  params.i[332 / 4] = 1; // committed params
  init_pipe(&modules[1], &pipe, &pieces[1]);
  commit_params(&modules[1], (dt_iop_params_t *)&params, &pipe, &pieces[1]);

  dt_image_orientation_t orientation = ORIENTATION_FLIP_X | ORIENTATION_SWAP_XY;
  pieces[2].data = &orientation;
  const size_t area = (size_t)in.width * in.height;
  float *mask = dt_alloc_align_float(area);
  for(size_t i = 0; i < area; i++) mask[i] = (i * 17 % 109) * (1.0f / 128.0f);
  pieces[0].raster_masks = g_hash_table_new(g_direct_hash, g_direct_equal);
  g_hash_table_insert(pieces[0].raster_masks, GINT_TO_POINTER(19), mask);

  const float initial[][2] = {{1.0f, 2.0f}, {42.75f, 53.125f}, {-0.25f, 11.0f}, {85.25f, 71.5f}};
  float points[G_N_ELEMENTS(initial)][2];
  memcpy(points, initial, sizeof(points));
  if(!dt_dev_distort_transform_plus(&dev, &pipe, modules[2].iop_order, DT_DEV_TRANSFORM_DIR_BACK_INCL,
                                    &points[0][0], G_N_ELEMENTS(points))) exit(5);
  write_bytes(file, points, sizeof(points));
  memcpy(points, initial, sizeof(points));
  if(!dt_dev_distort_backtransform_plus(&dev, &pipe, modules[2].iop_order, DT_DEV_TRANSFORM_DIR_BACK_INCL,
                                        &points[0][0], G_N_ELEMENTS(points))) exit(5);
  write_bytes(file, points, sizeof(points));
  for(int i = 1; i < 3; i++)
  {
    gboolean free_mask = FALSE;
    float *plane = dt_dev_get_raster_mask(&pieces[i], &modules[0], 19, &modules[i], &free_mask);
    if(!plane) exit(5);
    write_bytes(file, plane, (size_t)outputs[i].width * outputs[i].height * sizeof(*plane));
    if(free_mask) dt_free_align(plane);
  }
  for(int i = 1; i < 3; i++) dt_free_align(pieces[i].raster_mask_cache.data);
  for(int i = 0; i < 2; i++) dt_free_align(pipe.mask_distort_buf[i]);
  dt_free_align(mask);
  g_hash_table_destroy(pieces[0].raster_masks);
  cleanup_pipe(&modules[1], &pipe, &pieces[1]);
  g_hash_table_destroy(conf.table);
  g_hash_table_destroy(conf.override_entries);
  dt_pthread_mutex_destroy(&conf.mutex);
  dt_pthread_mutex_destroy(&dev.history_mutex);
  darktable.conf = NULL;
}
int main(int argc, char **argv)
{
  if(argc != 7) return 2;
  omp_set_dynamic(0);
  omp_set_num_threads(atoi(argv[1]));
  darktable.num_openmp_threads = atoi(argv[1]);
  FILE *file = fopen(argv[2], "wb");
  if(!file) return 2;
  enum { SOURCE, DISABLED, FLIP, CROP, PASS, ROTATE, BAD, STAGES };
  const dt_iop_roi_t in = { .width = 71, .height = 53, .scale = 0.75f };
  const dt_iop_roi_t flipped = { .width = 53, .height = 71, .scale = 0.75f };
  const dt_iop_roi_t crop = { .x = 7, .y = 11, .width = 41, .height = 57, .scale = 0.75f };
  const dt_iop_roi_t rotate = { .x = -3, .y = 2, .width = 37, .height = 39, .scale = 0.75f };
  const dt_iop_roi_t inputs[] = { in, in, in, flipped, crop, crop, rotate };
  const dt_iop_roi_t outputs[] = { in, crop, flipped, crop, crop, rotate, crop };
  const char *names[] = { "fixture", "crop", "flip", "crop", "fixture", "rotatepixels", "fixture" };
  dt_develop_t dev = {0};
  dt_pthread_mutex_init(&dev.history_mutex, NULL);
  dt_dev_pixelpipe_t pipe = {0};
  dt_develop_blend_params_t blend = { .mask_mode = DEVELOP_MASK_ENABLED | DEVELOP_MASK_MASK };
  dt_iop_module_t modules[STAGES] = {0};
  dt_iop_module_so_t shared_objects[STAGES] = {0};
  dt_dev_pixelpipe_iop_t pieces[STAGES] = {0};
  GList module_nodes[STAGES] = {0}, piece_nodes[STAGES] = {0};
  for(int i = 0; i < STAGES; i++)
  {
    modules[i].dev = &dev;
    modules[i].name = fixture_name;
    modules[i].so = &shared_objects[i];
    modules[i].position = i + 1;
    g_strlcpy(shared_objects[i].op, names[i], sizeof(shared_objects[i].op));
    pieces[i].hash = i + 1;
    modules[i].iop_order = i + 1;
    modules[i].blend_params = &blend;
    g_strlcpy(modules[i].op, names[i], sizeof(modules[i].op));
    pieces[i].module = &modules[i];
    pieces[i].pipe = &pipe;
    pieces[i].enabled = i != DISABLED;
    pieces[i].iscale = 0.5f;
    pieces[i].buf_in = inputs[i];
    pieces[i].processed_roi_in = inputs[i];
    pieces[i].processed_roi_out = outputs[i];
    pieces[i].raster_masks = g_hash_table_new(g_direct_hash, g_direct_equal);
    module_nodes[i].data = &modules[i];
    piece_nodes[i].data = &pieces[i];
    if(i)
    {
      module_nodes[i - 1].next = &module_nodes[i];
      module_nodes[i].prev = &module_nodes[i - 1];
      piece_nodes[i - 1].next = &piece_nodes[i];
      piece_nodes[i].prev = &piece_nodes[i - 1];
    }
  }
  pipe.iop = module_nodes;
  pipe.nodes = piece_nodes;
  load_geometry(&modules[FLIP], argv[3]);
  load_geometry(&modules[CROP], argv[4]);
  load_geometry(&modules[DISABLED], argv[4]);
  load_geometry(&modules[ROTATE], argv[5]);
  dt_image_orientation_t orientation = ORIENTATION_FLIP_X | ORIENTATION_SWAP_XY;
  struct { float aspect, cx, cy, cw, ch; int rn, rd; } crop_data = { 0, .125f, .15625f, .875f, .96875f, 0, 0 };
  struct { uint32_t rx, ry; float m[4]; } rotate_data = { 9, 13, { .8f, -.6f, .6f, .8f } };
  pieces[FLIP].data = &orientation;
  pieces[CROP].data = &crop_data;
  pieces[DISABLED].data = &crop_data;
  pieces[ROTATE].data = &rotate_data;
  pieces[FLIP].buf_in.width = 97;
  pieces[FLIP].buf_in.height = 83;
  const int source_ids[] = { SOURCE, FLIP };
  for(unsigned i = 0; i < G_N_ELEMENTS(source_ids); i++)
  {
    const int index = source_ids[i];
    const size_t area = (size_t)outputs[index].width * outputs[index].height;
    float *mask = dt_alloc_align_float(area);
    for(size_t j = 0; j < area; j++)
      mask[j] = ((i * 107 + j * 73 + j / outputs[index].width * 19) % 401) * (1.0f / 512.0f);
    g_hash_table_insert(pieces[index].raster_masks, GINT_TO_POINTER(19), mask);
  }
  write_bytes(file, "LXRH", 4);
  const int targets[] = { FLIP, CROP, PASS, ROTATE, BAD };
  const float base[][2] = { {0, 0}, { 1.375f, -0.3f }, { -6.5f, 74.875f }, { 48.45f, 11.17f } };
  for(unsigned i = 0; i < G_N_ELEMENTS(targets); i++)
  {
    const int target = targets[i];
    for(int backward = 0; backward < 2; backward++)
    {
      float points[G_N_ELEMENTS(base)][2];
      memcpy(points, base, sizeof(points));
      if(!(backward
           ? dt_dev_distort_backtransform_plus(&dev, &pipe, modules[target].iop_order,
               DT_DEV_TRANSFORM_DIR_BACK_INCL, &points[0][0], G_N_ELEMENTS(points))
           : dt_dev_distort_transform_plus(&dev, &pipe, modules[target].iop_order,
               DT_DEV_TRANSFORM_DIR_BACK_INCL, &points[0][0], G_N_ELEMENTS(points)))) return 5;
      write_bytes(file, points, sizeof(points));
    }
    for(unsigned p = 0; p < G_N_ELEMENTS(source_ids); p++)
    {
      gboolean free_mask = FALSE;
      float *plane = dt_dev_get_raster_mask(&pieces[target], &modules[source_ids[p]], 19, &modules[target], &free_mask);
      const uint32_t count = plane ? (size_t)outputs[target].width * outputs[target].height : 0;
      write_bytes(file, &count, sizeof(count));
      if(count) write_bytes(file, plane, count * sizeof(*plane));
      if(free_mask) dt_free_align(plane);
    }
  }
  for(unsigned i = 0; i < G_N_ELEMENTS(source_ids); i++)
    dt_free_align(g_hash_table_lookup(pieces[source_ids[i]].raster_masks, GINT_TO_POINTER(19)));
  for(int i = 0; i < STAGES; i++)
  {
    dt_free_align(pieces[i].raster_mask_cache.data);
    g_hash_table_destroy(pieces[i].raster_masks);
  }
  for(int i = 0; i < 2; i++) dt_free_align(pipe.mask_distort_buf[i]);
  dt_pthread_mutex_destroy(&dev.history_mutex);
  capture_lens(file, argv[6], argv[3]);
  return fclose(file) != 0;
}
