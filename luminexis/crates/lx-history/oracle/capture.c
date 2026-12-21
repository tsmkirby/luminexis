/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "common/darktable.h"
#include "common/database.h"
#include "common/dng_opcode.h"
#include "common/exif.h"
#include "common/film.h"
#include "common/image_cache.h"
#include "common/introspection.h"
#include "common/mipmap_cache.h"
#include "develop/blend.h"
#include "develop/develop.h"
#include "develop/imageop.h"

static void hex(const void *blob, size_t size)
{
  const unsigned char *p = blob;
  for(size_t i = 0; i < size; ++i) printf("%02x", p[i]);
}

static void presets(void)
{
  sqlite3_stmt *stmt;
  const char *sql = "SELECT operation, op_version, hex(name), writeprotect, format, "
    "hex(model), hex(maker), hex(lens), iso_min, iso_max, exposure_min, exposure_max, "
    "aperture_min, aperture_max, focal_length_min, focal_length_max, enabled, "
    "hex(op_params), blendop_version, hex(blendop_params), hex(multi_name), "
    "multi_name_hand_edited FROM data.presets WHERE autoapply=1 ORDER BY rowid";
  if(sqlite3_prepare_v2(dt_database_get(darktable.db), sql, -1, &stmt, NULL) != SQLITE_OK)
  {
    fprintf(stderr, "preset query: %s\n", sqlite3_errmsg(dt_database_get(darktable.db)));
    exit(2);
  }
  while(sqlite3_step(stmt) == SQLITE_ROW)
  {
    printf("P");
    for(int i = 0; i < sqlite3_column_count(stmt); ++i)
    {
      if(sqlite3_column_type(stmt, i) == SQLITE_FLOAT) printf("\t%.17g", sqlite3_column_double(stmt, i));
      else printf("\t%s", sqlite3_column_text(stmt, i) ?: (const unsigned char *)"");
    }
    putchar('\n');
  }
  sqlite3_finalize(stmt);

  const char *curves = "SELECT hex(name), hex(maker), hex(model), hex(op_params) "
    "FROM data.presets WHERE operation='basecurve' AND autoapply=0 AND writeprotect=1 ORDER BY rowid";
  if(sqlite3_prepare_v2(dt_database_get(darktable.db), curves, -1, &stmt, NULL) != SQLITE_OK) exit(2);
  while(sqlite3_step(stmt) == SQLITE_ROW)
    printf("K\t%s\t%s\t%s\t%s\n", sqlite3_column_text(stmt, 0), sqlite3_column_text(stmt, 1),
           sqlite3_column_text(stmt, 2), sqlite3_column_text(stmt, 3));
  sqlite3_finalize(stmt);
}

static void snapshot(dt_develop_t *dev, gboolean defaults, gboolean schema)
{
  printf("O\t%d\t%d\t%d\n", dt_ioppr_get_iop_order_list_kind(dev->iop_order_list),
         dev->history_end, dt_develop_blend_version());
  for(GList *l = dev->iop_order_list; l; l = l->next)
  {
    const dt_iop_order_entry_t *e = l->data;
    printf("I\t%s\t%d\t%d\n", e->operation, e->instance, e->o.iop_order);
  }
  for(GList *l = defaults ? dev->iop : NULL; l; l = l->next)
  {
    dt_iop_module_t *m = l->data;
    printf("M\t%s\t%d\t%d\t%d\t%d\t%d\t%d\t", m->op, m->version(), m->flags(),
           m->multi_priority, m->default_enabled, m->hide_enable_button, !!m->reload_defaults);
    hex(m->default_params, m->params_size);
    putchar('\t');
    hex(m->default_blendop_params, sizeof(dt_develop_blend_params_t));
    putchar('\n');
    if(!schema || !m->get_introspection_linear) continue;
    for(dt_introspection_field_t *f = m->get_introspection_linear();
        f && f->header.type != DT_INTROSPECTION_TYPE_NONE; ++f)
    {
      const char *type = NULL;
      switch(f->header.type)
      {
        case DT_INTROSPECTION_TYPE_FLOAT: type = "f32"; break;
        case DT_INTROSPECTION_TYPE_DOUBLE: type = "f64"; break;
        case DT_INTROSPECTION_TYPE_INT:
        case DT_INTROSPECTION_TYPE_ENUM:
        case DT_INTROSPECTION_TYPE_BOOL:
          if(f->header.size == 4) type = "i32";
          if(f->header.size == 1) type = "b8";
          break;
        default: break;
      }
      if(!type) continue;
      printf("F\t%s\t%s\t%s\t%zu\t", m->op, f->header.field_name, type, f->header.offset);
      const char *description = f->header.description;
      if(description) hex(description, strlen(description));
      putchar('\n');
    }
  }
  for(GList *l = dev->history; l; l = l->next)
  {
    dt_dev_history_item_t *h = l->data;
    printf("H\t%s\t%d\t%d\t%d\t%d\t", h->op_name, h->module->version(),
           h->multi_priority, h->iop_order, h->enabled);
    hex(h->params, h->module->params_size);
    putchar('\t');
    hex(h->blend_params, sizeof(dt_develop_blend_params_t));
    putchar('\t');
    hex(h->multi_name, strlen(h->multi_name));
    printf("\t%d\n", h->multi_name_hand_edited);
  }
}

static void edit_sequence(dt_develop_t *dev)
{
  gint64 start = g_get_monotonic_time();
  dt_iop_module_t *module = NULL;
  for(GList *l = dev->iop; l; l = l->next)
  {
    dt_iop_module_t *m = l->data;
    if(!strcmp(m->op, "sharpen") && m->multi_priority == 0) { module = m; break; }
  }
  if(!module) exit(2);
  memcpy(module->params, module->default_params, module->params_size);
  dt_dev_add_history_item_ext(dev, module, TRUE, TRUE);
  dt_dev_write_history(dev);
  puts("A\tadd");
  printf("T\t%lld\n", (long long)(g_get_monotonic_time() - start));
  snapshot(dev, FALSE, FALSE);
  start = g_get_monotonic_time();
  dt_dev_history_item_t *h = g_list_last(dev->history)->data;
  if(h->module != module) exit(2);
  h->enabled = module->enabled = FALSE;
  dt_dev_write_history(dev);
  puts("A\tdisable");
  printf("T\t%lld\n", (long long)(g_get_monotonic_time() - start));
  snapshot(dev, FALSE, FALSE);
  start = g_get_monotonic_time();
  const dt_introspection_field_t *f = module->get_f("amount");
  if(!f || f->header.type != DT_INTROSPECTION_TYPE_FLOAT) exit(2);
  const float amount = 1.375f;
  memcpy((char *)h->params + f->header.offset, &amount, sizeof(amount));
  memcpy((char *)module->params + f->header.offset, &amount, sizeof(amount));
  dt_dev_write_history(dev);
  puts("A\twrite");
  printf("T\t%lld\n", (long long)(g_get_monotonic_time() - start));
  snapshot(dev, FALSE, FALSE);
}

static void legacy_fixtures(const char *cases)
{
  FILE *input = fopen(cases, "r");
  if(!input) exit(2);
  dt_develop_t dev;
  dt_dev_init(&dev, FALSE);
  dev.iop = dt_iop_load_modules(&dev);
  char operation[32];
  int version, size;
  while(fscanf(input, "%31s%d%d", operation, &version, &size) == 3)
  {
    dt_iop_module_t *module = NULL;
    for(GList *l = dev.iop; l; l = l->next)
    {
      dt_iop_module_t *candidate = l->data;
      if(!strcmp(candidate->op, operation)) { module = candidate; break; }
    }
    if(!module || version >= module->version() || size <= 0) exit(2);
    // The denoise v9/v10 callback copies the full current struct before
    // selecting the old fields. Allocate a guard for its out-of-bounds read.
    const size_t storage = !strcmp(operation, "denoiseprofile") && (version == 9 || version == 10)
      ? MAX(size, module->params_size) : size;
    unsigned char *old = calloc(storage, 1);
    for(int pattern = 0; pattern < 3; ++pattern)
    {
      for(int offset = 0; offset + 4 <= size; offset += 4)
      {
        // Each word carries a distinct finite float and contains a zero byte.
        // Fixed-size strings stay terminated when a callback views the same bytes as text.
        const float value = (pattern == 1 ? -1.0f : 1.0f) * (1.0f + (offset / 4 % 251) / 256.0f);
        if(pattern) memcpy(old + offset, &value, sizeof(value));
      }
      if(!strcmp(operation, "colorout") && version > 1 && pattern)
      {
        const char *name = pattern == 1 ? "linear_rgb" : "camera-profile.icc";
        snprintf((char *)old + (version == 4 ? 4 : 0), 100, "%s", name);
      }
      if(!strcmp(operation, "borders") && version > 1 && pattern == 2)
      {
        const float constant = -1.0f;
        memcpy(old + 12, &constant, sizeof(constant));
        if(version == 3) memset(old + 112, 0, 4);
      }
      if(!strcmp(operation, "clipping") && version == 2 && pattern == 2)
      {
        const uint32_t horizontal = 0x40000000u | 0x3e800000u;
        memcpy(old + 20, &horizontal, sizeof(horizontal));
      }
      if(!strcmp(operation, "colorin") && pattern)
      {
        const char *input_profile = pattern == 1 && version <= 3 ? "eprofile" : "camera-profile.icc";
        snprintf((char *)old + (version <= 3 ? 0 : 4), version == 6 ? 512 : 100, "%s", input_profile);
        if(version >= 5)
        {
          const int working_type = pattern == 1 ? DT_COLORSPACE_LIN_REC709 : DT_COLORSPACE_FILE;
          memcpy(old + (version == 5 ? 116 : 528), &working_type, sizeof(working_type));
          snprintf((char *)old + (version == 5 ? 120 : 532), version == 5 ? 100 : 512,
                   "%s", "unknown-working-profile.icc");
        }
      }
      void *migrated = g_memdup2(module->default_params, module->params_size);
      const int status = dt_iop_legacy_params(module, old, storage, version, &migrated, module->version());
      printf("V\t%s\t%d\t%d\t%d\t%d\t", operation, version, module->version(), pattern, status);
      hex(old, size);
      putchar('\t');
      if(status != 1) hex(migrated, module->params_size);
      putchar('\n');
      g_free(migrated);
    }
    free(old);
  }
  fclose(input);
  dt_dev_cleanup(&dev);
}

int main(int argc, char **argv)
{
  if(argc < 5)
  {
    fprintf(stderr, "capture DATADIR MODULEDIR WORK WORKERS [IMAGE ...]\n");
    return 2;
  }
  char *args[18] = { argv[0], "--datadir", argv[1], "--moduledir", argv[2],
    "--configdir", argv[3], "--cachedir", argv[3], "--library", ":memory:",
    "--conf", "write_sidecar_files=never", "--disable-opencl", "-t", argv[4] };
  int options = 16;
  char workflow_option[160];
  const char *workflow = g_getenv("P701_WORKFLOW");
  if(workflow)
  {
    snprintf(workflow_option, sizeof(workflow_option), "plugins/darkroom/workflow=%s", workflow);
    args[options++] = "--conf";
    args[options++] = workflow_option;
  }
  if(dt_init(options, args, FALSE, FALSE, NULL)) return 2;
  printf("W\t%d\n", darktable.num_openmp_threads);
  if(argc == 7 && !strcmp(argv[5], "--legacy"))
  {
    legacy_fixtures(argv[6]);
    dt_cleanup();
    return 0;
  }
  presets();
  for(int i = 5; i < argc; ++i)
  {
    printf("S\t%s\n", argv[i]);
    gchar *dir = g_path_get_dirname(argv[i]);
    dt_film_t film;
    const dt_filmid_t film_id = dt_film_new(&film, dir);
    g_free(dir);
    const dt_imgid_t id = dt_image_import(film_id, argv[i], TRUE, FALSE);
    if(!dt_is_valid_imgid(id))
    {
      puts("E\timage import failed");
      continue;
    }
    const dt_image_t *before = dt_image_cache_get(id, 'r');
    printf("Q\t%d\n", !!(before->flags & DT_IMAGE_AUTO_PRESETS_APPLIED));
    dt_image_cache_read_release(before);
    dt_develop_t dev;
    const gint64 start = g_get_monotonic_time();
    dt_dev_init(&dev, FALSE);
    dt_dev_load_image(&dev, id);
    printf("T\t%lld\n", (long long)(g_get_monotonic_time() - start));
    const dt_image_t *im = &dev.image_storage;
    if(im->load_status != DT_IMAGEIO_OK)
    {
      printf("E\timage load status %d\n", im->load_status);
      dt_mipmap_buffer_t full;
      dt_mipmap_cache_get(&full, id, DT_MIPMAP_FULL, DT_MIPMAP_BLOCKING, 'r');
      printf("R\t%d\t%d\t%d\t%d\n", full.loader_status, !!full.buf, full.width, full.height);
      dt_mipmap_cache_release(&full);
    }
    printf("C\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t", im->buf_dsc.channels,
           im->buf_dsc.datatype == TYPE_FLOAT, im->colorspace, dt_image_is_ldr(im),
           !!im->profile_size, im->width, im->height, !!(im->flags & DT_IMAGE_HDR));
    hex(im->adobe_XYZ_to_CAM, sizeof(im->adobe_XYZ_to_CAM));
    putchar('\t');
    hex(im->d65_color_matrix, sizeof(im->d65_color_matrix));
    putchar('\n');
    for(const GList *l = im->dng_gain_maps; l; l = l->next)
    {
      const dt_dng_gain_map_t *g = l->data;
      printf("G\t%u\t%u\t%u\t%u\t%u\t%u\t%u\t%u\t%u\t%u\t%u\t",
             g->plane, g->planes, g->map_planes, g->row_pitch, g->col_pitch, g->map_points_v,
             g->map_points_h, g->top, g->left, g->bottom, g->right);
      const double geometry[] = { g->map_spacing_v, g->map_spacing_h, g->map_origin_v, g->map_origin_h };
      hex(geometry, sizeof(geometry));
      putchar('\n');
    }
    printf("D\t%d\t%d\t%d\t%d\t%u\t%d\t%d\t%d\t%d\t%d\t%u\t%u\t%u\t%u\t%u\t%u\t%d\t%d\n",
           dt_image_is_rawprepare_supported(im), dt_image_is_raw(im), dt_image_is_mono_sraw(im),
           dt_image_is_monochrome(im), im->buf_dsc.filters, !!(im->flags & DT_IMAGE_4BAYER),
           im->crop_x, im->crop_y, im->crop_right, im->crop_bottom,
           im->raw_black_level_separate[0], im->raw_black_level_separate[1],
           im->raw_black_level_separate[2], im->raw_black_level_separate[3], im->raw_white_point,
           im->fuji_rotation_pos, dt_image_orientation(im),
           !!(dt_image_monochrome_flags(im) & DT_IMAGE_MONOCHROME));
    printf("X\t%s\t%s\t%s\t%s\t%s\t%.9g\t%.9g\t%.9g\t%.9g\t%d\t%d\t%d\t%s\n",
           im->exif_model, im->exif_maker, im->camera_alias, im->camera_maker, im->exif_lens,
           im->exif_iso, im->exif_exposure, im->exif_aperture, im->exif_focal_length,
           dt_image_is_hdr(im), dt_image_is_matrix_correction_supported(im), !!dt_image_monochrome_flags(im),
           im->camera_model);
    double mul[4] = {0};
    const gboolean daylight = dt_colorspaces_conversion_matrices_rgb
      (im->adobe_XYZ_to_CAM, NULL, NULL, im->d65_color_matrix, mul);
    printf("Y\t%.9g\t%.9g\t%.9g\t%.9g\t%.9g\t%.9g\t%d\t", im->exif_crop,
           dt_image_get_exposure_bias(im), im->usercrop[0], im->usercrop[1],
           im->usercrop[2], im->usercrop[3], daylight);
    hex(im->wb_coeffs, 4 * sizeof(float));
    putchar('\t');
    hex(mul, sizeof(mul));
    printf("\t%.9g\t%.9g\t%d\n", im->exif_highlight_preservation, im->exif_focus_distance,
           !!im->exif_correction_type);
    snapshot(&dev, TRUE, i == 5);
    if(g_getenv("P701_CAPTURE_EDITS")) edit_sequence(&dev);
    dt_dev_cleanup(&dev);
  }
  dt_cleanup();
  return 0;
}
