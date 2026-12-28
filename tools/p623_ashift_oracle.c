/* Offscreen calls into the shipped darktable 5.6.2 ashift plugin. */
#include <winsock2.h>
#include <windows.h>
#include <omp.h>
#include <stdio.h>
#include "common/darktable.h"
#include "control/conf.h"
#include "develop/develop.h"
#include "develop/imageop.h"
#include "gui/gtk.h"
#include "ashift-fit-declarations.h"

#define LOAD(name) \
  __typeof__(((dt_iop_module_t *)0)->name) name = \
    (__typeof__(((dt_iop_module_t *)0)->name))GetProcAddress(plugin, #name); \
  if(!name) { fprintf(stderr, "missing export: %s\n", #name); return 2; }

static void write_bytes(FILE *file, const void *data, size_t size)
{
  if(fwrite(data, 1, size, file) != size) exit(3);
}

typedef int (*simplex_fn)(double (*)(double[], void *), double[], int,
                          double, double, int, void (*)(double[], int), void *);

struct simplex_case {
  FILE *result;
  int dimension;
  double target[4];
  int flat;
};

static double simplex_objective(double point[], void *context)
{
  struct simplex_case *test = context;
  double score = 0.0;
  if(!test->flat)
    for(int i = 0; i < test->dimension; i++)
    {
      const double delta = point[i] - test->target[i];
      score += (i + 1) * delta * delta;
    }
  write_bytes(test->result, point, test->dimension * sizeof(double));
  write_bytes(test->result, &score, sizeof(score));
  return score;
}

static void simplex_constraint(double point[], int n)
{
  for(int i = 0; i < n; i++)
  {
    if(point[i] < 0.0) point[i] = 0.0;
    if(point[i] > 1.0) point[i] = 1.0;
  }
}

static int trace_simplex(HMODULE plugin, const char *rva, const char *destination)
{
  // The Python driver validates the DLL digest before resolving this private symbol.
  const simplex_fn simplex = (simplex_fn)((uintptr_t)plugin + strtoull(rva, NULL, 16));
  const struct {
    int n, maxiter, constrained, flat;
    double start[4], target[4], epsilon, scale;
  } cases[] = {
    { 1, 400, 0, 0, {0.75}, {-0.2}, 1e-3, 1.0 },
    { 2, 400, 0, 0, {-0.5, 0.75}, {0.125, -0.25}, 1e-3, 1.0 },
    { 4, 100, 1, 0, {0.95, 0.2, 0.6, 0.1}, {1.5, -0.5, 0.4, 0.8}, 1e-8, 0.5 },
    { 4, 1, 0, 0, {0.25, 0.5, -0.75, 0.125}, {-0.4, 0.8, 0.4, 0.8}, 1e-8, 1.0 },
    { 4, 100, 0, 1, {0.25, 0.5, -0.75, 0.125}, {0}, 1e-3, 1.0 },
  };
  FILE *result = fopen(destination, "wb");
  if(!result) return 3;
  const uint32_t count = sizeof(cases) / sizeof(cases[0]);
  write_bytes(result, &count, sizeof(count));
  for(uint32_t i = 0; i < count; i++)
  {
    const int32_t dimension = cases[i].n;
    write_bytes(result, &dimension, sizeof(dimension));
    const long count_offset = ftell(result);
    uint32_t evaluations = 0;
    write_bytes(result, &evaluations, sizeof(evaluations));
    const long trace_start = ftell(result);
    double point[4];
    memcpy(point, cases[i].start, sizeof(point));
    struct simplex_case test = { .result = result, .dimension = dimension, .flat = cases[i].flat };
    memcpy(test.target, cases[i].target, sizeof(test.target));
    const int32_t iterations = simplex(simplex_objective, point, dimension, cases[i].epsilon,
                                       cases[i].scale, cases[i].maxiter,
                                       cases[i].constrained ? simplex_constraint : NULL, &test);
    const long trace_end = ftell(result);
    evaluations = (trace_end - trace_start) / ((dimension + 1) * sizeof(double));
    if(fseek(result, count_offset, SEEK_SET) != 0) return 3;
    write_bytes(result, &evaluations, sizeof(evaluations));
    if(fseek(result, trace_end, SEEK_SET) != 0) return 3;
    write_bytes(result, &iterations, sizeof(iterations));
    write_bytes(result, point, dimension * sizeof(double));
  }
  return fclose(result) == 0 ? 0 : 3;
}

// GCC specializes the first and last signatures in the digest-pinned DLL.
typedef gboolean (*detect_fn)(dt_iop_module_t *, dt_iop_ashift_enhance_t);
typedef void (*draw_line_fn)(dt_iop_ashift_line_t *, float, float, float, float,
                            dt_iop_ashift_linetype_t);
typedef void (*fit_fn)(dt_iop_module_t *, dt_iop_ashift_params_t *, dt_iop_ashift_fitaxis_t);
typedef void (*crop_fn)(dt_iop_ashift_gui_data_t *, dt_iop_ashift_params_t *);

_Static_assert(sizeof(dt_iop_ashift_params_t) == 892, "parameter ABI");
_Static_assert(offsetof(dt_iop_ashift_gui_data_t, fitting) == 0x94, "fit ABI");
_Static_assert(offsetof(dt_iop_ashift_gui_data_t, buf_width) == 0x110, "crop ABI");

static void write_lines(FILE *result, const dt_iop_ashift_gui_data_t *state)
{
  const int32_t counts[] = { state->lines_count, state->vertical_count, state->horizontal_count };
  const float weights[] = { state->vertical_weight, state->horizontal_weight };
  write_bytes(result, counts, sizeof(counts));
  write_bytes(result, weights, sizeof(weights));
  for(int i = 0; i < state->lines_count; i++)
  {
    const dt_iop_ashift_line_t *line = &state->lines[i];
    const float metrics[] = { line->length, line->width, line->weight };
    const int32_t type = line->type;
    write_bytes(result, line->p1, sizeof(line->p1));
    write_bytes(result, line->p2, sizeof(line->p2));
    write_bytes(result, metrics, sizeof(metrics));
    write_bytes(result, &type, sizeof(type));
    write_bytes(result, line->L, sizeof(line->L));
  }
}

static float fixture_pixel(const char *name, int x, int y)
{
  if(strcmp(name, "blank") == 0) return 0.25f;
  if(strcmp(name, "horizon") == 0) return (y - x / 9) % 23 < 11 ? 0.125f : 0.875f;
  const int column = (x + (y * (x - 96)) / 1024) / 22;
  const int row = (y - x / 14) / 19;
  if(strcmp(name, "ambiguous") == 0 && x > 37 && x < 151 && y > 26 && y < 109)
    return (x + y * 2) % 19 < 8 ? 0.1875f : 0.8125f;
  return (column + row) % 2 == 0 ? 0.125f : 0.875f;
}

static int trace_fit(HMODULE plugin, char **args)
{
  const uintptr_t base = (uintptr_t)plugin;
  const detect_fn detect = (detect_fn)(base + strtoull(args[0], NULL, 16));
  const draw_line_fn draw = (draw_line_fn)(base + strtoull(args[1], NULL, 16));
  const fit_fn fit = (fit_fn)(base + strtoull(args[2], NULL, 16));
  const crop_fn crop = (crop_fn)(base + strtoull(args[3], NULL, 16));
  const char *name = args[4];
  FILE *result = fopen(args[5], "wb");
  if(!result) return 3;

  enum { WIDTH = 192, HEIGHT = 144 };
  dt_develop_t dev = {0};
  dt_gui_gtk_t gui = {0};
  darktable.develop = &dev;
  darktable.gui = &gui;
  dt_iop_ashift_gui_data_t state = {
    .rotation_range = ROTATION_RANGE_SOFT, .lensshift_v_range = LENSSHIFT_RANGE_SOFT,
    .lensshift_h_range = LENSSHIFT_RANGE_SOFT, .shear_range = SHEAR_RANGE_SOFT,
    .buf_width = WIDTH, .buf_height = HEIGHT, .buf_scale = 1.0f, .cr = 1.0f, .cb = 1.0f,
  };
  dt_iop_module_t module = { .dev = &dev, .gui_data = &state };
  dt_pthread_mutex_init(&module.gui_lock, NULL);
  const dt_iop_ashift_params_t initial = {
    .f_length = 28.0f, .crop_factor = 1.0f, .orthocorr = 100.0f, .aspect = 1.0f,
    .cr = 1.0f, .cb = 1.0f,
  };

  if(strcmp(name, "crop") == 0)
  {
    for(int32_t mode = ASHIFT_CROP_OFF; mode <= ASHIFT_CROP_ASPECT; mode++)
    {
      dt_iop_ashift_params_t params = initial;
      params.rotation = 11.0f;
      params.lensshift_v = -0.34f;
      params.lensshift_h = 0.25f;
      params.shear = 0.08f;
      params.cropmode = mode;
      crop(&state, &params);
      const int32_t final_mode = params.cropmode;
      const float edges[] = { state.cl, state.cr, state.ct, state.cb };
      write_bytes(result, &final_mode, sizeof(final_mode));
      write_bytes(result, edges, sizeof(edges));
    }
  }
  else
  {
    const int guided = strcmp(name, "guided") == 0;
    const int insufficient = strcmp(name, "insufficient") == 0;
    int32_t detected = TRUE;
    if(guided || insufficient)
    {
      state.lines_in_width = WIDTH;
      state.lines_in_height = HEIGHT;
      state.lines_count = guided ? 4 : 1;
      state.vertical_count = guided ? 2 : 1;
      state.horizontal_count = guided ? 2 : 0;
      state.vertical_weight = state.vertical_count;
      state.horizontal_weight = state.horizontal_count;
      state.lines = calloc(state.lines_count, sizeof(*state.lines));
      if(!state.lines) return 4;
      draw(&state.lines[0], 36, 33, 26, 122, ASHIFT_LINE_VERTICAL_SELECTED);
      if(guided)
      {
        draw(&state.lines[1], 144, 26, 166, 120, ASHIFT_LINE_VERTICAL_SELECTED);
        draw(&state.lines[2], 36, 33, 144, 26, ASHIFT_LINE_HORIZONTAL_SELECTED);
        draw(&state.lines[3], 26, 122, 166, 120, ASHIFT_LINE_HORIZONTAL_SELECTED);
      }
    }
    else
    {
      state.buf = dt_alloc_align_float(WIDTH * HEIGHT * 4);
      if(!state.buf) return 4;
      for(int y = 0; y < HEIGHT; y++)
        for(int x = 0; x < WIDTH; x++)
        {
          float *pixel = &state.buf[(y * WIDTH + x) * 4];
          pixel[0] = pixel[1] = pixel[2] = fixture_pixel(name, x, y);
          pixel[3] = 1.0f;
        }
      if(strcmp(name, "architecture") == 0) dev.image_storage.flags = DT_IMAGE_RAW;
      srand(0x623);
      detected = detect(&module, ASHIFT_ENHANCE_NONE);
    }
    write_bytes(result, &detected, sizeof(detected));
    write_lines(result, &state);

    const dt_iop_ashift_fitaxis_t axes[] = {
      ASHIFT_FIT_ROTATION_HORIZONTAL_LINES, ASHIFT_FIT_VERTICALLY,
      ASHIFT_FIT_HORIZONTALLY, ASHIFT_FIT_BOTH, ASHIFT_FIT_BOTH_SHEAR,
    };
    for(size_t i = 0; i < sizeof(axes) / sizeof(axes[0]); i++)
    {
      dt_iop_ashift_params_t params = initial;
      const int32_t axis = axes[i];
      const uint32_t previous_timestamp = dev.timestamp;
      if(detected && state.lines) fit(&module, &params, axes[i]);
      const int32_t accepted = dev.timestamp != previous_timestamp;
      const float corrections[] = { params.rotation, params.lensshift_v, params.lensshift_h, params.shear };
      write_bytes(result, &axis, sizeof(axis));
      write_bytes(result, &accepted, sizeof(accepted));
      write_bytes(result, corrections, sizeof(corrections));
    }
  }
  free(state.lines);
  dt_free_align(state.buf);
  dt_pthread_mutex_destroy(&module.gui_lock);
  return fclose(result) == 0 ? 0 : 3;
}

int main(int argc, char **argv)
{
  const int fitting = argc == 6 && strcmp(argv[2], "simplex") == 0;
  const int structure = argc == 10 && strcmp(argv[2], "fit") == 0;
  if(argc != 7 && !fitting && !structure)
  {
    fprintf(stderr, "usage: ashift-oracle plugin config input output warp-filter workers\n");
    fprintf(stderr, "       ashift-oracle plugin simplex rva output workers\n");
    fprintf(stderr, "       ashift-oracle plugin fit detect-rva draw-rva fit-rva crop-rva case output workers\n");
    return 2;
  }
  HMODULE plugin = LoadLibraryA(argv[1]);
  if(!plugin)
  {
    fprintf(stderr, "LoadLibrary failed: %lu\n", GetLastError());
    return 2;
  }
  darktable.num_openmp_threads = atoi(argv[argc - 1]);
  omp_set_dynamic(0);
  omp_set_num_threads(darktable.num_openmp_threads);
  if(fitting) return trace_simplex(plugin, argv[3], argv[4]);
  if(structure) return trace_fit(plugin, argv + 3);
  LOAD(init_pipe);
  LOAD(cleanup_pipe);
  LOAD(commit_params);
  LOAD(modify_roi_out);
  LOAD(modify_roi_in);
  LOAD(distort_transform);
  LOAD(distort_backtransform);
  LOAD(distort_mask);
  LOAD(process);

  dt_conf_t conf = {0};
  darktable.conf = &conf;
  dt_conf_init(&conf, argv[2], FALSE, NULL);
  dt_conf_set_string("plugins/lighttable/export/pixel_interpolator_warp", argv[5]);

  dt_iop_roi_t full_in = { .width = 81, .height = 63, .scale = 1.0f };
  struct {
    uint32_t params[223];
    dt_iop_roi_t requested;
  } call;
  FILE *input = fopen(argv[3], "rb");
  if(!input || fread(&call, sizeof(call), 1, input) != 1) return 3;
  // Optional portrait fixture, preserving the original request ABI.
  if(fgetc(input) == 1)
  {
    full_in.width = 63;
    full_in.height = 81;
  }
  fclose(input);

  dt_develop_t dev = {0};
  dt_iop_module_t module = { .dev = &dev };
  dt_dev_pixelpipe_t pipe = {0};
  dt_dev_pixelpipe_iop_t piece = {
    .module = &module, .pipe = &pipe, .colors = 4, .enabled = TRUE, .iscale = 1.0f,
    .buf_in = full_in,
  };
  init_pipe(&module, &pipe, &piece);
  commit_params(&module, (dt_iop_params_t *)call.params, &pipe, &piece);
  modify_roi_out(&module, &piece, &piece.buf_out, &full_in);
  if(call.requested.width == 0) call.requested = piece.buf_out;

  dt_iop_roi_t required = call.requested;
  if(piece.enabled) modify_roi_in(&module, &piece, &call.requested, &required);
  if(required.width <= 0 || required.height <= 0 || call.requested.width <= 0
     || call.requested.height <= 0) return 4;

  enum { POINTS = 128 };
  float *forward = dt_alloc_align_float(POINTS * 2);
  float *backward = dt_alloc_align_float(POINTS * 2);
  const size_t input_pixels = (size_t)required.width * required.height;
  const size_t output_pixels = (size_t)call.requested.width * call.requested.height;
  float *rgba_in = dt_alloc_align_float(input_pixels * 4);
  float *rgba_out = dt_alloc_align_float(output_pixels * 4);
  float *mask_in = dt_alloc_align_float(input_pixels);
  float *mask_out = dt_alloc_align_float(output_pixels);
  if(!forward || !backward || !rgba_in || !rgba_out || !mask_in || !mask_out) return 4;
  for(int i = 0; i < POINTS * 2; i++)
    forward[i] = backward[i] = ((i * 157 % 997) - 100) / 16.0f;
  for(size_t i = 0; i < input_pixels * 4; i++)
    rgba_in[i] = ((int)(i * 3299 % 65521) - 18034) / 65536.0f;
  for(size_t i = 0; i < input_pixels; i++)
    mask_in[i] = (i * 11 % 257) / 256.0f;
  memset(rgba_out, 0, output_pixels * 4 * sizeof(float));
  memset(mask_out, 0, output_pixels * sizeof(float));

  if(piece.enabled)
  {
    distort_transform(&module, &piece, forward, POINTS);
    distort_backtransform(&module, &piece, backward, POINTS);
    process(&module, &piece, rgba_in, rgba_out, &required, &call.requested);
    distort_mask(&module, &piece, mask_in, mask_out, &required, &call.requested);
  }

  FILE *result = fopen(argv[4], "wb");
  if(!result) return 3;
  const uint32_t enabled = piece.enabled;
  write_bytes(result, &enabled, sizeof(enabled));
  write_bytes(result, piece.data, 11 * sizeof(float));
  write_bytes(result, &piece.buf_out, sizeof(piece.buf_out));
  write_bytes(result, &required, sizeof(required));
  write_bytes(result, &call.requested, sizeof(call.requested));
  write_bytes(result, forward, POINTS * 2 * sizeof(float));
  write_bytes(result, backward, POINTS * 2 * sizeof(float));
  write_bytes(result, rgba_out, output_pixels * 4 * sizeof(float));
  write_bytes(result, mask_out, output_pixels * sizeof(float));
  if(fclose(result) != 0) return 3;
  cleanup_pipe(&module, &pipe, &piece);
  dt_free_align(forward);
  dt_free_align(backward);
  dt_free_align(rgba_in);
  dt_free_align(rgba_out);
  dt_free_align(mask_in);
  dt_free_align(mask_out);
  return 0;
}
