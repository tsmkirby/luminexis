/* Included only in the benchmark copy of darktable's pixelpipe. */
#include "develop/develop.h"
#include "develop/imageop.h"
#include "common/iop_profile.h"
#include <glib/gstdio.h>

/* Prefix of darktable 5.6.2's private colorin data, through the profile kind. */
typedef struct
{
  gboolean clear_input;
  cmsHPROFILE input, nrgb;
  cmsHTRANSFORM *transforms[3];
  float lut[3][0x10000];
  dt_colormatrix_t cmatrix, nmatrix, lmatrix;
  float unbounded[3][3];
  gboolean blue_mapping, nonlinear;
  dt_colorspaces_color_profile_type_t type;
} p859_colorin_data;

static void p859_cpu_module_capture(dt_iop_module_t *module, dt_dev_pixelpipe_iop_t *piece,
                                    const void *input, const dt_iop_roi_t *in,
                                    const dt_iop_roi_t *out, int colorspace)
{
  const char *fixture = g_getenv("P859_CPU_FIXTURE");
  const char *operation = g_getenv("P859_CPU_MODULE");
  if(!fixture || !operation || strcmp(module->op, operation)) return;
  const gboolean rawprepare = !strcmp(operation, "rawprepare");
  const gboolean sigmoid = !strcmp(operation, "sigmoid");
  const gboolean exposure = !strcmp(operation, "exposure");
  const gboolean colorout = !strcmp(operation, "colorout");
  const gboolean colorin = !strcmp(operation, "colorin");
  const gboolean mixer = !strcmp(operation, "channelmixerrgb");
  const gboolean balance = !strcmp(operation, "colorbalancergb");
  const gboolean highlights = !strcmp(operation, "highlights");
  const gboolean finalscale = !strcmp(operation, "finalscale");
  const gboolean equalizer = !strcmp(operation, "colorequal");
  const gboolean texture = !strcmp(operation, "atrous");
  const gboolean clarity = !strcmp(operation, "bilat");
  const gboolean haze = !strcmp(operation, "hazeremoval");
  const gboolean sharpen = !strcmp(operation, "sharpen");
  const gboolean shadhi = !strcmp(operation, "shadhi");
  const gboolean agx = !strcmp(operation, "agx");
  const gboolean filmic = !strcmp(operation, "filmicrgb");
  const gboolean basecurve = !strcmp(operation, "basecurve");
  const gboolean rgbcurve = !strcmp(operation, "rgbcurve");
  const gboolean toneequal = !strcmp(operation, "toneequal");
  const size_t spatial_size = equalizer ? 128 : texture ? 248 : clarity ? 20 : haze ? 16 :
      sharpen ? 12 : shadhi ? 48 : agx ? 144 : filmic ? 116 : basecurve ? 520 : rgbcurve ? 516 : toneequal ? 72 : 0;
  const unsigned lanes = (rawprepare || highlights || !strcmp(operation, "temperature")) ? 1 : 4;
  if(piece->dsc_in.datatype != (rawprepare ? TYPE_UINT16 : TYPE_FLOAT)
     || piece->dsc_in.channels != lanes
     || piece->dsc_out.datatype != TYPE_FLOAT || piece->dsc_out.channels != lanes
     || in->width <= 0 || in->height <= 0 || out->width <= 0 || out->height <= 0
     || ((!highlights && !finalscale) && (in->x || in->y || out->x || out->y))
     || (lanes == 1 && !(rawprepare ? piece->pipe->dsc.filters : piece->filters))
     || (rawprepare ? (in->scale != 1.0f || out->scale != 1.0f || piece->iscale != 1.0f)
                    : (!highlights && !finalscale && memcmp(in, out, sizeof(*in)) != 0)))
  {
    fprintf(stderr, "P859 %s ROI or format unsupported\n", operation);
    return;
  }
  const void *sigmoid_params = NULL;
  const void *point_params = NULL;
  const void *spatial_params = NULL;
  if(spatial_size)
  {
    const dt_dev_history_item_t *item = dt_dev_get_history_item(module->dev, module->op);
    const dt_iop_order_iccprofile_info_t *work = dt_ioppr_get_pipe_work_profile_info(piece->pipe);
    if(!item || !item->enabled || module->params_size != spatial_size
       || (texture || clarity || sharpen || shadhi ? colorspace != IOP_CS_LAB
                              : colorspace != IOP_CS_RGB || !work || work->type != DT_COLORSPACE_LIN_REC2020))
    {
      fprintf(stderr, "P859 %s unsupported active parameters or input profile\n", operation);
      return;
    }
    // Bilat copies the checked history struct directly. Haze has no commit transform.
    spatial_params = clarity || haze ? piece->data : item->params;
    int mode;
    if(clarity)
    {
      memcpy(&mode, spatial_params, sizeof(mode));
      if(mode != 1) return;
    }
  }
  if(mixer || balance)
  {
    const dt_dev_history_item_t *item = dt_dev_get_history_item(module->dev, module->op);
    const dt_iop_order_iccprofile_info_t *work = dt_ioppr_get_pipe_work_profile_info(piece->pipe);
    if(!work || work->type != DT_COLORSPACE_LIN_REC2020 || colorspace != IOP_CS_RGB
       || module->params_size != (mixer ? 160 : 132)) return;
    point_params = item ? item->params : module->default_params;
  }
  const dt_dev_chroma_t chroma = module->dev->chroma;
  const dt_image_t *image = &module->dev->image_storage;
  const uint32_t matrix_correction = dt_image_is_matrix_correction_supported(image);
  float colorin_values[21];
  if(colorin)
  {
    const p859_colorin_data *d = piece->data;
    if(module->params_size != 1044 || d->nrgb || d->nonlinear || !isfinite(d->cmatrix[0][0])
       || (d->type != DT_COLORSPACE_STANDARD_MATRIX && d->type != DT_COLORSPACE_EMBEDDED_MATRIX))
      return;
    memcpy(colorin_values, d->cmatrix, sizeof(d->cmatrix));
    for(int c = 0; c < 4; ++c)
      colorin_values[16+c] = chroma.late_correction ? chroma.D65coeffs[c] / chroma.as_shot[c] : 1.0f;
    colorin_values[20] = d->blue_mapping && matrix_correction;
  }
  const dt_iop_buffer_dsc_t descriptor = piece->pipe->dsc;
  const uint32_t temperature_enabled = descriptor.temperature.enabled;
  const uint32_t late = chroma.late_correction;
  const gboolean fit = piece->pipe->type == DT_DEV_PIXELPIPE_FULL;
  const char *cache = g_getenv("P859_OPPOSED_CACHE");
  const uint32_t reuse = highlights && cache && !strcmp(cache, "reuse");
  unsigned char highlights_params[48];
  if(highlights)
  {
    int mode;
    memcpy(&mode, piece->data, sizeof(mode));
    if(module->params_size != sizeof(highlights_params) || mode != 5 || (reuse && !fit)) return;
    memcpy(highlights_params, piece->data, sizeof(highlights_params));
  }
  if(sigmoid)
  {
    const dt_iop_order_iccprofile_info_t *work = dt_ioppr_get_pipe_work_profile_info(piece->pipe);
    const dt_dev_history_item_t *item = dt_dev_get_history_item(module->dev, module->op);
    if(!work || work->type != DT_COLORSPACE_LIN_REC2020 || module->params_size != 56)
    {
      fprintf(stderr, "P859 unsupported sigmoid working profile or parameter version\n");
      return;
    }
    sigmoid_params = item ? item->params : module->default_params;
  }
  /* v7 exposure.c puts the committed Params followed by deflicker at
     the front of its private data. The effective EV is already adjusted
     for both compensation settings in the original module. */
  unsigned char exposure_data[32];
  if(exposure)
  {
    int deflicker;
    if(module->params_size != 28) return;
    memcpy(exposure_data, piece->data, sizeof(exposure_data));
    memcpy(&deflicker, exposure_data + 28, sizeof(deflicker));
    if(deflicker) return;
  }
  if(colorout)
  {
    int type_and_mode[2];
    memcpy(type_and_mode, piece->data, sizeof(type_and_mode));
    const dt_iop_color_intent_t intent = dt_pipe_is_export(piece->pipe)
        ? piece->pipe->icc_intent : darktable.color_profiles->display_intent;
    if(colorspace != IOP_CS_LAB || type_and_mode[0] != DT_COLORSPACE_LIN_REC2020
       || type_and_mode[1] != DT_PROFILE_NORMAL || intent != DT_INTENT_RELATIVE_COLORIMETRIC)
    {
      fprintf(stderr, "P859 unsupported Color Output working space, profile or intent\n");
      return;
    }
  }
  /* Initial committed fields of dt_iop_rawprepare_data_t in rawprepare.c.
     Copy the fields to avoid aliasing the module's private data type. */
  struct
  {
    int32_t crop[4];
    float sub[4], div[4];
    uint16_t black, white;
    gboolean apply_gainmaps;
  } raw = {0};
  if(rawprepare)
  {
    memcpy(&raw, piece->data, sizeof(raw));
    if(raw.apply_gainmaps || raw.crop[0] < 0 || raw.crop[1] < 0
       || raw.crop[0] + out->width > in->width || raw.crop[1] + out->height > in->height)
    {
      fprintf(stderr, "P859 unsupported rawprepare crop or gain maps\n");
      return;
    }
  }
  const size_t input_bytes = (size_t)in->width * in->height * lanes *
      (rawprepare ? sizeof(uint16_t) : sizeof(float));
  const size_t output_samples = (size_t)out->width * out->height * lanes;
  const size_t output_bytes = output_samples * sizeof(float);
  float *output = dt_alloc_align_float(output_samples);
  if(!output) return;
  const int debug = darktable.unmuted;
  if(highlights)
  {
    /* Warm the code with a distinct clip key for the cold FULL sample. Keep
       all timed calls on the original committed parameters and descriptor. */
    if(fit && !reuse)
    {
      float alternate;
      memcpy(&alternate, highlights_params + 16, sizeof(alternate));
      alternate *= 0.5f;
      memcpy((char *)piece->data + 16, &alternate, sizeof(alternate));
    }
    printf("P859_OPPOSED_WARMUP\n");
    darktable.unmuted = DT_DEBUG_PIPE;
  }
  if(rgbcurve) module->commit_params(module, (dt_iop_params_t *)spatial_params, piece->pipe, piece);
  module->process(module, piece, input, output, in, out);
  if(highlights)
  {
    darktable.unmuted = debug;
    memcpy(piece->data, highlights_params, sizeof(highlights_params));
  }
  piece->pipe->dsc = descriptor;
  module->dev->chroma = chroma;
  const gint64 start = g_get_monotonic_time();
  if(rgbcurve) module->commit_params(module, (dt_iop_params_t *)spatial_params, piece->pipe, piece);
  module->process(module, piece, input, output, in, out);
  const gint64 ns = 1000 * (g_get_monotonic_time() - start);
  float coefficients[4];
  memcpy(coefficients, piece->pipe->dsc.temperature.coeffs, sizeof(coefficients));
  piece->pipe->dsc = descriptor;
  module->dev->chroma = chroma;
  if(highlights)
  {
    /* FULL's timed call must leave a hit, whereas export never publishes
       estimates. Verify using the shipped miss-only "opposed chroma" log. */
    printf("P859_OPPOSED_CHECK\n");
    darktable.unmuted = DT_DEBUG_PIPE;
    float *check = dt_alloc_align_float(output_samples);
    if(check) module->process(module, piece, input, check, in, out);
    dt_free_align(check);
    darktable.unmuted = debug;
    printf("P859_OPPOSED_END\n");
    piece->pipe->dsc = descriptor;
    module->dev->chroma = chroma;
  }

#ifdef P863_GPU_MODULE_PROBE
  p863_gpu_capture(module, piece, input, output, in, out,
                   rawprepare ? sizeof(uint16_t) : lanes * sizeof(float), lanes);
#endif
  const uint32_t filters = rawprepare ? descriptor.filters : piece->filters;
  uint32_t header[] = { out->width, out->height, filters, 0, in->width, in->height };
  memcpy(header + 3, &out->scale, sizeof(out->scale));
  int32_t origins[] = {in->x, in->y, out->x, out->y};
  const int32_t spatial_extent[] = {toneequal ? piece->iwidth : piece->buf_in.width,
                                    toneequal ? piece->iheight : piece->buf_in.height};
  const float spatial_scale = haze ? piece->pipe->iscale : piece->iscale;
  int32_t texture_octaves = 0;
  if(texture) memcpy(&texture_octaves, piece->data, sizeof(texture_octaves));
  FILE *file = g_fopen(fixture, "wb");
  if(file)
  {
    const gboolean wrote = fwrite(header, sizeof(header), 1, file) == 1
        && (rawprepare ? fwrite(&raw, sizeof(raw), 1, file) == 1
                       : sigmoid ? fwrite(sigmoid_params, 56, 1, file) == 1
                       : exposure ? fwrite(exposure_data, sizeof(exposure_data), 1, file) == 1
                       : colorin ? fwrite(colorin_values, sizeof(colorin_values), 1, file) == 1
                       : balance ? fwrite(point_params, 132, 1, file) == 1
                       : mixer ? fwrite(point_params, 160, 1, file) == 1
                         && fwrite(chroma.wb_coeffs, sizeof(chroma.wb_coeffs), 1, file) == 1
                         && fwrite(chroma.D65coeffs, sizeof(chroma.D65coeffs), 1, file) == 1
                         && fwrite(chroma.as_shot, sizeof(chroma.as_shot), 1, file) == 1
                         && fwrite(&late, sizeof(late), 1, file) == 1
                         && fwrite(image->wb_coeffs, sizeof(image->wb_coeffs), 1, file) == 1
                         && fwrite(image->adobe_XYZ_to_CAM, sizeof(image->adobe_XYZ_to_CAM), 1, file) == 1
                         && fwrite(image->d65_color_matrix, sizeof(image->d65_color_matrix), 1, file) == 1
                         && fwrite(&matrix_correction, sizeof(matrix_correction), 1, file) == 1
                       : finalscale ? fwrite(origins, sizeof(origins), 1, file) == 1
                         && fwrite(&in->scale, sizeof(in->scale), 1, file) == 1
                       : highlights ? fwrite(highlights_params, sizeof(highlights_params), 1, file) == 1
                         && fwrite(origins, sizeof(origins), 1, file) == 1
                         && fwrite(descriptor.temperature.coeffs, sizeof(coefficients), 1, file) == 1
                         && fwrite(descriptor.processed_maximum, sizeof(coefficients), 1, file) == 1
                         && fwrite(&temperature_enabled, sizeof(temperature_enabled), 1, file) == 1
                         && fwrite(&late, sizeof(late), 1, file) == 1
                         && fwrite(chroma.D65coeffs, sizeof(chroma.D65coeffs), 1, file) == 1
                         && fwrite(chroma.as_shot, sizeof(chroma.as_shot), 1, file) == 1
                         && fwrite(piece->xtrans, 36, 1, file) == 1
                         && fwrite(&reuse, sizeof(reuse), 1, file) == 1
                       : spatial_size ? fwrite(spatial_extent, sizeof(spatial_extent), 1, file) == 1
                         && fwrite(&spatial_scale, sizeof(spatial_scale), 1, file) == 1
                         && fwrite(&texture_octaves, sizeof(texture_octaves), 1, file) == 1
                         && fwrite(spatial_params, spatial_size, 1, file) == 1
                       : colorout ? TRUE
                       : fwrite(coefficients, sizeof(coefficients), 1, file) == 1
                         && fwrite(piece->xtrans, 36, 1, file) == 1)
        && fwrite(input, input_bytes, 1, file) == 1
        && fwrite(output, output_bytes, 1, file) == 1;
    if(fclose(file) == 0 && wrote)
      printf("P859_CPU_MODULE\t%s\t%d\t%d\t%08x\t%" G_GINT64_FORMAT "\t%d,%d,%d,%d@%a\t%d,%d,%d,%d@%a\n",
             operation, out->width, out->height, header[3], ns,
             in->x, in->y, in->width, in->height, in->scale,
             out->x, out->y, out->width, out->height, out->scale);
  }
  dt_free_align(output);
}
