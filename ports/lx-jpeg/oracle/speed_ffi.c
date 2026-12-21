/* In-process benchmark adapter for the pinned JPEG 8 DLL. */
#define main jpeg_oracle_main
#include "jpeg_oracle.c"
#undef main

static void (*forward_dct)(j_compress_ptr, jpeg_component_info *, JSAMPARRAY,
                           JBLOCKROW, JDIMENSION, JDIMENSION, JDIMENSION);

static void timed_fdct(j_compress_ptr cinfo, jpeg_component_info *comp, JSAMPARRAY input,
                       JBLOCKROW output, JDIMENSION row, JDIMENSION col, JDIMENSION blocks)
{
    TIME_CALLBACK(DCT, forward_dct(cinfo, comp, input, output, row, col, blocks));
}

__declspec(dllexport) int bench_encode(const unsigned char *pixels, unsigned width,
                                       unsigned height, int profile,
                                       unsigned char **jpeg, unsigned long *len)
{
    static struct jpeg_compress_struct cinfo;
    static struct diagnostics errors;
    cinfo.err = jpeg_std_error(&errors.base);
    errors.base.error_exit = error_exit;
    if (setjmp(errors.fatal)) {
        jpeg_destroy_compress(&cinfo);
        free(*jpeg);
        return 1;
    }
    jpeg_create_compress(&cinfo);
    jpeg_mem_dest(&cinfo, jpeg, len);
    cinfo.image_width = width;
    cinfo.image_height = height;
    cinfo.input_components = 3;
    cinfo.in_color_space = JCS_RGB;
    jpeg_set_defaults(&cinfo);
    jpeg_set_quality(&cinfo, 85, TRUE);
    cinfo.dct_method = JDCT_ISLOW;
    jpeg_start_compress(&cinfo, TRUE);
    if (profile) {
        original_encode_mcu = cinfo.entropy->encode_mcu;
        cinfo.entropy->encode_mcu = profile_encode_mcu;
        original_encode_color = cinfo.cconvert->color_convert;
        cinfo.cconvert->color_convert = profile_encode_color;
        original_downsample = cinfo.downsample->downsample;
        cinfo.downsample->downsample = profile_downsample;
        forward_dct = cinfo.fdct->forward_DCT;
        cinfo.fdct->forward_DCT = timed_fdct;
    }
    while (cinfo.next_scanline < height) {
        JSAMPROW row = (JSAMPROW)(pixels + (size_t)cinfo.next_scanline * width * 3);
        jpeg_write_scanlines(&cinfo, &row, 1);
    }
    jpeg_finish_compress(&cinfo);
    jpeg_destroy_compress(&cinfo);
    return 0;
}

static void (*merged_upsample)(j_decompress_ptr, JSAMPIMAGE, JDIMENSION *, JDIMENSION,
                               JSAMPARRAY, JDIMENSION *, JDIMENSION);

static void timed_merged(j_decompress_ptr cinfo, JSAMPIMAGE input, JDIMENSION *input_row,
                        JDIMENSION input_rows, JSAMPARRAY output, JDIMENSION *output_row,
                        JDIMENSION output_rows)
{
    TIME_CALLBACK(COLOR, merged_upsample(cinfo, input, input_row, input_rows,
                                        output, output_row, output_rows));
}
__declspec(dllexport) int bench_decode(const unsigned char *jpeg, unsigned long len,
                                       unsigned width, unsigned height, int flags,
                                       unsigned char **pixels)
{
    static struct jpeg_decompress_struct cinfo;
    static struct diagnostics errors;
    cinfo.err = jpeg_std_error(&errors.base);
    errors.base.error_exit = error_exit;
    if (setjmp(errors.fatal)) {
        jpeg_destroy_decompress(&cinfo);
        free(*pixels);
        return 1;
    }
    jpeg_create_decompress(&cinfo);
    jpeg_mem_src(&cinfo, jpeg, len);
    jpeg_read_header(&cinfo, TRUE);
    cinfo.out_color_space = JCS_RGB;
    cinfo.dct_method = JDCT_ISLOW;
    cinfo.do_fancy_upsampling = (flags & 2) == 0;
    jpeg_start_decompress(&cinfo);
    if (cinfo.output_width != width || cinfo.output_height != height ||
        cinfo.output_components != 3 || cinfo.data_precision != 8 ||
        cinfo.progressive_mode || cinfo.arith_code || !cinfo.idct->idct_simd)
        ERREXIT(&cinfo, JERR_NOTIMPL);
    if (flags & 1) {
        if (((my_master_ptr)cinfo.master)->using_merged_upsample) {
            original_decode_mcu = cinfo.entropy->decode_mcu;
            cinfo.entropy->decode_mcu = profile_decode_mcu;
            original_idct = cinfo.idct->idct_simd;
            cinfo.idct->idct_simd = profile_idct;
            merged_upsample = cinfo.post->post_process_data;
            cinfo.post->post_process_data = timed_merged;
        } else {
            install_decode_profile(&cinfo);
        }
    }
    size_t stride = (size_t)width * 3;
    *pixels = malloc(stride * height);
    if (!*pixels)
        ERREXIT1(&cinfo, JERR_OUT_OF_MEMORY, 0);
    while (cinfo.output_scanline < height) {
        JSAMPROW row = *pixels + cinfo.output_scanline * stride;
        jpeg_read_scanlines(&cinfo, &row, 1);
    }
    jpeg_finish_decompress(&cinfo);
    jpeg_destroy_decompress(&cinfo);
    return 0;
}

__declspec(dllexport) void bench_free(void *data)
{
    free(data);
}

__declspec(dllexport) double bench_clock_overhead(void)
{
    LONGLONG best = INT64_MAX;
    for (unsigned sample = 0; sample < 100; sample++) {
        LONGLONG ticks = 0;
        for (unsigned i = 0; i < 1000; i++) {
            LONGLONG begin = profile_now();
            ticks += profile_now() - begin;
        }
        if (ticks < best)
            best = ticks;
    }
    return best / 1000.0;
}

__declspec(dllexport) void bench_take_stages(double overhead, double *ms)
{
    LARGE_INTEGER frequency;
    QueryPerformanceFrequency(&frequency);
    const enum profile_stage stages[] = {ENTROPY, DCT, COLOR, SAMPLING};
    for (unsigned i = 0; i < sizeof(stages) / sizeof(stages[0]); i++) {
        double ticks = profile_stages[stages[i]].ticks - overhead * profile_stages[stages[i]].calls;
        ms[i] = ticks > 0 ? ticks * 1000.0 / frequency.QuadPart : 0;
    }
    memset(profile_stages, 0, sizeof(profile_stages));
}
