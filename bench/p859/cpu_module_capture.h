/* Included only in the benchmark copy of darktable's pixelpipe. */
#include "develop/develop.h"
#include "develop/imageop.h"
#include "common/iop_profile.h"
#include <glib/gstdio.h>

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
  const unsigned lanes = (sigmoid || exposure || colorout) ? 4 : 1;
  if(piece->dsc_in.datatype != (rawprepare ? TYPE_UINT16 : TYPE_FLOAT)
     || piece->dsc_in.channels != lanes
     || piece->dsc_out.datatype != TYPE_FLOAT || piece->dsc_out.channels != lanes
     || in->width <= 0 || in->height <= 0 || out->width <= 0 || out->height <= 0
     || in->x || in->y || out->x || out->y
     || (lanes == 1 && !(rawprepare ? piece->pipe->dsc.filters : piece->filters))
     || (rawprepare ? (in->scale != 1.0f || out->scale != 1.0f || piece->iscale != 1.0f)
                    : memcmp(in, out, sizeof(*in)) != 0))
  {
    fprintf(stderr, "P859 %s ROI or format unsupported\n", operation);
    return;
  }
  const void *sigmoid_params = NULL;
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
  const dt_iop_buffer_dsc_t descriptor = piece->pipe->dsc;
  const dt_dev_chroma_t chroma = module->dev->chroma;
  module->process(module, piece, input, output, in, out);
  piece->pipe->dsc = descriptor;
  module->dev->chroma = chroma;
  const gint64 start = g_get_monotonic_time();
  module->process(module, piece, input, output, in, out);
  const gint64 ns = 1000 * (g_get_monotonic_time() - start);
  float coefficients[4];
  memcpy(coefficients, piece->pipe->dsc.temperature.coeffs, sizeof(coefficients));
  piece->pipe->dsc = descriptor;
  module->dev->chroma = chroma;

  const uint32_t filters = rawprepare ? descriptor.filters : piece->filters;
  uint32_t header[] = { out->width, out->height, filters, 0, in->width, in->height };
  memcpy(header + 3, &out->scale, sizeof(out->scale));
  FILE *file = g_fopen(fixture, "wb");
  if(file)
  {
    const gboolean wrote = fwrite(header, sizeof(header), 1, file) == 1
        && (rawprepare ? fwrite(&raw, sizeof(raw), 1, file) == 1
                       : sigmoid ? fwrite(sigmoid_params, 56, 1, file) == 1
                       : exposure ? fwrite(exposure_data, sizeof(exposure_data), 1, file) == 1
                       : colorout ? TRUE
                       : fwrite(coefficients, sizeof(coefficients), 1, file) == 1
                         && fwrite(piece->xtrans, 36, 1, file) == 1)
        && fwrite(input, input_bytes, 1, file) == 1
        && fwrite(output, output_bytes, 1, file) == 1;
    if(fclose(file) == 0 && wrote)
      printf("P859_CPU_MODULE\t%s\t%d\t%d\t%08x\t%" G_GINT64_FORMAT "\n",
             operation, out->width, out->height, header[3], ns);
  }
  dt_free_align(output);
}
