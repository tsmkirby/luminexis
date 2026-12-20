/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "common/darktable.h"
#include "develop/imageop.h"
#include "develop/pixelpipe_hb.h"
#include <xmmintrin.h>

darktable_t darktable;
void *dt_alloc_aligned(size_t size) { return _aligned_malloc(size, 64); }
void dt_free_align(void *mem) { _aligned_free(mem); }
void dt_print_ext(const char *message, ...) { (void)message; }

gboolean dt_iop_have_required_input_format(int required, dt_iop_module_t *module,
    int actual, const void *in, void *out, const dt_iop_roi_t *ri, const dt_iop_roi_t *ro)
{
    if(required != 4 || actual != 4) abort();
    return TRUE;
}
extern void process(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, const void *,
                    void *, const dt_iop_roi_t *, const dt_iop_roi_t *);

extern int legacy_params(dt_iop_module_t *, const void *, int, void **, int32_t *, int *);

static int migrate(const char *version, const char *input, const char *output)
{
    unsigned char old[48] = {0};
    FILE *f = fopen(input, "rb");
    if(!f) return 3;
    fread(old, 1, sizeof old, f);
    fclose(f);
    void *new_data = NULL;
    int32_t size = 0;
    int new_version = 0;
    int status = legacy_params(NULL, old, atoi(version), &new_data, &size, &new_version);
    f = fopen(output, "wb");
    if(!f) return 4;
    fwrite(&status, sizeof status, 1, f);
    fwrite(&size, sizeof size, 1, f);
    fwrite(&new_version, sizeof new_version, 1, f);
    if(status == 0) fwrite(new_data, 1, size, f);
    fclose(f);
    free(new_data);
    return 0;
}
int main(int argc, char **argv)
{
    if(argc == 5 && !strcmp(argv[1], "--legacy")) return migrate(argv[2], argv[3], argv[4]);
    if(argc != 8) return 2;
    int w = atoi(argv[3]), h = atoi(argv[4]);
    if(w <= 0 || h <= 0) return 2;
    size_t n = (size_t)w * h * 4;
    float *in = _aligned_malloc(n * sizeof(float), 64);
    float *out = _aligned_malloc(n * sizeof(float), 64);
    unsigned char data[44] __attribute__((aligned(64)));
    FILE *f = fopen(argv[1], "rb");
    if(!in || !out || !f || fread(in, sizeof(float), n, f) != n) return 3;
    fclose(f);
    f = fopen(argv[2], "rb");
    if(!f || fread(data, 1, sizeof data, f) != sizeof data) return 4;
    fclose(f);
    memset(out, 0, n * sizeof(float));
    darktable.num_openmp_threads = 1;
    omp_set_num_threads(1);
    static dt_iop_module_t module;
    static dt_dev_pixelpipe_iop_t piece;
    piece.colors = 4;
    piece.data = data;
    piece.iscale = strtof(argv[6], NULL);
    dt_iop_roi_t roi = {.width=w, .height=h, .scale=strtof(argv[5], NULL)};
    _mm_setcsr(0x9fc0); /* FTZ/DAZ, matching the shipped fast-math pipe. */
    process(&module, &piece, in, out, &roi, &roi);
    f = fopen(argv[7], "wb");
    if(!f || fwrite(out, sizeof(float), n, f) != n) return 5;
    fclose(f);
    _aligned_free(in);
    _aligned_free(out);
    return 0;
}


