/* Included in the benchmark-only shadow of darktable's pixelpipe TU. */
#include "common/opencl.h"
#include "common/iop_profile.h"
#include "develop/develop.h"
#include "develop/imageop.h"

static void p863_gpu_capture(dt_iop_module_t *module, dt_dev_pixelpipe_iop_t *piece,
                            const void *input, const float *reference,
                            const dt_iop_roi_t *in, const dt_iop_roi_t *out,
                            const size_t input_bpp, const unsigned channels)
{
  const char *value = g_getenv("P863_GPU_REPEATS");
  if(!value) return;
  const guint64 repeats = g_ascii_strtoull(value, NULL, 10);
  if(!repeats || repeats > 4000 || !module->process_cl || !piece->process_cl_ready) return;
  // These calls do not consume the previous call's image. Pass identical ROI,
  // input data and descriptor on each invocation, including the warmup.
  const int old_device = piece->pipe->devid;
  const gboolean old_enabled = darktable.opencl->enabled;
  const gboolean old_pipe_enabled = piece->pipe->opencl_enabled;
  const dt_iop_buffer_dsc_t descriptor = piece->pipe->dsc;
  const dt_dev_chroma_t chroma = module->dev->chroma;
  darktable.opencl->enabled = TRUE;
  const int device = dt_opencl_lock_device(piece->pipe->type);
  if(device <= DT_DEVICE_CPU) goto restore;
  printf("P863_ADAPTER\t%s\n", darktable.opencl->dev[device].cname);
  piece->pipe->opencl_enabled = TRUE;
  piece->pipe->devid = device;
  dt_opencl_events_reset(device);
  // A pipe on the CPU never claims a device, so darktable has not set the
  // memory its image allocator may use.
  dt_opencl_check_tuning(device);
  const char *step = "image allocation";
  const size_t output_bpp = channels * sizeof(float);
  cl_mem src = dt_opencl_copy_host_to_image(device, (void *)input, in->width, in->height, input_bpp);
  cl_mem dst = dt_opencl_alloc_device(device, out->width, out->height, output_bpp);
  float *actual = NULL;
  if(!src || !dst) goto release;
  step = "warmup call";
  /* Opposed keeps its colour offset under the clip value. Warm with another
     one, or the timed call would skip half of the module. */
  float clip = 0.0f;
  const gboolean highlights = !strcmp(module->op, "highlights");
  if(highlights)
  {
    memcpy(&clip, (char *)piece->data + 16, sizeof(clip));
    const float other = clip * 0.5f;
    memcpy((char *)piece->data + 16, &other, sizeof(other));
  }
  const cl_int warm = module->process_cl(module, piece, src, dst, in, out);
  if(highlights) memcpy((char *)piece->data + 16, &clip, sizeof(clip));
  if(warm != CL_SUCCESS || !dt_opencl_finish(device)) goto release;

  step = "timed calls";
  const gint64 start = g_get_monotonic_time();
  for(guint64 i = 0; i < repeats; ++i)
  {
    piece->pipe->dsc = descriptor;
    module->dev->chroma = chroma;
    if(module->process_cl(module, piece, src, dst, in, out) != CL_SUCCESS) goto release;
  }
  if(!dt_opencl_finish(device)) goto release;
  const gint64 ns = 1000 * (g_get_monotonic_time() - start);
  step = "output check";
  const size_t pixels = (size_t)out->width * out->height;
  actual = dt_alloc_align_float(pixels * channels);
  if(!actual || dt_opencl_copy_image_to_host(device, actual, dst,
                                              out->width, out->height, output_bpp) != CL_SUCCESS)
    goto release;
  const char *proof_path = g_getenv("P873_GPU_OUTPUT");
  if(proof_path)
  {
    // P8-73 compares the two device outputs directly, outside either clock.
    if(!g_file_set_contents(proof_path, (const char *)actual, pixels * output_bpp, NULL))
      goto release;
    if(g_getenv("P873_GPU_TIMING"))
      printf("P873_OPENCL_TIMED\t%s\t%" G_GINT64_FORMAT "\n", module->op, ns);
    printf("P873_OPENCL_OUTPUT\t%s\n", module->op);
    step = NULL;
    goto release;
  }
  double max_error = 0.0;
  guint64 over = 0;
  const dt_iop_order_iccprofile_info_t *work = strcmp(module->op, "colorin") ? NULL :
      dt_ioppr_get_pipe_work_profile_info(piece->pipe);
  if(!strcmp(module->op, "colorin") && (!work || work->type != DT_COLORSPACE_LIN_REC2020))
    goto release;
  for(size_t i = 0; i < pixels; ++i)
  {
    dt_aligned_pixel_t actual_linear, reference_linear;
    if(work)
    {
      dt_aligned_pixel_t lab_a, lab_b, xyz_a, xyz_b;
      memcpy(lab_a, actual + 4 * i, sizeof(lab_a));
      memcpy(lab_b, reference + 4 * i, sizeof(lab_b));
      dt_Lab_to_XYZ(lab_a, xyz_a);
      dt_Lab_to_XYZ(lab_b, xyz_b);
      for(int c = 0; c < 3; ++c)
      {
        actual_linear[c] = work->matrix_out[c][0] * xyz_a[0]
                         + work->matrix_out[c][1] * xyz_a[1] + work->matrix_out[c][2] * xyz_a[2];
        reference_linear[c] = work->matrix_out[c][0] * xyz_b[0]
                            + work->matrix_out[c][1] * xyz_b[1] + work->matrix_out[c][2] * xyz_b[2];
      }
    }
    for(unsigned c = 0; c < (channels == 4 ? 3 : channels); ++c)
    {
      const size_t k = i * channels + c;
      const float a = work ? actual_linear[c] : actual[k];
      const float b = work ? reference_linear[c] : reference[k];
      const double error = isfinite(a) && isfinite(b) ? fabs((double)a - b) : INFINITY;
      max_error = MAX(max_error, error);
      over += error > 1e-5;
    }
  }
  printf("P863_DT_GPU\t%s\t%" G_GUINT64_FORMAT "\t%" G_GINT64_FORMAT
         "\t%" G_GUINT64_FORMAT "\t%.9g\n", module->op, repeats, ns, over, max_error);
  step = NULL;
release:
  if(step) fprintf(stderr, "P863 %s stopped at %s\n", module->op, step);
  dt_opencl_finish(device);
  dt_free_align(actual);
  if(dst) dt_opencl_release_mem_object(dst);
  if(src) dt_opencl_release_mem_object(src);
  dt_opencl_unlock_device(device);
restore:
  piece->pipe->dsc = descriptor;
  module->dev->chroma = chroma;
  piece->pipe->devid = old_device;
  piece->pipe->opencl_enabled = old_pipe_enabled;
  darktable.opencl->enabled = old_enabled;
}
