/* P4-48 scratch: does the tap TU reproduce libdarktable's own compiled helpers?
   The tap TU defines the shipped common/*.c functions itself (so p448_* calls the
   locally compiled code); the shipped copies are reached through GetProcAddress on
   libdarktable.dll, so both objects are compared inside one process. */
#include "p448_taps.c"

#include <stdio.h>
#include <winnls.h>

typedef dt_bilateral_t *(*b_init_fn)(int, int, float, float);
typedef void (*b_splat_fn)(const dt_bilateral_t *, const float *);
typedef void (*b_blur_fn)(const dt_bilateral_t *);
typedef void (*b_slice_fn)(const dt_bilateral_t *, const float *, float *, float);
typedef void (*b_free_fn)(dt_bilateral_t *);
typedef dt_gaussian_t *(*g_init_fn)(int, int, int, const float *, const float *, float, int);
typedef void (*g_blur4_fn)(dt_gaussian_t *, const float *, float *);
typedef void (*g_free_fn)(dt_gaussian_t *);
typedef void (*ll_fn)(const float *, float *, int, int, float, float, float, float,
                      local_laplacian_boundary_t *);
typedef void (*eaw_fn)(float *const restrict, const float *const restrict, float *const restrict, int,
                       float, dt_aligned_pixel_t, dt_aligned_pixel_t, ssize_t, ssize_t);

static int same(const float *a, const float *b, size_t n, const char *what, int print_first)
{
  size_t diff = 0;
  size_t first = (size_t)-1;
  for(size_t i = 0; i < n; i++)
    if(a[i] != b[i] && !(a[i] != a[i] && b[i] != b[i]))
    {
      if(first == (size_t)-1) first = i;
      diff++;
    }
  printf("%-34s : %zu/%zu lanes differ", what, diff, n);
  if(diff && print_first) printf("  (first %zu: %.9g vs %.9g)", first, (double)a[first], (double)b[first]);
  printf("\n");
  return diff == 0;
}

int main(void)
{
  HMODULE dll = LoadLibraryA("C:\\Dev\\LUMINEXIS\\spikes\\s4_dt_build\\install\\bin\\libdarktable.dll");
  if(!dll)
  {
    printf("cannot load libdarktable.dll (%lu)\n", GetLastError());
    return 1;
  }
  /* dt_get_num_threads() is 0 until dt_init has run and the bilateral helpers
     divide by it; the harness always inits first, so the tap binary does too. */
  {
    HMODULE br = LoadLibraryA("C:\\Dev\\LUMINEXIS\\tools\\module_oracle\\bin\\dtbridge.dll");
    if(!br)
    {
      printf("cannot load dtbridge.dll (%lu)\n", GetLastError());
      return 1;
    }
    typedef int (*init_fn)(const char *, const char *, const char *, int);
    const init_fn init = (init_fn)GetProcAddress(br, "dtb_init_ex");
    const int rc = init("C:\\Dev\\LUMINEXIS\\spikes\\s4_dt_build\\install\\share\\darktable",
                        "C:\\Dev\\LUMINEXIS\\tools\\module_oracle\\dtcfg",
                        "C:\\Dev\\LUMINEXIS\\tools\\module_oracle\\dtcache", 0);
    printf("dtb_init_ex %d, threads now %d\n", rc, (int)dt_get_num_threads());
    if(rc != 0) return 1;
  }
  const g_init_fn s_g_init = (g_init_fn)GetProcAddress(dll, "dt_gaussian_init");
  const g_blur4_fn s_g_blur4 = (g_blur4_fn)GetProcAddress(dll, "dt_gaussian_blur_4c");
  const g_free_fn s_g_free = (g_free_fn)GetProcAddress(dll, "dt_gaussian_free");
  const b_init_fn s_b_init = (b_init_fn)GetProcAddress(dll, "dt_bilateral_init");
  const b_splat_fn s_b_splat = (b_splat_fn)GetProcAddress(dll, "dt_bilateral_splat");
  const b_blur_fn s_b_blur = (b_blur_fn)GetProcAddress(dll, "dt_bilateral_blur");
  const b_slice_fn s_b_slice = (b_slice_fn)GetProcAddress(dll, "dt_bilateral_slice");
  const b_free_fn s_b_free = (b_free_fn)GetProcAddress(dll, "dt_bilateral_free");
  const ll_fn s_ll = (ll_fn)GetProcAddress(dll, "local_laplacian_internal");
  const eaw_fn s_eaw = (eaw_fn)GetProcAddress(dll, "eaw_decompose_and_synthesize");
  printf("shipped symbols: g %d %d %d  b %d %d %d %d %d  ll %d eaw %d\n", s_g_init != 0,
         s_g_blur4 != 0, s_g_free != 0, s_b_init != 0, s_b_splat != 0, s_b_blur != 0,
         s_b_slice != 0, s_b_free != 0, s_ll != 0, s_eaw != 0);

  const int w = 33, h = 17, n = w * h * 4;
  float *src = malloc(sizeof(float) * n);
  for(int i = 0; i < w * h; i++)
  {
    src[4 * i + 0] = 40.0f + 30.0f * sinf(i * 0.3f);
    src[4 * i + 1] = 12.0f * sinf(i * 0.11f);
    src[4 * i + 2] = -9.0f * cosf(i * 0.07f);
    src[4 * i + 3] = (float)(i % 9) / 8.0f;
  }

  {
    const float gmax[4] = { 100.0f, 128.0f, 128.0f, 1.0f };
    const float gmin[4] = { 0.0f, -128.0f, -128.0f, 0.0f };
    float *mine = calloc((size_t)n, sizeof(float));
    float *vert = calloc((size_t)n, sizeof(float));
    float *ship = calloc((size_t)n, sizeof(float));
    p448_gauss_run(src, w, h, gmax, gmin, 4.0f, 0, vert, mine);
    dt_gaussian_t *g = s_g_init(w, h, 4, gmax, gmin, 4.0f, 0);
    s_g_blur4(g, src, ship);
    s_g_free(g);
    same(mine, ship, (size_t)n, "gaussian blur_4c sigma 4", 1);
    free(mine);
    free(vert);
    free(ship);
  }

  {
    const size_t cap = 1 << 22;
    float *ga = calloc(cap, sizeof(float)), *gx = calloc(cap, sizeof(float));
    float *gy = calloc(cap, sizeof(float)), *gz = calloc(cap, sizeof(float));
    float *sl = calloc((size_t)n, sizeof(float)), *sl2 = calloc((size_t)n, sizeof(float));
    float *sg = calloc(cap, sizeof(float));
    float info[16], info2[4];
    const int rc = p448_bilateral_taps(src, w, h, 2.0f, 20.0f, -1.0f, ga, gx, gy, gz, sl, cap, info,
                                      16);
    const size_t cells = (size_t)info[8];
    printf("bilateral grid %dx%dx%d cells %zu rc %d\n", (int)info[1], (int)info[2], (int)info[3],
           cells, rc);
    /* the same pipeline through the shipped functions */
    dt_bilateral_t *b = s_b_init(w, h, 2.0f, 20.0f);
    s_b_splat(b, src);
    s_b_blur(b);
    memcpy(sg, b->buf, sizeof(float) * cells);
    s_b_slice(b, src, sl2, -1.0f);
    s_b_free(b);
    same(gz, sg, cells, "bilateral grid after blur", 1);
    same(ga, ga, cells, "grid after splat (self, sanity)", 0);
    same(sl, sl2, (size_t)n, "bilateral slice detail -1", 1);
    free(ga); free(gx); free(gy); free(gz); free(sl); free(sl2); free(sg);
  }

  {
    float *mine = calloc((size_t)n, sizeof(float));
    float *ship = calloc((size_t)n, sizeof(float));
    float *pad = malloc(sizeof(float) * 4 * 4096);
    float *lv = malloc(sizeof(float) * (1 << 22));
    float li[40];
    const int rc = p448_ll_taps(src, w, h, 0.5f, 1.0f, 1.0f, 0.5f, mine, pad, lv, 1 << 22, li, 40);
    printf("ll rc %d levels %d max_supp %d padded %dx%d\n", rc, (int)li[2], (int)li[3], (int)li[4],
           (int)li[5]);
    s_ll(src, ship, w, h, 0.5f, 1.0f, 1.0f, 0.5f, NULL);
    same(mine, ship, (size_t)n, "local_laplacian output", 1);
    free(mine);
    free(ship);
    free(pad);
    free(lv);
  }

  {
    const float thr[4] = { 1.0f, 2.0f, 2.0f, 1.0f };
    const float boost[4] = { 0.5f, 0.25f, 0.25f, 0.5f };
    float *mine = calloc((size_t)n, sizeof(float)), *acc = calloc((size_t)n, sizeof(float));
    float *ship = calloc((size_t)n, sizeof(float)), *acc2 = calloc((size_t)n, sizeof(float));
    p448_eaw_shipped(src, mine, acc, w, h, 1, 0.0025f, thr, boost);
    dt_aligned_pixel_t t4, b4;
    for(int k = 0; k < 4; k++) { t4[k] = thr[k]; b4[k] = boost[k]; }
    s_eaw(ship, src, acc2, 1, 0.0025f, t4, b4, w, h);
    same(mine, ship, (size_t)n, "eaw coarse scale 1", 1);
    same(acc, acc2, (size_t)n, "eaw detail scale 1", 1);
    free(mine); free(acc); free(ship); free(acc2);
  }

  {
    float l[6];
    p448_layout(l, 6);
    printf("layout: bilateral %d (buf at %d), gaussian %d (buf at %d), boundary %d\n",
           (int)l[0], (int)l[1], (int)l[3], (int)l[4], (int)l[5]);
  }
  return 0;
}
