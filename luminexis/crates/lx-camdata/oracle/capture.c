/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "common/darktable.h"
#include "common/file_location.h"
#include "develop/imageop.h"
#include "develop/pixelpipe_hb.h"
#include <windows.h>
#include "common/image_cache.h"
#include "common/noiseprofiles.h"
#include "common/wb_presets.h"
#include "dtbridge.h"
#include "imageio/imageio_common.h"
#include <stdio.h>
#include <string.h>

static void words(const float *values, const int count)
{
  for(int i = 0; i < count; i++)
  {
    uint32_t bits;
    memcpy(&bits, values + i, sizeof(bits));
    printf("\t%08x", bits);
  }
}

static dt_noiseprofile_t noise_at(const GList *profiles, const int iso, const int emit)
{
  dt_noiseprofile_t profile = dt_noiseprofile_generic;
  const dt_noiseprofile_t *previous = NULL;
  const char *source = "generic";
  char bracket[64];
  for(const GList *p = profiles; p; p = p->next)
  {
    const dt_noiseprofile_t *current = p->data;
    if(current->iso == iso)
    {
      profile = *current;
      source = current->name;
      break;
    }
    if(previous && previous->iso < iso && iso < current->iso)
    {
      profile.iso = iso;
      dt_noiseprofile_interpolate(previous, current, &profile);
      snprintf(bracket, sizeof bracket, "%d:%d", previous->iso, current->iso);
      source = bracket;
      break;
    }
    previous = current;
  }
  if(emit)
  {
    printf("CAM\tnoise\t%d\t%s", iso, source);
    words(profile.a, 3);
    words(profile.b, 3);
    puts("");
  }
  return profile;
}

static void print_wb(const char *kind, const dt_wb_data *p, const char *name,
                     const int lower, const int upper)
{
  printf("CAM\t%s\t%s\t%d\t%d\t%d", kind, name, p->tuning, lower, upper);
  for(int c = 0; c < 4; c++)
  {
    uint64_t bits;
    memcpy(&bits, p->channels + c, sizeof(bits));
    printf("\t%016llx", (unsigned long long)bits);
  }
  const float applied[4] = {p->channels[0], p->channels[1], p->channels[2], p->channels[3]};
  words(applied, 4);
  puts("");
}

static int camera_matches(const dt_wb_data *preset, const dt_image_t *image)
{
  return !strcmp(preset->make, image->camera_maker) && !strcmp(preset->model, image->camera_model);
}

static void reverse_wb(const GPtrArray *camera_presets, const dt_wb_data *sample)
{
  const float input[4] = {sample->channels[0], sample->channels[1], sample->channels[2], sample->channels[3]};
  const char *name = "";
  int matched_tuning = 0, lower = 0, upper = 0;
  for(guint i = 0; i < camera_presets->len; i++)
  {
    const dt_wb_data *row = g_ptr_array_index(camera_presets, i);
    if(dt_dev_equal_chroma(input, row->channels))
    {
      name = row->name;
      matched_tuning = lower = upper = row->tuning;
      goto found;
    }
  }
  for(guint i = 1; i < camera_presets->len; i++)
  {
    const dt_wb_data *lo = g_ptr_array_index(camera_presets, i - 1);
    const dt_wb_data *hi = g_ptr_array_index(camera_presets, i);
    if(strcmp(lo->name, hi->name)) continue;
    for(int tune = lo->tuning + 1; tune < hi->tuning; tune++)
    {
      dt_wb_data interpolated = {.tuning = tune};
      dt_wb_preset_interpolate(lo, hi, &interpolated);
      if(dt_dev_equal_chroma(input, interpolated.channels))
      {
        name = lo->name;
        matched_tuning = tune;
        lower = lo->tuning;
        upper = hi->tuning;
        goto found;
      }
    }
  }
found:
  printf("CAM\treverse-wb\t%s\t%d\t%d\t%d", name, matched_tuning, lower, upper);
  words(input, 4);
  puts("");
}

static void all_wb(const dt_image_t *image)
{
  const int count = dt_wb_presets_count();
  GPtrArray *camera_presets = g_ptr_array_new();
  for(int i = 0; i < count; i++)
  {
    dt_wb_data *row = dt_wb_preset(i);
    if(camera_matches(row, image)) g_ptr_array_add(camera_presets, row);
  }
  int found = 0;
  const char *last_name = NULL;
  for(int i = 0; i < count; i++)
  {
    const dt_wb_data *first = dt_wb_preset(i);
    if(!camera_matches(first, image)) continue;
    if(!found++) print_wb("first", first, first->name, first->tuning, first->tuning);
    if(last_name && !strcmp(last_name, first->name)) continue;
    last_name = first->name;
    if(dt_image_is_ldr(image)) continue;

    int max = i;
    if(first->tuning)
      for(int j = i + 1; j < count && !strcmp(first->name, dt_wb_preset(j)->name); j++)
        if(dt_wb_preset(j)->tuning > dt_wb_preset(max)->tuning) max = j;

    for(int j = i; j <= max; j++)
    {
      const dt_wb_data *current = dt_wb_preset(j);
      if(!camera_matches(current, image) || strcmp(first->name, current->name)) break;
      print_wb("wb", current, current->name, current->tuning, current->tuning);
      reverse_wb(camera_presets, current);
      if(j == i) continue;
      const dt_wb_data *previous = dt_wb_preset(j - 1);
      for(int tuning = previous->tuning + 1; tuning < current->tuning; tuning++)
      {
        dt_wb_data out = {.tuning = tuning};
        dt_wb_preset_interpolate(previous, current, &out);
        print_wb("wb", &out, first->name, previous->tuning, current->tuning);
        reverse_wb(camera_presets, &out);
      }
    }
  }
  if(!found) puts("CAM\tno-wb");
  dt_wb_data unmatched = {.channels = {123.0, 456.0, 789.0, 0.0}};
  reverse_wb(camera_presets, &unmatched);
  g_ptr_array_free(camera_presets, TRUE);
}

/* Leading fields of colorin.c's private data, and its version-7 params. */
typedef struct
{
  gboolean clear_input;
  cmsHPROFILE input;
} colorin_data_prefix;

typedef struct
{
  dt_colorspaces_color_profile_type_t type;
  char filename[DT_IOP_COLOR_ICC_LEN];
  dt_iop_color_intent_t intent;
  int normalize;
  gboolean blue_mapping;
  dt_colorspaces_color_profile_type_t type_work;
  char filename_work[DT_IOP_COLOR_ICC_LEN];
} colorin_params;

typedef void (*colorin_pipe_fn)(dt_iop_module_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *);
typedef void (*colorin_commit_fn)(dt_iop_module_t *, dt_iop_params_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *);

static HMODULE colorin_plugin;
static colorin_pipe_fn colorin_init, colorin_cleanup;
static colorin_commit_fn colorin_commit;
static dt_develop_t colorin_dev;

static int init_colorin_probe(void)
{
  char dir[PATH_MAX], path[PATH_MAX];
  dt_loc_get_plugindir(dir, sizeof dir);
  snprintf(path, sizeof path, "%s/plugins/libcolorin.dll", dir);
  colorin_plugin = LoadLibraryA(path);
  if(!colorin_plugin) return 0;
  colorin_init = (colorin_pipe_fn)GetProcAddress(colorin_plugin, "init_pipe");
  colorin_cleanup = (colorin_pipe_fn)GetProcAddress(colorin_plugin, "cleanup_pipe");
  colorin_commit = (colorin_commit_fn)GetProcAddress(colorin_plugin, "commit_params");
  if(!colorin_init || !colorin_cleanup || !colorin_commit) return 0;
  dt_dev_init(&colorin_dev, FALSE);
  return 1;
}

static int effective_profile(const dt_image_t *image, const int requested)
{
  colorin_dev.image_storage = *image;
  dt_iop_module_t module = {.dev = &colorin_dev};
  dt_dev_pixelpipe_t pipe = {.image = *image, .type = DT_DEV_PIXELPIPE_EXPORT};
  dt_dev_pixelpipe_iop_t piece = {.pipe = &pipe, .enabled = TRUE};
  colorin_params params = {.type = requested, .type_work = DT_COLORSPACE_LIN_REC2020};
  colorin_init(&module, &pipe, &piece);
  colorin_commit(&module, (dt_iop_params_t *)&params, &pipe, &piece);

  colorin_data_prefix data;
  memcpy(&data, piece.data, sizeof data);
  int kind = requested;
  for(int i = DT_COLORSPACE_SRGB; data.input && i < DT_COLORSPACE_LAST; i++)
  {
    const dt_colorspaces_color_profile_t *profile = dt_colorspaces_get_profile(i, "", DT_PROFILE_DIRECTION_IN);
    if(profile && profile->profile == data.input)
    {
      kind = i;
      break;
    }
  }
  colorin_cleanup(&module, &pipe, &piece);
  return kind;
}

static void capture(const char *path)
{
  printf("CAM\tphoto\t%s\n", path);
  const int id = dtb_load(path);
  if(id <= 0)
  {
    puts("CAM\treject\timport");
    return;
  }
  char history[8192];
  double colorin;
  if(dtb_history(id, history, sizeof(history)) < 0 || dtb_get_param(id, "colorin", "type", &colorin))
  {
    puts("CAM\treject\thistory");
    return;
  }
  const dt_image_t *image = dt_image_cache_get(id, 'r');
  if(!image)
  {
    puts("CAM\treject\tcache");
    return;
  }

  printf("CAM\tidentity\t%s\t%s\t%s\t%s\t%s\n",
         image->exif_maker, image->exif_model, image->camera_maker, image->camera_model, image->camera_alias);
  printf("CAM\tprofile\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\n",
         (int)colorin, image->loader, image->load_status,
         !!(image->flags & DT_IMAGE_4BAYER), dt_image_is_monochrome(image), dt_image_is_ldr(image),
         dt_image_is_matrix_correction_supported(image), dt_image_is_hdr(image),
         image->colorspace, !!image->profile);
  printf("CAM\tstandard");
  words((const float *)image->adobe_XYZ_to_CAM, 12);
  puts("");
  if(dt_is_valid_colormatrix(image->d65_color_matrix[0]))
  {
    printf("CAM\tembedded");
    words(image->d65_color_matrix, 9);
    puts("");
  }
  all_wb(image);

  GList *profiles = dt_noiseprofile_get_matching(image);
  noise_at(profiles, (int)image->exif_iso, 1);
  if(profiles)
  {
    const dt_noiseprofile_t *first = profiles->data;
    noise_at(profiles, first->iso - 1, 1);
    noise_at(profiles, first->iso, 1);
    for(GList *row = profiles->next; row; row = row->next)
    {
      const dt_noiseprofile_t *lower = row->prev->data;
      const dt_noiseprofile_t *upper = row->data;
      if(upper->iso - lower->iso > 1)
      {
        noise_at(profiles, lower->iso + (upper->iso - lower->iso) / 2, 1);
        break;
      }
    }
  }
  g_list_free_full(profiles, dt_noiseprofile_free);
  const dt_image_t snapshot = *image;
  dt_image_cache_read_release(image);
  printf("CAM\teffective\t%d\n", effective_profile(&snapshot, (int)colorin));
}

static const struct
{
  const char *maker, *model;
  int iso;
} cases[] = {
  {"PENTAX Corporation", "PENTAX K10D", 400},
  {"PENTAX", "PENTAX 645D", 400},
  {"RICOH IMAGING COMPANY, LTD.", "PENTAX 645Z", 400},
  {"NIKON CORPORATION", "NIKON D810", 250},
  {"NIKON CORPORATION", "NIKON D810", 251},
  {"Canon", "Canon EOS KISS M", 100},
  {"Canon", "Canon PowerShot SX100 IS", 100},
  {"Unknown Brand", "Unknown Model", 100},
  {"", "", 100}
};

static uint64_t lookup_case(size_t i, int emit)
{
  dt_image_t image = {0};
  dt_imageio_lookup_makermodel(
    cases[i].maker, cases[i].model,
    image.camera_maker, sizeof image.camera_maker,
    image.camera_model, sizeof image.camera_model,
    image.camera_alias, sizeof image.camera_alias);
  if(emit)
    printf("CAM\tlookup\t%s\t%s\t%s\t%s\t%s\n",
           cases[i].maker, cases[i].model, image.camera_maker, image.camera_model, image.camera_alias);

  const dt_wb_data *first = NULL;
  for(int j = 0; j < dt_wb_presets_count(); j++)
  {
    const dt_wb_data *preset = dt_wb_preset(j);
    if(camera_matches(preset, &image))
    {
      first = preset;
      break;
    }
  }
  if(emit)
  {
    if(first) print_wb("first", first, first->name, first->tuning, first->tuning);
    else puts("CAM\tno-wb");
  }

  GList *profiles = dt_noiseprofile_get_matching(&image);
  const dt_noiseprofile_t noise = noise_at(profiles, cases[i].iso, emit);
  g_list_free_full(profiles, dt_noiseprofile_free);
  const float wb = first ? (float)first->channels[0] : 0.0f;
  uint32_t wb_word, noise_word;
  memcpy(&wb_word, &wb, sizeof wb_word);
  memcpy(&noise_word, noise.a, sizeof noise_word);
  return (uint64_t)wb_word + noise_word + (unsigned char)image.camera_alias[0];
}

static void measured_case(int kind, const char *make_model)
{
  cmsHPROFILE profile;
  if(kind == DT_COLORSPACE_ENHANCED_MATRIX) profile = dt_colorspaces_create_darktable_profile(make_model);
  else if(kind == DT_COLORSPACE_VENDOR_MATRIX) profile = dt_colorspaces_create_vendor_profile(make_model);
  else profile = dt_colorspaces_create_alternate_profile(make_model);
  printf("CAM\tmeasured\t%d\t%s\t%d\n", kind, make_model, profile != NULL);
  dt_colorspaces_cleanup_profile(profile);
}

static void edges(void)
{
  const size_t count = sizeof cases / sizeof *cases;
  for(size_t i = 0; i < count; i++) lookup_case(i, 1);
  measured_case(DT_COLORSPACE_ENHANCED_MATRIX, "Canon EOS 5D Mark II");
  measured_case(DT_COLORSPACE_ENHANCED_MATRIX, "canon eos 5d mark ii");
  measured_case(DT_COLORSPACE_ENHANCED_MATRIX, "Unknown Brand Unknown Model");
  measured_case(DT_COLORSPACE_VENDOR_MATRIX, "Canon EOS 400D");
  measured_case(DT_COLORSPACE_VENDOR_MATRIX, "canon eos 400d");
  measured_case(DT_COLORSPACE_ALTERNATE_MATRIX, "Canon EOS 400D");
  measured_case(DT_COLORSPACE_ALTERNATE_MATRIX, "canon eos 400d");
  for(int trial = 0; trial < 5; trial++)
  {
    uint64_t checksum = 0;
    const gint64 start = g_get_monotonic_time();
    for(int repeat = 0; repeat < 1000; repeat++)
      for(size_t i = 0; i < count; i++) checksum += lookup_case(i, 0);
    const gint64 elapsed = g_get_monotonic_time() - start;
    printf("BENCH\t%zu\t%lld\t%llu\n", count * 1000, (long long)elapsed, (unsigned long long)checksum);
  }
}

int main(int argc, char **argv)
{
  if(argc != 6) return 2;
  if(dtb_init(argv[1], argv[2], argv[3])) return 3;
  darktable.num_openmp_threads = atoi(argv[4]);
  omp_set_num_threads(darktable.num_openmp_threads);
  if(!strcmp(argv[5], "--edges"))
  {
    edges();
    dtb_shutdown();
    return 0;
  }
  if(!init_colorin_probe()) return 5;
  FILE *list = fopen(argv[5], "rb");
  if(!list) return 4;
  char path[4096];
  while(fgets(path, sizeof(path), list))
  {
    path[strcspn(path, "\r\n")] = '\0';
    capture(path);
    fflush(stdout);
  }
  fclose(list);
  dt_dev_cleanup(&colorin_dev);
  FreeLibrary(colorin_plugin);
  dtb_shutdown();
  return 0;
}
