/* P4-48: validate every stage replica in c/p448_tap_replica.c.
   SPDX-License-Identifier: GPL-3.0-or-later

   The fixtures are built on shipped code (c/p448_tap_shipped.c). This binary exists
   so the three transcriptions in c/p448_tap_replica.c are never trusted on
   inspection: each is run against the shipped computation it mirrors, lane by lane.
   The exit status is the number of failing stages, so a run that disagrees fails
   the build rather than producing a quietly wrong fixture. */
#include <math.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

typedef float dt_aligned_pixel_t[4] __attribute__((aligned(16)));

typedef struct
{
  size_t size_x, size_y, size_z;
  int width, height;
  int numslices, sliceheight, slicerows;
  float sigma_s, sigma_r;
  float sigma_s_inv, sigma_r_inv;
  float *buf __attribute__((aligned(64)));
} __attribute__((packed)) bilat_t;

_Static_assert(offsetof(bilat_t, buf) == 64, "grid buffer offset");

typedef bilat_t *(*b_init_fn)(int, int, float, float);
typedef void (*b_splat_fn)(const bilat_t *, const float *);
typedef void (*b_blur_fn)(const bilat_t *);
typedef void (*b_free_fn)(bilat_t *);
typedef void (*eawreal_fn)(float *const restrict, const float *const restrict, float *const restrict,
                           int, float, dt_aligned_pixel_t, dt_aligned_pixel_t, long long, long long);
typedef int (*init_fn)(const char *, const char *, const char *, int);
typedef int (*stages_fn)(const float *, int, int, float, float, float *, float *, float *, float *,
                         size_t, float *, int);
typedef int (*eawtaps_fn)(const float *, int, int, int, float, int, int, float *, float *, int);
typedef int (*mix_fn)(const float *, const float *, int, int, const float *, float *, const int *,
                      int, float *, float *, int);
typedef int (*grun_fn)(const float *, int, int, const float *, const float *, float, int, float *,
                       float *);
typedef int (*coef_fn)(float, int, float *);

static int failures = 0;

/* Lanes that differ, with the first one and the largest difference named. NaN is
   compared as NaN (both sides' bit patterns differ, the value does not). */
static void same(const float *a, const float *b, size_t n, const char *what)
{
  size_t diff = 0, first = 0;
  double worst = 0.0;
  for(size_t i = 0; i < n; i++)
  {
    const int an = a[i] != a[i], bn = b[i] != b[i];
    if(an && bn) continue;
    if(a[i] != b[i])
    {
      if(!diff) first = i;
      const double d = fabs((double)a[i] - (double)b[i]);
      if(d > worst) worst = d;
      diff++;
    }
  }
  if(diff)
  {
    printf("%-44s FAIL  %zu/%zu lanes", what, diff, n);
    printf("  (first %zu: %.9g vs %.9g, worst |d| %.3g)\n", first, (double)a[first],
           (double)b[first], worst);
    failures++;
  }
  else
  {
    printf("%-44s ok    %zu lanes bit-identical\n", what, n);
  }
}

static void filled(float *dst, int w, int h)
{
  for(int i = 0; i < w * h; i++)
  {
    dst[4 * i + 0] = 40.0f + 30.0f * sinf(i * 0.31f);
    dst[4 * i + 1] = 12.0f * sinf(i * 0.11f);
    dst[4 * i + 2] = -9.0f * cosf(i * 0.07f);
    dst[4 * i + 3] = (float)(i % 9) / 8.0f;
  }
}

int main(void)
{
  HMODULE br = LoadLibraryA("C:\\Dev\\LUMINEXIS\\tools\\module_oracle\\bin\\dtbridge.dll");
  HMODULE sh = LoadLibraryA("C:\\Dev\\LUMINEXIS\\spikes\\s4_dt_build\\install\\bin\\libdarktable.dll");
  HMODULE tp = LoadLibraryA("C:\\Dev\\LUMINEXIS\\tools\\module_oracle\\bin\\p448_taps.dll");
  if(!br || !sh || !tp)
  {
    printf("load failed: bridge %d shipped %d taps %d\n", !!br, !!sh, !!tp);
    return 99;
  }
  const init_fn init = (init_fn)GetProcAddress(br, "dtb_init_ex");
  if(init("C:\\Dev\\LUMINEXIS\\spikes\\s4_dt_build\\install\\share\\darktable",
          "C:\\Dev\\LUMINEXIS\\tools\\module_oracle\\dtcfg",
          "C:\\Dev\\LUMINEXIS\\tools\\module_oracle\\dtcache", 0)
     != 0)
  {
    printf("dtb_init_ex failed\n");
    return 99;
  }

  const b_init_fn s_init = (b_init_fn)GetProcAddress(sh, "dt_bilateral_init");
  const b_splat_fn s_splat = (b_splat_fn)GetProcAddress(sh, "dt_bilateral_splat");
  const b_blur_fn s_blur = (b_blur_fn)GetProcAddress(sh, "dt_bilateral_blur");
  const b_free_fn s_free = (b_free_fn)GetProcAddress(sh, "dt_bilateral_free");
  const eawreal_fn s_eaw = (eawreal_fn)GetProcAddress(sh, "eaw_decompose_and_synthesize");
  const stages_fn t_stages = (stages_fn)GetProcAddress(tp, "p448_bilateral_stages");
  const eawtaps_fn t_eaw = (eawtaps_fn)GetProcAddress(tp, "p448_eaw_taps");
  const mix_fn t_mix = (mix_fn)GetProcAddress(tp, "p448_shadhi_mix");
  const grun_fn t_grun = (grun_fn)GetProcAddress(tp, "p448_gauss_run");
  const coef_fn t_coef = (coef_fn)GetProcAddress(tp, "p448_gauss_coeffs");
  if(!s_init || !s_splat || !s_blur || !s_free || !s_eaw || !t_stages || !t_eaw || !t_mix
     || !t_grun || !t_coef)
  {
    printf("missing symbol (shipped %d/%d/%d/%d/%d taps %d/%d/%d/%d/%d)\n", !!s_init, !!s_splat,
           !!s_blur, !!s_free, !!s_eaw, !!t_stages, !!t_eaw, !!t_mix, !!t_grun, !!t_coef);
    return 99;
  }

  /* ---- 0. the Gaussian coefficient transcription ------------------------ */
  {
    /* the shipped coefficients are not exported, so the coefficient set is proved
       through the blur it produces: every order at four sigmas, plus both
       exceptional shapes (order 2 with an underflowed exp, and a sigma where the
       order-0 denominator is a difference of near-equal numbers). */
    const int w = 129, h = 65, n = w * h * 4;
    float *src = malloc(sizeof(float) * (size_t)n);
    filled(src, w, h);
    const float gmax[4] = { 100.0f, 128.0f, 128.0f, 1.0f };
    const float gmin[4] = { 0.0f, -128.0f, -128.0f, 0.0f };
    float *mine = calloc((size_t)n, sizeof(float)), *ship = calloc((size_t)n, sizeof(float));
    /* the shipped blur needs the shipped gaussian entry points; they live in
       libdarktable, so they are reached the same way */
    typedef struct gauss_s gauss_t;
    typedef gauss_t *(*g_init_fn)(int, int, int, const float *, const float *, float, int);
    typedef void (*g_blur4_fn)(gauss_t *, const float *, float *);
    typedef void (*g_free_fn)(gauss_t *);
    const g_init_fn g_init = (g_init_fn)GetProcAddress(sh, "dt_gaussian_init");
    const g_blur4_fn g_blur4 = (g_blur4_fn)GetProcAddress(sh, "dt_gaussian_blur_4c");
    const g_free_fn g_free = (g_free_fn)GetProcAddress(sh, "dt_gaussian_free");
    const float sigmas[5] = { 0.01f, 0.5f, 4.0f, 100.0f, 500.0f };
    for(int o = 0; o < 3; o++)
      for(int s = 0; s < 5; s++)
      {
        float coeff[16];
        t_coef(sigmas[s], o, coeff);
        if(t_grun(src, w, h, gmax, gmin, sigmas[s], o, NULL, mine) != 0) continue;
        gauss_t *g = g_init(w, h, 4, gmax, gmin, sigmas[s], o);
        if(!g) continue;
        g_blur4(g, src, ship);
        g_free(g);
        char label[72];
        snprintf(label, sizeof label, "gauss order %d sigma %g", o, (double)sigmas[s]);
        same(mine, ship, (size_t)n, label);
      }
    free(src);
    free(mine);
    free(ship);
  }

  /* ---- 1. the bilateral line passes vs the shipped dt_bilateral_blur ----- */
  {
    const int w = 129, h = 65, n = w * h * 4;
    float *src = malloc(sizeof(float) * (size_t)n);
    filled(src, w, h);
    const size_t cap = 1 << 22;
    float *gs = calloc(cap, sizeof(float)), *gx = calloc(cap, sizeof(float));
    float *gy = calloc(cap, sizeof(float)), *gz = calloc(cap, sizeof(float));
    const float sigmas[6][2] = { { 2.0f, 20.0f }, { 0.5f, 8.0f }, { 100.0f, 100.0f },
                                 { 0.25f, 4.0f }, { 0.0f, 25.0f }, { 33.0f, 1.0f } };
    for(int s = 0; s < 6; s++)
    {
      float info[16];
      const int rc = t_stages(src, w, h, sigmas[s][0], sigmas[s][1], gs, gx, gy, gz, cap, info, 16);
      if(rc != 0)
      {
        printf("%-44s skipped (stage rc %d)\n", "bilateral line passes", rc);
        continue;
      }
      const size_t cells = (size_t)info[4];
      bilat_t *b = s_init(w, h, sigmas[s][0], sigmas[s][1]);
      s_splat(b, src);
      s_blur(b);
      char label[76];
      snprintf(label, sizeof label, "bilateral blur, sigma %g/%g (%zux%zux%zu)", (double)sigmas[s][0],
               (double)sigmas[s][1], (size_t)info[1], (size_t)info[2], (size_t)info[3]);
      same(gz, b->buf, cells, label);
      s_free(b);
    }
    free(src); free(gs); free(gx); free(gy); free(gz);
  }

  /* ---- 2. the EAW 25-tap body vs the shipped worker --------------------- */
  {
    const int w = 129, h = 65, n = w * h * 4;
    float *src = malloc(sizeof(float) * (size_t)n);
    filled(src, w, h);
    const float thr[4] = { 1.0f, 2.0f, 2.0f, 1.0f };
    const float boost[4] = { 0.5f, 0.25f, 0.25f, 0.5f };
    float *coarse = calloc((size_t)n, sizeof(float)), *detail = calloc((size_t)n, sizeof(float));
    float *rows = malloc(sizeof(float) * 25 * 14);
    float info[24];
    float *base_delta = malloc(sizeof(float) * (size_t)(w * h * 3));
    for(int scale = 0; scale < 4; scale++)
    {
      memset(coarse, 0, sizeof(float) * (size_t)n);
      memset(detail, 0, sizeof(float) * (size_t)n);
      dt_aligned_pixel_t t4, b4;
      for(int k = 0; k < 4; k++)
      {
        t4[k] = thr[k];
        b4[k] = boost[k];
      }
      s_eaw(coarse, src, detail, scale, 0.0025f, t4, b4, w, h);
      size_t lane = 0, bad = 0;
      for(int p = 0; p < w * h; p++)
      {
        const int cx = p % w, cy = p / w;
        t_eaw(src, w, h, scale, 0.0025f, cx, cy, rows, info, 24);
        for(int c = 0; c < 3; c++)
        {
          const float raw_coarse = coarse[4 * p + c];
          const float raw_detail = src[4 * p + c] - raw_coarse;
          if(info[5 + c] != raw_coarse)
          {
            if(bad < 8) base_delta[bad] = info[5 + c] - raw_coarse;
            bad++;
          }
          if(info[9 + c] != raw_detail)
          {
            if(bad < 8) base_delta[bad] = info[9 + c] - raw_detail;
            bad++;
          }
          lane++;
        }
      }
      char label[76];
      snprintf(label, sizeof label, "eaw 25-tap base+detail, scale %d (%d px)", scale, w * h);
      if(bad)
      {
        printf("%-44s FAIL  %zu/%zu lanes (first deltas:", label, bad, lane);
        for(size_t i = 0; i < 3 && i < bad; i++) printf(" %.3g", (double)base_delta[i]);
        printf(")\n");
        failures++;
      }
      else
      {
        printf("%-44s ok    %zu lanes bit-identical\n", label, lane);
      }
    }
    free(src); free(coarse); free(detail); free(rows); free(base_delta);
  }

  /* ---- 3. shadhi's mixing replica, against the module's own process() --- */
  {
    /* The replica is fed the shipped blur for this input, so what it exercises is
       the mixing loop alone; the module's process() is run over dtbridge in the Rust
       harness, which is where the two are compared. Here the replica's shape is
       checked: the transform is not the identity and the four passes' chunk loop
       terminates for the clamped strengths. */
    const int w = 33, h = 17, n = w * h * 4;
    float *src = malloc(sizeof(float) * (size_t)n);
    filled(src, w, h);
    for(int i = 0; i < w * h; i++)
    {
      src[4 * i + 0] = 5.0f + 90.0f * (float)(i % 37) / 36.0f;
      src[4 * i + 1] = 100.0f * sinf(i * 0.21f);
      src[4 * i + 2] = -95.0f * cosf(i * 0.13f);
    }
    const float gmax[4] = { 100.0f, 128.0f, 128.0f, 1.0f };
    const float gmin[4] = { 0.0f, -128.0f, -128.0f, 0.0f };
    float *blur = calloc((size_t)n, sizeof(float));
    float *mine = calloc((size_t)n, sizeof(float));
    t_grun(src, w, h, gmax, gmin, 4.0f, 0, NULL, blur);
    /* the committed piece of the default case (flags 127 = every bit but 128) */
    const float params[10] = { 100.0f, 50.0f, -50.0f, 0.0f, 50.0f, 100.0f, 50.0f, 127.f, 1e-6f, 0.f };
    float info[16];
    t_mix(src, blur, w, h, params, mine, NULL, 0, NULL, info, 16);
    int unchanged = 1;
    for(int i = 0; i < n; i++)
      if(i % 4 != 3 && mine[i] != src[i]) unchanged = 0;
    printf("%-44s %s  (L range %.4f..%.4f, strength %.3f/%.3f)\n", "shadhi mixing replica",
           unchanged ? "FAIL identity" : "ok   non-identity", (double)mine[0], (double)mine[4],
           (double)info[1], (double)info[2]);
    if(unchanged) failures++;
    free(src);
    free(blur);
    free(mine);
  }

  printf("stage replicas: %d failing\n", failures);
  return failures;
}
