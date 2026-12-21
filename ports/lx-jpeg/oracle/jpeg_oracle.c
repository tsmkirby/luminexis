/* Test driver for the shipped libjpeg-8.dll. */
#include <stdio.h>
#include <stdlib.h>
#include <setjmp.h>
#include <stdint.h>
#include <string.h>
#include <windows.h>
#define JPEG_INTERNALS
#include <jpeglib.h>
#include <jdmaster.h>
#include <jdsample.h>
#include <jsimdconst.h>
#include <jerror.h>

struct diagnostics {
    struct jpeg_error_mgr base;
    jmp_buf fatal;
};

static void error_exit(j_common_ptr cinfo)
{
    char message[JMSG_LENGTH_MAX];
    (*cinfo->err->format_message)(cinfo, message);
    fprintf(stderr, "error %d %s\n", cinfo->err->msg_code, message);
    longjmp(((struct diagnostics *)cinfo->err)->fatal, 1);
}

static void emit_message(j_common_ptr cinfo, int level)
{
    if (level < 0) {
        char message[JMSG_LENGTH_MAX];
        (*cinfo->err->format_message)(cinfo, message);
        fprintf(stderr, "warning %d %s\n", cinfo->err->msg_code, message);
        cinfo->err->num_warnings++;
    }
}

/* All oracle dump words are unsigned little-endian. Signed coefficients
   retain their two's-complement representation. */
static void word(FILE *out, uint16_t value)
{
    fputc(value & 255, out);
    fputc(value >> 8, out);
}

static void coefficients(j_decompress_ptr cinfo, FILE *out)
{
    jvirt_barray_ptr *planes = jpeg_read_coefficients(cinfo);
    word(out, cinfo->image_width);
    word(out, cinfo->image_height);
    word(out, cinfo->data_precision);
    word(out, cinfo->progressive_mode);
    word(out, cinfo->num_components);
    for (int i = 0; i < cinfo->num_components; i++) {
        jpeg_component_info *component = &cinfo->comp_info[i];
        word(out, component->component_id);
        word(out, component->h_samp_factor);
        word(out, component->v_samp_factor);
        word(out, component->width_in_blocks);
        word(out, component->height_in_blocks);
        word(out, component->quant_table != NULL);
        if (component->quant_table)
            for (int k = 0; k < DCTSIZE2; k++)
                word(out, component->quant_table->quantval[k]);
        for (JDIMENSION y = 0; y < component->height_in_blocks; y++) {
            JBLOCKARRAY row = (*cinfo->mem->access_virt_barray)(
                (j_common_ptr)cinfo, planes[i], y, 1, FALSE);
            for (JDIMENSION x = 0; x < component->width_in_blocks; x++)
                for (int k = 0; k < DCTSIZE2; k++)
                    word(out, row[0][x][k]);
        }
    }
    jpeg_finish_decompress(cinfo);
}

static uintptr_t rva(const void *callback)
{
    return callback ? (uintptr_t)callback - (uintptr_t)GetModuleHandleA("libjpeg-8.dll") : 0;
}

static void trace_pipeline(j_decompress_ptr cinfo)
{
    const unsigned support = cinfo->master->simd_support;
    const int merged = ((my_master_ptr)cinfo->master)->using_merged_upsample;
    const int eight_bit = cinfo->data_precision == 8;
    const int full = cinfo->comp_info[0].DCT_h_scaled_size == DCTSIZE;
    printf("support=0x%x avx2=%d sse2=%d merged=%d",
           support, !!(support & JSIMD_AVX2), !!(support & JSIMD_SSE2), merged);
    if (cinfo->master->lossless) {
        puts(" lossless");
        return;
    }
    if (eight_bit) {
        printf(" idct=0x%llx upsample=0x%llx",
               (unsigned long long)rva(cinfo->idct->inverse_DCT[0]),
               (unsigned long long)rva(cinfo->upsample->upsample));
        if (full && (support & JSIMD_SSE2))
            printf(" idct_simd=0x%llx", (unsigned long long)rva(cinfo->idct->idct_simd));
        if (merged && (support & JSIMD_SSE2))
            printf(" merged_simd=0x%llx",
                   (unsigned long long)rva(cinfo->upsample->merged_upsample_simd));
        if (!merged && cinfo->cconvert) {
            printf(" color=0x%llx",
                   (unsigned long long)rva(cinfo->cconvert->color_convert));
            const J_COLOR_SPACE color = cinfo->out_color_space;
            if ((support & JSIMD_SSE2) && cinfo->jpeg_color_space == JCS_YCbCr &&
                (color == JCS_RGB || (color >= JCS_EXT_RGB && color <= JCS_EXT_ARGB)))
                printf(" color_simd=0x%llx",
                       (unsigned long long)rva(cinfo->cconvert->color_convert_simd));
            my_upsample_ptr upsample = (my_upsample_ptr)cinfo->upsample;
            for (int i = 0; i < cinfo->num_components; i++)
                printf(" up%d=0x%llx", i, (unsigned long long)rva(upsample->methods[i]));
            if (full && cinfo->num_components == 3 && cinfo->comp_info[1].component_needed &&
                cinfo->do_fancy_upsampling && (support & JSIMD_SSE2)) {
                jpeg_component_info *chroma = &cinfo->comp_info[1];
                int double_h = cinfo->max_h_samp_factor == 2 * chroma->h_samp_factor;
                int double_v = cinfo->max_v_samp_factor == 2 * chroma->v_samp_factor;
                if (double_h && double_v && chroma->downsampled_width > 2)
                    printf(" fancy_h2v2=0x%llx",
                           (unsigned long long)rva(cinfo->upsample->h2v2_upsample_simd));
                if (double_h && cinfo->max_v_samp_factor == chroma->v_samp_factor &&
                    chroma->downsampled_width > 2)
                    printf(" fancy_h2v1=0x%llx",
                           (unsigned long long)rva(cinfo->upsample->h2v1_upsample_simd));
            }
        }
    } else {
        printf(" idct12=0x%llx upsample12=0x%llx",
               (unsigned long long)rva(cinfo->idct->inverse_DCT_12[0]),
               (unsigned long long)rva(cinfo->upsample->upsample_12));
    }
    putchar('\n');
}

static void pixels(j_decompress_ptr cinfo, FILE *out, char **args, int trace, int force12)
{
    cinfo->dct_method = (J_DCT_METHOD)atoi(args[0]);
    cinfo->do_fancy_upsampling = atoi(args[1]);
    cinfo->scale_num = atoi(args[2]);
    cinfo->scale_denom = atoi(args[3]);
    if (atoi(args[4]) >= 0)
        cinfo->out_color_space = (J_COLOR_SPACE)atoi(args[4]);
    if (force12)
        cinfo->data_precision = 12;
    jpeg_start_decompress(cinfo);
    if (trace)
        trace_pipeline(cinfo);
    word(out, cinfo->output_width);
    word(out, cinfo->output_height);
    word(out, cinfo->data_precision);
    word(out, cinfo->output_components);

    const size_t stride = (size_t)cinfo->output_width * cinfo->output_components;
    /* Allocate through the jpeg memory manager so error_exit can destroy it. */
    J16SAMPROW row = (*cinfo->mem->alloc_large)(
        (j_common_ptr)cinfo, JPOOL_IMAGE, stride * sizeof(J16SAMPLE));
    while (cinfo->output_scanline < cinfo->output_height) {
        if (cinfo->data_precision <= 8) {
            JSAMPROW row8 = (JSAMPROW)row;
            jpeg_read_scanlines(cinfo, &row8, 1);
            fwrite(row8, 1, stride, out);
        } else {
            if (cinfo->data_precision <= 12) {
                J12SAMPROW row12 = (J12SAMPROW)row;
                jpeg12_read_scanlines(cinfo, &row12, 1);
            } else {
                jpeg16_read_scanlines(cinfo, &row, 1);
            }
            for (size_t i = 0; i < stride; i++)
                word(out, row[i]);
        }
    }
    jpeg_finish_decompress(cinfo);
}

static int decode(FILE *in, FILE *out, int dump_coefficients, char **args, int trace, int force12)
{
    /* Objects modified by libjpeg must survive longjmp. */
    static struct jpeg_decompress_struct cinfo;
    static struct diagnostics errors;
    cinfo.err = jpeg_std_error(&errors.base);
    errors.base.error_exit = error_exit;
    errors.base.emit_message = emit_message;
    if (setjmp(errors.fatal)) {
        jpeg_destroy_decompress(&cinfo);
        return 1;
    }
    jpeg_create_decompress(&cinfo);
    jpeg_stdio_src(&cinfo, in);
    jpeg_read_header(&cinfo, TRUE);
    if (dump_coefficients)
        coefficients(&cinfo, out);
    else
        pixels(&cinfo, out, args, trace, force12);
    jpeg_destroy_decompress(&cinfo);
    return 0;
}

static int generate(FILE *out, char **args)
{
    static struct jpeg_compress_struct cinfo;
    static struct diagnostics errors;
    cinfo.err = jpeg_std_error(&errors.base);
    errors.base.error_exit = error_exit;
    errors.base.emit_message = emit_message;
    if (setjmp(errors.fatal)) {
        jpeg_destroy_compress(&cinfo);
        return 1;
    }
    jpeg_create_compress(&cinfo);
    jpeg_stdio_dest(&cinfo, out);
    cinfo.image_width = atoi(args[0]);
    cinfo.image_height = atoi(args[1]);
    cinfo.in_color_space = (J_COLOR_SPACE)atoi(args[2]);
    switch (cinfo.in_color_space) {
    case JCS_GRAYSCALE: cinfo.input_components = 1; break;
    case JCS_CMYK: cinfo.input_components = 4; break;
    default: cinfo.input_components = 3; break;
    }
    jpeg_set_defaults(&cinfo);
    if (atoi(args[3]) >= 0)
        jpeg_set_colorspace(&cinfo, (J_COLOR_SPACE)atoi(args[3]));
    cinfo.data_precision = atoi(args[4]);
    const int prediction = atoi(args[5]);
    if (prediction)
        jpeg_enable_lossless(&cinfo, prediction, atoi(args[6]));
    else
        jpeg_set_quality(&cinfo, atoi(args[7]), FALSE);
    int sampling = atoi(args[8]);
    if (sampling) {
        cinfo.comp_info[0].h_samp_factor = sampling / 10;
        cinfo.comp_info[0].v_samp_factor = sampling % 10;
    }
    cinfo.restart_interval = atoi(args[9]);
    if (atoi(args[10]))
        jpeg_simple_progression(&cinfo);
    cinfo.arith_code = atoi(args[11]);
    cinfo.optimize_coding = atoi(args[12]);
    cinfo.dct_method = (J_DCT_METHOD)atoi(args[13]);

    jpeg_start_compress(&cinfo, TRUE);
    const size_t stride = (size_t)cinfo.image_width * cinfo.input_components;
    J16SAMPROW row = (*cinfo.mem->alloc_large)(
        (j_common_ptr)&cinfo, JPOOL_IMAGE, stride * sizeof(J16SAMPLE));
    unsigned seed = 0x4a504547;
    while (cinfo.next_scanline < cinfo.image_height) {
        for (size_t i = 0; i < stride; i++) {
            seed = seed * 1664525u + 1013904223u;
            unsigned value = ((i * 29 + cinfo.next_scanline * 13) ^ (seed >> 16)) &
                             ((1u << cinfo.data_precision) - 1);
            if (cinfo.data_precision <= 8)
                ((JSAMPROW)row)[i] = (JSAMPLE)value;
            else
                row[i] = (J16SAMPLE)value;
        }
        if (cinfo.data_precision <= 8) {
            JSAMPROW row8 = (JSAMPROW)row;
            jpeg_write_scanlines(&cinfo, &row8, 1);
        } else if (cinfo.data_precision <= 12) {
            J12SAMPROW row12 = (J12SAMPROW)row;
            jpeg12_write_scanlines(&cinfo, &row12, 1);
        } else {
            jpeg16_write_scanlines(&cinfo, &row, 1);
        }
    }
    jpeg_finish_compress(&cinfo);
    jpeg_destroy_compress(&cinfo);
    return 0;
}

static int benchmark(const char *path, unsigned repeats)
{
    FILE *in = fopen(path, "rb");
    if (!in || fseek(in, 0, SEEK_END))
        return 2;
    long size = ftell(in);
    if (size <= 0 || fseek(in, 0, SEEK_SET) || !repeats) {
        fclose(in);
        return 2;
    }
    unsigned char *data = malloc(size);
    if (!data || fread(data, 1, size, in) != (size_t)size) {
        free(data);
        fclose(in);
        return 2;
    }
    fclose(in);

    static struct jpeg_decompress_struct cinfo;
    static struct diagnostics errors;
    cinfo.err = jpeg_std_error(&errors.base);
    errors.base.error_exit = error_exit;
    errors.base.emit_message = emit_message;
    if (setjmp(errors.fatal)) {
        jpeg_destroy_decompress(&cinfo);
        free(data);
        return 1;
    }
    LARGE_INTEGER start, finish, freq;
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&start);
    uint64_t sum = 0;
    for (unsigned i = 0; i < repeats; i++) {
        jpeg_create_decompress(&cinfo);
        jpeg_mem_src(&cinfo, data, size);
        jpeg_read_header(&cinfo, TRUE);
        if (cinfo.data_precision != 8)
            ERREXIT1(&cinfo, JERR_BAD_PRECISION, cinfo.data_precision);
        jpeg_start_decompress(&cinfo);
        const size_t stride = (size_t)cinfo.output_width * cinfo.output_components;
        JSAMPROW row = (*cinfo.mem->alloc_large)((j_common_ptr)&cinfo, JPOOL_IMAGE, stride);
        while (cinfo.output_scanline < cinfo.output_height) {
            jpeg_read_scanlines(&cinfo, &row, 1);
            sum += row[0] + row[stride - 1];
        }
        jpeg_finish_decompress(&cinfo);
        jpeg_destroy_decompress(&cinfo);
    }
    QueryPerformanceCounter(&finish);
    printf("%.3f ms/decode sum=%llu\n",
           1000.0 * (finish.QuadPart - start.QuadPart) / freq.QuadPart / repeats,
           (unsigned long long)sum);
    free(data);
    return 0;
}

int main(int argc, char **argv)
{
    if (argc == 4 && !strcmp(argv[1], "bench"))
        return benchmark(argv[2], strtoul(argv[3], NULL, 10));
    int coeff = argc == 4 && !strcmp(argv[1], "coeff");
    int trace = argc == 9 && !strcmp(argv[1], "paths");
    int force12 = argc == 9 && !strcmp(argv[1], "pixels12");
    int pix = argc == 9 && (!strcmp(argv[1], "pixels") || trace || force12);
    int gen = argc == 17 && !strcmp(argv[1], "gen");
    if (!coeff && !pix && !gen) {
        fprintf(stderr,
                "bench INPUT REPEATS\n"
                "coeff INPUT OUTPUT\n"
                "pixels|pixels12|paths INPUT OUTPUT DCT FANCY SCALE_NUM SCALE_DENOM OUT_COLOR\n"
                "gen OUTPUT WIDTH HEIGHT IN_COLOR JPEG_COLOR PRECISION PREDICTOR "
                "POINT_TRANSFORM QUALITY SAMPLING RESTART PROGRESSIVE ARITH OPTIMIZE DCT\n");
        return 2;
    }
    FILE *in = gen ? NULL : fopen(argv[2], "rb");
    if (!gen && !in) {
        perror(argv[2]);
        return 2;
    }
    const char *output = argv[gen ? 2 : 3];
    FILE *out = fopen(output, "wb");
    if (!out) {
        perror(output);
        if (in)
            fclose(in);
        return 2;
    }
    int result = gen ? generate(out, argv + 3) : decode(in, out, coeff, argv + 4, trace, force12);
    int failed = ferror(out);
    if (fclose(out) || failed)
        result = 2;
    if (in)
        fclose(in);
    return result;
}





