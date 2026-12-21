/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "develop/imageop.h"
#include "develop/masks.h"
#include <omp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

static void write_bytes(FILE *file, const void *buffer, size_t bytes)
{
  if(fwrite(buffer, 1, bytes, file) != bytes) exit(2);
}

static int shift_kinds;
typedef int (*brush_sampler_t)(dt_develop_t *, dt_masks_form_t *, double, int,
                               dt_dev_pixelpipe_t *, float **, int *, float **, int *,
                               float **, int *, int);
static brush_sampler_t brush_sampler;

static gboolean forward(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece, float *xy, size_t count)
{
  for(size_t i = 0; i < count; i++)
  {
    const float x = xy[2 * i], y = xy[2 * i + 1];
    xy[2 * i] = shift_kinds == 1 ? x - 42.25f : y + 17.5f;
    xy[2 * i + 1] = shift_kinds == 1 ? y - 27.125f : 160.0f - x;
  }
  return TRUE;
}

static gboolean backward(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece, float *xy, size_t count)
{
  for(size_t i = 0; i < count; i++)
  {
    const float x = xy[2 * i], y = xy[2 * i + 1];
    xy[2 * i] = shift_kinds == 1 ? x + 42.25f : 160.0f - y;
    xy[2 * i + 1] = shift_kinds == 1 ? y + 27.125f : x - 17.5f;
  }
  return TRUE;
}

static void capture_shapes(FILE *file, int shape, const char *flip_path, gboolean outlines)
{
  const uint32_t image[] = { 323, 277 };
  dt_develop_t dev = { 0 };
  dt_pthread_mutex_init(&dev.history_mutex, NULL);
  dt_iop_module_t module = {
    .dev = &dev, .iop_order = 2, .distort_transform = forward,
    .distort_backtransform = backward, .op = "drawn_fixture"
  };
  dt_dev_pixelpipe_t pipe = { .iwidth = image[0], .iheight = image[1] };
  dev.preview_pipe = &pipe;
  int data = 1;
  dt_dev_pixelpipe_iop_t piece = { .pipe = &pipe, .enabled = 1, .data = &data };
  GList module_node = { .data = &module }, piece_node = { .data = &piece };
  HMODULE flip = LoadLibraryA(flip_path);
  if(!flip) exit(4);
  gboolean (*flip_forward)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, float *, size_t) =
    (void *)GetProcAddress(flip, "distort_transform");
  gboolean (*flip_backward)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, float *, size_t) =
    (void *)GetProcAddress(flip, "distort_backtransform");
  if(!flip_forward || !flip_backward) exit(4);
  dt_image_orientation_t orientation = ORIENTATION_FLIP_X | ORIENTATION_SWAP_XY;
  piece.buf_in.width = image[0];
  piece.buf_in.height = image[1];
  dt_masks_point_circle_t circles[] = {
    { .center = { 0.4375f, 0.625f }, .radius = 0.29875f, .border = 0.14375f },
    { .center = { 0.0821f, 0.137f }, .radius = 0.095f, .border = 0.01875f },
    { .center = { 0.931f, 0.751f }, .radius = 0.0775f, .border = 0.2375f },
    { .center = { 0.5f, 0.5f }, .radius = 0.2f, .border = 0.0f },
    { .center = { 0.36f, 0.19f }, .radius = 0.0002f, .border = 0.003125f }
  };
  dt_masks_point_ellipse_t ellipses[] = {
    { .center = { 0.4375f, 0.625f }, .radius = { 0.29875f, 0.111f }, .rotation = 33.37f, .border = 0.14375f },
    { .center = { 0.0821f, 0.137f }, .radius = { 0.075f, 0.121f }, .rotation = -14.11f,
      .border = 0.54875f, .flags = DT_MASKS_ELLIPSE_PROPORTIONAL },
    { .center = { 0.931f, 0.751f }, .radius = { 0.0775f, 0.2771f }, .rotation = 112.3f, .border = 0.0375f },
    { .center = { 0.5f, 0.5f }, .radius = { 0.23f, 0.2f }, .rotation = 0.0f, .border = 0.0f },
    { .center = { 0.36f, 0.19f }, .radius = { 0.0002f, 0.0004f }, .rotation = 72.4f, .border = 0.003125f }
  };
  dt_masks_point_gradient_t gradients[] = {
    { .anchor = { 0.4375f, 0.625f }, .rotation = 0.0f, .compression = 0.133f,
      .state = DT_MASKS_GRADIENT_STATE_LINEAR },
    { .anchor = { 0.0821f, 0.137f }, .rotation = -14.11f, .compression = 0.165f,
      .curvature = 0.54875f, .state = DT_MASKS_GRADIENT_STATE_SIGMOIDAL },
    { .anchor = { 0.931f, 0.751f }, .rotation = 112.3f, .compression = 0.07f,
      .curvature = -0.5275f, .state = DT_MASKS_GRADIENT_STATE_LINEAR },
    { .anchor = { 0.5f, 0.5f }, .rotation = 90.0f, .compression = 0.0f,
      .state = DT_MASKS_GRADIENT_STATE_SIGMOIDAL },
    { .anchor = { 0.36f, 0.19f }, .rotation = 72.4f, .compression = 0.013125f,
      .curvature = 0.98f, .state = DT_MASKS_GRADIENT_STATE_SIGMOIDAL }
  };
  dt_masks_point_path_t paths[2][4] = {
    {
      { { 0.13f, 0.18f }, { 0.12f, 0.28f }, { 0.32f, 0.04f }, { 0.021f, 0.034f }, DT_MASKS_POINT_STATE_USER },
      { { 0.76f, 0.15f }, { 0.60f, 0.07f }, { 0.86f, 0.34f }, { 0.09f, 0.055f }, DT_MASKS_POINT_STATE_USER },
      { { 0.69f, 0.75f }, { 0.82f, 0.70f }, { 0.59f, 0.82f }, { 0.052f, 0.081f }, DT_MASKS_POINT_STATE_USER },
      { { 0.24f, 0.66f }, { 0.36f, 0.78f }, { 0.15f, 0.48f }, { 0.017f, 0.03f }, DT_MASKS_POINT_STATE_USER },
    },
    {
      { { 0.06f, 0.52f }, { 0.07f, 0.63f }, { 0.06f, 0.41f }, { 0.016f, 0.05f }, DT_MASKS_POINT_STATE_USER },
      { { 0.48f, 0.84f }, { 0.38f, 0.84f }, { 0.57f, 0.73f }, { 0.034f, 0.048f }, DT_MASKS_POINT_STATE_USER },
      { { 0.43f, 0.34f }, { 0.37f, 0.48f }, { 0.63f, 0.34f }, { 0.072f, 0.025f }, DT_MASKS_POINT_STATE_USER },
      { { 0.75f, 0.17f }, { 0.68f, 0.26f }, { 0.54f, 0.09f }, { 0.04f, 0.03f }, DT_MASKS_POINT_STATE_USER },
    },
  };
  dt_masks_point_brush_t brushes[2][4] = {
    {
      { { 0.13f, 0.18f }, { 0.08f, 0.21f }, { 0.32f, 0.08f }, { 0.021f, 0.034f }, 0.7f, 0.26f, DT_MASKS_POINT_STATE_USER },
      { { 0.43f, 0.31f }, { 0.33f, 0.33f }, { 0.52f, 0.30f }, { 0.11f, 0.055f }, 1.0f, 0.84f, DT_MASKS_POINT_STATE_USER },
      { { 0.58f, 0.66f }, { 0.48f, 0.56f }, { 0.63f, 0.71f }, { 0.063f, 0.09f }, 0.5f, 0.58f, DT_MASKS_POINT_STATE_USER },
      { { 0.81f, 0.85f }, { 0.79f, 0.69f }, { 0.89f, 0.87f }, { 0.02f, 0.08f }, 0.8f, 0.91f, DT_MASKS_POINT_STATE_USER },
    },
    {
      { { 0.06f, 0.08f }, { 0.05f, 0.07f }, { 0.13f, 0.11f }, { 0.04f, 0.05f }, 0.2f, 0.25f, DT_MASKS_POINT_STATE_USER },
      { { 0.31f, 0.24f }, { 0.27f, 0.22f }, { 0.32f, 0.31f }, { 0.08f, 0.043f }, 0.6f, 0.3f, DT_MASKS_POINT_STATE_USER },
      { { 0.27f, 0.45f }, { 0.27f, 0.35f }, { 0.21f, 0.42f }, { 0.09f, 0.13f }, 0.9f, 0.56f, DT_MASKS_POINT_STATE_USER },
      { { 0.10f, 0.25f }, { 0.17f, 0.32f }, { 0.06f, 0.22f }, { 0.02f, 0.017f }, 1.0f, 0.95f, DT_MASKS_POINT_STATE_USER },
    },
  };
  const dt_masks_type_t types[] = {
    DT_MASKS_CIRCLE, DT_MASKS_ELLIPSE, DT_MASKS_GRADIENT, DT_MASKS_PATH, DT_MASKS_BRUSH
  };
  const dt_masks_functions_t *functions[] = {
    &dt_masks_functions_circle, &dt_masks_functions_ellipse, &dt_masks_functions_gradient,
    &dt_masks_functions_path, &dt_masks_functions_brush
  };
  GList nodes[4] = { 0 };
  dt_masks_form_t form = { .type = types[shape], .points = nodes, .functions = functions[shape] };
  const dt_iop_roi_t rois[] = {
    { .x = -37, .y = -31, .width = 212, .height = 190, .scale = 1.0f },
    { .x = -19, .y = -16, .width = 201, .height = 145, .scale = 0.5f },
    { .x = 18, .y = 23, .width = 211, .height = 173, .scale = 0.77f },
    { .x = 39, .y = 77, .width = 381, .height = 337, .scale = 1.47f },
    { .x = 555, .y = 440, .width = 29, .height = 14, .scale = 1.23f },
    { .x = -99, .y = -79, .width = 162, .height = 244, .scale = 0.125f },
    { .x = 30, .y = -43, .width = 281, .height = 243, .scale = 1.73f }
  };

  const unsigned shape_counts[] = {
    G_N_ELEMENTS(circles), G_N_ELEMENTS(ellipses), G_N_ELEMENTS(gradients),
    G_N_ELEMENTS(paths), G_N_ELEMENTS(brushes)
  };
  const char *const magic[] = { "LXD1", "LXE1", "LXT1", "LXP1", "LXB1" };
  const uint32_t meta[] = { shape_counts[shape], outlines ? 0 : G_N_ELEMENTS(rois), 4 };
  write_bytes(file, outlines ? (shape == 3 ? "LXPO" : brush_sampler ? "LXBP" : "LXBO") : magic[shape], 4);
  write_bytes(file, image, sizeof(image));
  write_bytes(file, meta, sizeof(meta));
  size_t full_samples = 0, roi_samples = 0;
  for(shift_kinds = 0; shift_kinds < meta[2]; ++shift_kinds)
  {
    pipe.iop = shift_kinds ? &module_node : NULL;
    pipe.nodes = shift_kinds ? &piece_node : NULL;
    if(shift_kinds == 3)
    {
      module.distort_transform = flip_forward;
      module.distort_backtransform = flip_backward;
      piece.data = &orientation;
    }
    for(unsigned c = 0; c < meta[0]; ++c)
    {
      if(shape >= 3)
      {
        const uint32_t count = G_N_ELEMENTS(nodes);
        const uint32_t stride = shape == 3 ? sizeof(paths[c][0]) : sizeof(brushes[c][0]);
        write_bytes(file, &count, sizeof(count));
        for(unsigned i = 0; i < count; ++i)
        {
          nodes[i] = (GList){
            .data = shape == 3 ? (void *)&paths[c][i] : (void *)&brushes[c][i],
            .prev = i ? nodes + i - 1 : NULL,
            .next = i + 1 < count ? nodes + i + 1 : NULL
          };
          write_bytes(file, nodes[i].data, stride);
        }
      }
      else if(shape == 2)
      {
        nodes[0].data = &gradients[c];
        const float inputs[] = {
          gradients[c].anchor[0], gradients[c].anchor[1], gradients[c].rotation,
          gradients[c].compression, gradients[c].curvature
        };
        const uint32_t sigmoid = gradients[c].state == DT_MASKS_GRADIENT_STATE_SIGMOIDAL;
        write_bytes(file, inputs, sizeof(inputs));
        write_bytes(file, &sigmoid, sizeof(sigmoid));
      }
      else if(shape == 1)
      {
        nodes[0].data = &ellipses[c];
        const float inputs[] = {
          ellipses[c].center[0], ellipses[c].center[1], ellipses[c].radius[0],
          ellipses[c].radius[1], ellipses[c].rotation, ellipses[c].border
        };
        const uint32_t proportional = !!(ellipses[c].flags & DT_MASKS_ELLIPSE_PROPORTIONAL);
        write_bytes(file, inputs, sizeof(inputs));
        write_bytes(file, &proportional, sizeof(proportional));
      }
      else
      {
        nodes[0].data = &circles[c];
        write_bytes(file, &circles[c].center, 2 * sizeof(float));
        write_bytes(file, &circles[c].radius, sizeof(float));
        write_bytes(file, &circles[c].border, sizeof(float));
      }
      if(outlines)
      {
        float *points = NULL, *border = NULL, *payload = NULL;
        int points_count = 0, border_count = 0, payload_count = 0;
        if(brush_sampler)
        {
          if(!brush_sampler(&dev, &form, module.iop_order, DT_DEV_TRANSFORM_DIR_BACK_INCL,
                            &pipe, &points, &points_count, &border, &border_count,
                            &payload, &payload_count, FALSE)) exit(3);
          if(!payload || payload_count < border_count) exit(3);
        }
        else if(!form.functions->get_points_border(&dev, &form, &points, &points_count,
                                              &border, &border_count, FALSE, &module)) exit(3);
        if(shape == 3)
          for(unsigned i = 0; i < G_N_ELEMENTS(nodes); ++i)
          {
            // path.c copies these two unwritten companion words from
            // border_init. They are not coordinates or skip indices.
            border[6 * i + 3] = border[6 * i + 5] = 0.0f;
          }
        const int counts[] = { points_count, border_count };
        write_bytes(file, counts, sizeof(counts));
        if(points_count) write_bytes(file, points, (size_t)points_count * 2 * sizeof(float));
        if(border_count) write_bytes(file, border, (size_t)border_count * 2 * sizeof(float));
        if(payload) write_bytes(file, payload, (size_t)border_count * 2 * sizeof(float));
        full_samples += points_count;
        roi_samples += border_count;
        dt_free_align(points);
        dt_free_align(border);
        if(payload) dt_free_align(payload);
        continue;
      }
      int bounds[4];
      float *full = NULL;
      if(!dt_masks_get_mask(&module, &piece, &form, &full, bounds + 2, bounds + 3, bounds, bounds + 1)) exit(3);
      write_bytes(file, bounds, sizeof(bounds));
      const size_t full_count = (size_t)bounds[2] * bounds[3];
      write_bytes(file, full, full_count * sizeof(float));
      full_samples += full_count;
      dt_free_align(full);
      for(unsigned r = 0; r < G_N_ELEMENTS(rois); ++r)
      {
        const dt_iop_roi_t *roi = &rois[r];
        const size_t count = (size_t)roi->width * roi->height;
        float *plane = dt_alloc_align_float(count);
        if(!plane) exit(3);
        for(size_t i = 0; i < count; ++i) plane[i] = shape >= 3 ? 0.0f : -1.0f;
        if(!dt_masks_get_mask_roi(&module, &piece, &form, roi, plane)) exit(3);
        const int sizes[] = { roi->x, roi->y, roi->width, roi->height };
        write_bytes(file, sizes, sizeof(sizes));
        write_bytes(file, &roi->scale, sizeof(float));
        write_bytes(file, plane, count * sizeof(float));
        roi_samples += count;
        dt_free_align(plane);
      }
    }
  }
  if(outlines)
    printf("Drawn shape %d: %u outline cases, %zu center/control pairs, %zu border pairs\n",
           shape, shape_counts[shape] * meta[2], full_samples, roi_samples);
  else
  printf("Drawn shape %d: %u full cases, %zu samples; %u ROI cases, %zu samples\n",
         shape, meta[0] * meta[2], full_samples, meta[0] * meta[1] * meta[2], roi_samples);
  dt_pthread_mutex_destroy(&dev.history_mutex);
  FreeLibrary(flip);
}

static int fixture_plane(const dt_iop_module_t *module, const dt_dev_pixelpipe_iop_t *piece,
                         dt_masks_form_t *form, const dt_iop_roi_t *roi, float *output)
{
  if(!form->points) return 0;
  memcpy(output, form->points->data, (size_t)roi->width * roi->height * sizeof(float));
  return 1;
}

static void capture_groups(FILE *file)
{
  const dt_iop_roi_t roi = { .x = -5, .y = 2, .width = 129, .height = 257, .scale = 0.5f };
  const size_t count = (size_t)roi.width * roi.height;
  const uint32_t dims[] = { roi.width, roi.height, 6 * 6 * 4 + 2 };
  write_bytes(file, "LXG1", 4);
  write_bytes(file, dims, sizeof(dims));

  float *a = dt_alloc_align_float(count);
  float *b = dt_alloc_align_float(count);
  float *output = dt_alloc_align_float(count);
  if(!a || !b || !output) exit(2);
  for(size_t i = 0; i < count; ++i)
  {
    a[i] = (i * 11 % 277) * (1.0f / 276);
    b[i] = ((i + 2) * 23 % 191) * (1.0f / 190);
  }
  write_bytes(file, a, count * sizeof(float));
  write_bytes(file, b, count * sizeof(float));

  const dt_masks_functions_t fixture = { .get_mask_roi = fixture_plane };
  GList a_point = { .data = a }, b_point = { .data = b };
  dt_masks_form_t forms[] = {
    { .formid = 1, .functions = &fixture, .points = &a_point },
    { .formid = 2, .functions = &fixture, .points = &b_point },
    { .formid = 3, .functions = &fixture }
  };
  GList form_nodes[] = { { .data = forms }, { .data = forms + 1 }, { .data = forms + 2 } };
  dt_dev_pixelpipe_t pipe = { .forms = form_nodes };
  dt_dev_pixelpipe_iop_t piece = { .pipe = &pipe };
  dt_iop_module_t module = { .op = "drawn_fixture" };
  form_nodes[0].next = form_nodes + 1;
  form_nodes[1].next = form_nodes + 2;
  dt_masks_point_group_t children[] = {
    { .formid = 4, .state = DT_MASKS_STATE_SUM },
    { .formid = 1, .opacity = 0.749f },
    { .formid = 3, .state = DT_MASKS_STATE_INTERSECTION },
    { .formid = 2, .opacity = 0.612f }
  };
  GList points[4];
  for(unsigned i = 0; i < G_N_ELEMENTS(points); ++i)
    points[i] = (GList){ .data = children + i, .next = i < 3 ? points + i + 1 : NULL };
  dt_masks_form_t group = { .type = DT_MASKS_GROUP, .functions = &dt_masks_functions_group, .points = points };
  const unsigned state[] = {
    DT_MASKS_STATE_NONE, DT_MASKS_STATE_UNION, DT_MASKS_STATE_INTERSECTION,
    DT_MASKS_STATE_DIFFERENCE, DT_MASKS_STATE_EXCLUSION, DT_MASKS_STATE_SUM
  };
  for(unsigned c = 0; c < dims[2]; ++c)
  {
    int first = state[(c / 24) % 6] | ((c & 1) ? DT_MASKS_STATE_INVERSE : 0);
    int second = state[(c / 4) % 6] | ((c & 2) ? DT_MASKS_STATE_INVERSE : 0);
    if(c == dims[2] - 2) second |= DT_MASKS_STATE_SUM | DT_MASKS_STATE_INTERSECTION;
    const unsigned missing = c == dims[2] - 1;
    children[1].formid = missing ? 4 : 1;
    children[1].state = first;
    children[3].formid = missing ? 3 : 2;
    children[3].state = second;
    for(size_t i = 0; i < count; ++i) output[i] = (i % 4) * 0.125f;
    const uint32_t status = dt_masks_get_mask_roi(&module, &piece, &group, &roi, output);
    const uint32_t record[] = { first, second, missing, status };
    write_bytes(file, record, sizeof(record));
    write_bytes(file, &children[1].opacity, sizeof(float));
    write_bytes(file, &children[3].opacity, sizeof(float));
    write_bytes(file, output, count * sizeof(float));
  }
  dt_free_align(a);
  dt_free_align(b);
  dt_free_align(output);
}

typedef struct fixture_full_t
{
  int bounds[4];
  float *weights;
} fixture_full_t;

static int fixture_full_plane(const dt_iop_module_t *module, const dt_dev_pixelpipe_iop_t *piece,
                              dt_masks_form_t *form, float **output,
                              int *width, int *height, int *x, int *y)
{
  fixture_full_t *src = form->points->data;
  *x = src->bounds[0];
  *y = src->bounds[1];
  *width = src->bounds[2];
  *height = src->bounds[3];
  const size_t count = (size_t)*width * *height;
  *output = dt_alloc_align_float(count);
  if(!*output) return 0;
  memcpy(*output, src->weights, count * sizeof(float));
  return 1;
}

static void capture_full_groups(FILE *file)
{
  const uint32_t meta[] = { 341, 281, 36 };
  const unsigned ops[] = {
    DT_MASKS_STATE_NONE, DT_MASKS_STATE_UNION, DT_MASKS_STATE_INTERSECTION,
    DT_MASKS_STATE_DIFFERENCE, DT_MASKS_STATE_EXCLUSION, DT_MASKS_STATE_SUM
  };
  fixture_full_t a = { .bounds = { -17, 13, 142, 148 } };
  fixture_full_t b = { .bounds = { 64, -19, 202, 147 } };
  const size_t a_count = (size_t)a.bounds[2] * a.bounds[3];
  const size_t b_count = (size_t)b.bounds[2] * b.bounds[3];
  a.weights = dt_alloc_align_float(a_count);
  b.weights = dt_alloc_align_float(b_count);
  if(!a.weights || !b.weights) exit(2);
  for(size_t i = 0; i < a_count; ++i) a.weights[i] = (i * 11 % 277) * (1.0f / 276);
  for(size_t i = 0; i < b_count; ++i) b.weights[i] = ((i + 2) * 23 % 191) * (1.0f / 190);
  write_bytes(file, "LXF1", 4);
  write_bytes(file, meta, sizeof(meta));
  write_bytes(file, a.bounds, sizeof(a.bounds));
  write_bytes(file, a.weights, a_count * sizeof(float));
  write_bytes(file, b.bounds, sizeof(b.bounds));
  write_bytes(file, b.weights, b_count * sizeof(float));

  GList a_points = { .data = &a }, b_points = { .data = &b };
  const dt_masks_functions_t fixture = { .get_mask = fixture_full_plane };
  dt_masks_form_t a_form = { .formid = 1, .functions = &fixture, .points = &a_points };
  dt_masks_form_t b_form = { .formid = 2, .functions = &fixture, .points = &b_points };
  GList b_node = { .data = &b_form }, a_node = { .data = &a_form, .next = &b_node };
  dt_dev_pixelpipe_t pipe = { .forms = &a_node };
  dt_dev_pixelpipe_iop_t piece = { .pipe = &pipe, .iwidth = meta[0], .iheight = meta[1] };
  dt_iop_module_t module = { .op = "drawn_fixture" };
  dt_masks_point_group_t first = { .formid = 1, .opacity = 0.733f };
  dt_masks_point_group_t second = { .formid = 2, .opacity = 0.631f };
  GList second_point = { .data = &second }, first_point = { .data = &first, .next = &second_point };
  dt_masks_form_t group = {
    .type = DT_MASKS_GROUP, .functions = &dt_masks_functions_group, .points = &first_point
  };
  for(unsigned test = 0; test < meta[2]; ++test)
  {
    first.state = (test & 1) ? DT_MASKS_STATE_INVERSE : 0;
    second.state = ops[(test / 4) % G_N_ELEMENTS(ops)] | ((test & 2) ? DT_MASKS_STATE_INVERSE : 0);
    first.formid = test < 24 ? 1 : 2;
    second.formid = test < 24 ? 2 : 1;
    if(test >= 32) second.state |= DT_MASKS_STATE_SUM | DT_MASKS_STATE_INTERSECTION;
    const uint32_t state[] = { first.formid, second.formid, first.state, second.state };
    write_bytes(file, state, sizeof(state));
    write_bytes(file, &first.opacity, sizeof(float));
    write_bytes(file, &second.opacity, sizeof(float));
    float *output = NULL;
    int bounds[4];
    if(!dt_masks_get_mask(&module, &piece, &group, &output, bounds + 2, bounds + 3, bounds, bounds + 1)) exit(3);
    write_bytes(file, bounds, sizeof(bounds));
    write_bytes(file, output, (size_t)bounds[2] * bounds[3] * sizeof(float));
    dt_free_align(output);
  }
  dt_free_align(a.weights);
  dt_free_align(b.weights);
}

static int compare_time(const void *a, const void *b)
{
  const double left = *(const double *)a, right = *(const double *)b;
  return (left > right) - (left < right);
}

static void bench_circle(void)
{
  const dt_iop_roi_t roi = { .width = 2048, .height = 1536, .scale = 1.0f };
  dt_develop_t dev = { 0 };
  dt_pthread_mutex_init(&dev.history_mutex, NULL);
  dt_iop_module_t module = { .dev = &dev, .iop_order = 2, .op = "drawn_fixture" };
  dt_dev_pixelpipe_t pipe = { .iwidth = roi.width, .iheight = roi.height };
  dt_dev_pixelpipe_iop_t piece = { .pipe = &pipe };
  dt_masks_point_circle_t circle = {
    .center = { 0.4375f, 0.625f }, .radius = 0.39f, .border = 0.08f
  };
  GList point = { .data = &circle };
  dt_masks_form_t form = {
    .type = DT_MASKS_CIRCLE, .points = &point, .functions = &dt_masks_functions_circle
  };
  float *output = dt_alloc_align_float((size_t)roi.width * roi.height);
  if(!output) exit(2);
  LARGE_INTEGER frequency;
  QueryPerformanceFrequency(&frequency);
  double times[21];
  for(int i = -5; i < (int)G_N_ELEMENTS(times); ++i)
  {
    LARGE_INTEGER start, end;
    QueryPerformanceCounter(&start);
    if(!dt_masks_get_mask_roi(&module, &piece, &form, &roi, output)) exit(3);
    QueryPerformanceCounter(&end);
    if(i >= 0) times[i] = 1000.0 * (double)(end.QuadPart - start.QuadPart) / frequency.QuadPart;
  }
  qsort(times, G_N_ELEMENTS(times), sizeof(times[0]), compare_time);
  printf("darktable circle ROI %d worker(s): %.3f ms\n",
         darktable.num_openmp_threads, times[G_N_ELEMENTS(times) / 2]);
  dt_free_align(output);
  dt_pthread_mutex_destroy(&dev.history_mutex);
}

int main(int argc, char **argv)
{
  if(argc < 4 || argc > 6) return 2;
  const int workers = atoi(argv[1]);
  if(workers != 1 && workers != 8) return 2;
  omp_set_dynamic(0);
  omp_set_num_threads(workers);
  darktable.num_openmp_threads = workers;
  if(!strcmp(argv[3], "bench-circle"))
  {
    bench_circle();
    return 0;
  }
  FILE *file = fopen(argv[2], "wb");
  if(!file) return 2;
  if(argc == 5 && !strcmp(argv[3], "circle")) capture_shapes(file, 0, argv[4], FALSE);
  else if(argc == 5 && !strcmp(argv[3], "ellipse")) capture_shapes(file, 1, argv[4], FALSE);
  else if(argc == 5 && !strcmp(argv[3], "gradient")) capture_shapes(file, 2, argv[4], FALSE);
  else if(argc == 5 && !strcmp(argv[3], "path")) capture_shapes(file, 3, argv[4], FALSE);
  else if(argc == 5 && !strcmp(argv[3], "brush")) capture_shapes(file, 4, argv[4], FALSE);
  else if(argc == 5 && !strcmp(argv[3], "path-outline")) capture_shapes(file, 3, argv[4], TRUE);
  else if(argc == 5 && !strcmp(argv[3], "brush-outline")) capture_shapes(file, 4, argv[4], TRUE);
  else if(argc == 6 && !strcmp(argv[3], "brush-payload"))
  {
    HMODULE dt = GetModuleHandleA("libdarktable.dll");
    // Use the RVA of _brush_get_pts_border from this exact DLL's symbol table.
    const uintptr_t rva = strtoull(argv[5], NULL, 0);
    if(!dt || !rva) return 4;
    brush_sampler = (brush_sampler_t)((uintptr_t)dt + rva);
    capture_shapes(file, 4, argv[4], TRUE);
  }
  else if(!strcmp(argv[3], "group")) capture_groups(file);
  else if(!strcmp(argv[3], "group-full")) capture_full_groups(file);
  else return 2;
  return fclose(file) ? 2 : 0;
}
