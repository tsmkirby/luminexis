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

/* Keep the source buffer at a stable address while exposing one byte on
   every retry. libjpeg retains the input restart point on suspension. */
struct suspending_source {
    struct jpeg_source_mgr pub;
    const JOCTET *end;
    size_t skip;
};

static void source_noop(j_decompress_ptr cinfo)
{
    (void)cinfo;
}

static boolean source_suspend(j_decompress_ptr cinfo)
{
    (void)cinfo;
    return FALSE;
}

static void source_skip(j_decompress_ptr cinfo, long count)
{
    struct suspending_source *source = (struct suspending_source *)cinfo->src;
    if (count <= 0)
        return;
    size_t skip = (size_t)count;
    if (skip > source->pub.bytes_in_buffer) {
        source->skip = skip - source->pub.bytes_in_buffer;
        skip = source->pub.bytes_in_buffer;
    }
    source->pub.next_input_byte += skip;
    source->pub.bytes_in_buffer -= skip;
}

static void reveal_input_byte(j_decompress_ptr cinfo)
{
    if (cinfo->src->fill_input_buffer != source_suspend)
        ERREXIT(cinfo, JERR_CANT_SUSPEND);
    struct suspending_source *source = (struct suspending_source *)cinfo->src;
    if (source->pub.next_input_byte + source->pub.bytes_in_buffer >= source->end)
        ERREXIT(cinfo, JERR_INPUT_EOF);
    if (source->skip) {
        source->pub.next_input_byte++;
        source->skip--;
    } else {
        source->pub.bytes_in_buffer++;
    }
}

static void start_suspending_source(j_decompress_ptr cinfo, FILE *in)
{
    if (fseek(in, 0, SEEK_END))
        ERREXIT(cinfo, JERR_FILE_READ);
    long length = ftell(in);
    if (length < 0 || fseek(in, 0, SEEK_SET))
        ERREXIT(cinfo, JERR_FILE_READ);
    if (!length)
        ERREXIT(cinfo, JERR_INPUT_EMPTY);
    j_common_ptr common = (j_common_ptr)cinfo;
    JOCTET *bytes = (*cinfo->mem->alloc_large)(common, JPOOL_IMAGE, (size_t)length);
    if (fread(bytes, 1, (size_t)length, in) != (size_t)length)
        ERREXIT(cinfo, JERR_FILE_READ);
    struct suspending_source *source = (*cinfo->mem->alloc_small)(
        common, JPOOL_PERMANENT, sizeof(*source));
    memset(source, 0, sizeof(*source));
    source->pub.init_source = source_noop;
    source->pub.fill_input_buffer = source_suspend;
    source->pub.skip_input_data = source_skip;
    source->pub.resync_to_restart = jpeg_resync_to_restart;
    source->pub.term_source = source_noop;
    source->pub.next_input_byte = bytes;
    source->end = bytes + length;
    cinfo->src = &source->pub;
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

/* Opt-in callback timing for the pinned 8-bit sequential ISLOW workloads.
 * These hooks use the 3.2.1 JPEG_INTERNALS layout, as does the paths command.
 * Timings are inclusive, with the average empty QPC interval subtracted.
 */
enum profile_stage { ENTROPY, DCT, QUANTIZE, COLOR, SAMPLING, CENTER, STAGE_COUNT };

static struct {
    LONGLONG ticks;
    uint64_t calls;
} profile_stages[STAGE_COUNT];

static LONGLONG profile_now(void)
{
    LARGE_INTEGER ticks;
    QueryPerformanceCounter(&ticks);
    return ticks.QuadPart;
}

#define TIME_CALLBACK(stage, call) do { \
    LONGLONG begin = profile_now(); \
    call; \
    profile_stages[stage].ticks += profile_now() - begin; \
    profile_stages[stage].calls++; \
} while (0)

static void report_profile(unsigned repeats, LONGLONG elapsed, LONGLONG frequency)
{
    static const char *const names[] = {
        "Huffman MCU", "DCT", "quantization", "color conversion", "sampling", "sample loading/centering"
    };
    LONGLONG ticks = 0;
    for (unsigned i = 0; i < 100000; i++) {
        LONGLONG begin = profile_now();
        ticks += profile_now() - begin;
    }
    const double overhead = ticks / 100000.0;
    double remainder = (double)elapsed;
    const double unit = 1000.0 / frequency / repeats;
    for (unsigned i = 0; i < STAGE_COUNT; i++) {
        if (!profile_stages[i].calls)
            continue;
        double stage = profile_stages[i].ticks - overhead * profile_stages[i].calls;
        if (stage < 0.0)
            stage = 0.0;
        remainder -= profile_stages[i].ticks;
        printf("  %s: %.3f ms (%llu calls/image)\n", names[i], stage * unit,
               (unsigned long long)(profile_stages[i].calls / repeats));
    }
    printf("  unclassified: %.3f ms (includes controller, memory and hook overhead)\n", remainder * unit);
}

/* Prefix of my_fdct_controller in src/jcdctmgr.c, built WITH_SIMD. */
struct profile_fdct {
    struct jpeg_forward_dct pub;
    void (*dct)(short *);
    void (*center)(JSAMPARRAY, JDIMENSION, short *);
    void (*quantize)(JCOEFPTR, short *, short *);
};

static struct profile_fdct original_fdct;
static boolean (*original_encode_mcu)(j_compress_ptr, JBLOCKROW *);
static boolean (*original_decode_mcu)(j_decompress_ptr, JBLOCKROW *);
static void (*original_downsample)(j_compress_ptr, JSAMPIMAGE, JDIMENSION, JSAMPIMAGE, JDIMENSION);
static upsample1_ptr original_upsample[MAX_COMPONENTS];
static void (*original_encode_color)(j_compress_ptr, JSAMPARRAY, JSAMPIMAGE, JDIMENSION, int);
static void (*original_decode_color)(j_decompress_ptr, JSAMPIMAGE, JDIMENSION, JSAMPARRAY, int);
static void (*original_idct)(void *, JCOEFPTR, JSAMPARRAY, JDIMENSION);


static boolean profile_encode_mcu(j_compress_ptr cinfo, JBLOCKROW *data)
{
    boolean result;
    TIME_CALLBACK(ENTROPY, result = original_encode_mcu(cinfo, data));
    return result;
}

static boolean profile_decode_mcu(j_decompress_ptr cinfo, JBLOCKROW *data)
{
    boolean result;
    TIME_CALLBACK(ENTROPY, result = original_decode_mcu(cinfo, data));
    return result;
}

static void profile_dct(short *data)
{
    TIME_CALLBACK(DCT, original_fdct.dct(data));
}

static void profile_center(JSAMPARRAY samples, JDIMENSION col, short *workspace)
{
    TIME_CALLBACK(CENTER, original_fdct.center(samples, col, workspace));
}

static void profile_quantize(JCOEFPTR coefficients, short *divisors, short *workspace)
{
    TIME_CALLBACK(QUANTIZE, original_fdct.quantize(coefficients, divisors, workspace));
}

static void profile_idct(void *table, JCOEFPTR coefficients, JSAMPARRAY output, JDIMENSION col)
{
    TIME_CALLBACK(DCT, original_idct(table, coefficients, output, col));
}

static void profile_encode_color(j_compress_ptr cinfo, JSAMPARRAY input, JSAMPIMAGE output,
                                 JDIMENSION row, int count)
{
    TIME_CALLBACK(COLOR, original_encode_color(cinfo, input, output, row, count));
}

static void profile_decode_color(j_decompress_ptr cinfo, JSAMPIMAGE input, JDIMENSION row,
                                 JSAMPARRAY output, int count)
{
    TIME_CALLBACK(COLOR, original_decode_color(cinfo, input, row, output, count));
}

static void profile_downsample(j_compress_ptr cinfo, JSAMPIMAGE input, JDIMENSION input_row,
                               JSAMPIMAGE output, JDIMENSION output_row)
{
    TIME_CALLBACK(SAMPLING, original_downsample(cinfo, input, input_row, output, output_row));
}

static void profile_upsample(j_decompress_ptr cinfo, jpeg_component_info *component,
                             JSAMPARRAY input, JSAMPARRAY *output)
{
    TIME_CALLBACK(SAMPLING,
                  original_upsample[component->component_index](cinfo, component, input, output));
}

static void install_encode_profile(j_compress_ptr cinfo, int first)
{
    struct profile_fdct *fdct = (struct profile_fdct *)cinfo->fdct;
    original_fdct = *fdct;
    original_encode_mcu = cinfo->entropy->encode_mcu;
    original_encode_color = cinfo->cconvert->color_convert;
    original_downsample = cinfo->downsample->downsample;
    if (first) {
        printf("DLL RVAs: FDCT=0x%llx quantize=0x%llx Huffman-SIMD=0x%llx "
               "color-SIMD=0x%llx h2v2-SIMD=0x%llx\n",
               (unsigned long long)rva(fdct->dct), (unsigned long long)rva(fdct->quantize),
               (unsigned long long)rva(cinfo->entropy->huff_encode_one_block_simd),
               (unsigned long long)rva(cinfo->cconvert->color_convert_simd),
               (unsigned long long)rva(cinfo->downsample->h2v2_downsample_simd));
    }
    fdct->dct = profile_dct;
    fdct->center = profile_center;
    fdct->quantize = profile_quantize;
    cinfo->entropy->encode_mcu = profile_encode_mcu;
    cinfo->cconvert->color_convert = profile_encode_color;
    cinfo->downsample->downsample = profile_downsample;
}

static void install_decode_profile(j_decompress_ptr cinfo)
{
    original_decode_mcu = cinfo->entropy->decode_mcu;
    original_decode_color = cinfo->cconvert->color_convert;
    my_upsample_ptr upsampler = (my_upsample_ptr)cinfo->upsample;
    for (int i = 0; i < cinfo->num_components; i++) {
        original_upsample[i] = upsampler->methods[i];
        upsampler->methods[i] = profile_upsample;
    }
    original_idct = cinfo->idct->idct_simd;
    cinfo->entropy->decode_mcu = profile_decode_mcu;
    cinfo->cconvert->color_convert = profile_decode_color;
    cinfo->idct->idct_simd = profile_idct;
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

static void set_external_palette(j_decompress_ptr cinfo, int colors)
{
    j_common_ptr common = (j_common_ptr)cinfo;
    int mask = (1 << cinfo->data_precision) - 1;
    cinfo->colormap = (*cinfo->mem->alloc_small)(common, JPOOL_IMAGE, 3 * sizeof(JSAMPROW));
    cinfo->actual_number_of_colors = colors;
    for (int c = 0; c < 3; c++) {
        void *row = (*cinfo->mem->alloc_large)(common, JPOOL_IMAGE, colors * sizeof(J12SAMPLE));
        cinfo->colormap[c] = row;
        for (int j = 0; j < colors; j++) {
            unsigned int value = (j * (c + 1) * 59 + c * 123) & mask;
            if (cinfo->data_precision <= 8)
                ((JSAMPROW)row)[j] = (JSAMPLE)value;
            else
                ((J12SAMPROW)row)[j] = (J12SAMPLE)value;
        }
    }
}

static void pixels(j_decompress_ptr cinfo, FILE *out, char **args, int trace, int force12, int dither, int colors, int two_pass, int external, char **region, int scan, int prefix)
{
    cinfo->dct_method = (J_DCT_METHOD)atoi(args[0]);
    cinfo->do_fancy_upsampling = atoi(args[1]);
    cinfo->scale_num = atoi(args[2]);
    cinfo->scale_denom = atoi(args[3]);
    if (atoi(args[4]) >= 0)
        cinfo->out_color_space = (J_COLOR_SPACE)atoi(args[4]);
    if (dither >= 0)
        cinfo->dither_mode = (J_DITHER_MODE)dither;
    if (force12)
        cinfo->data_precision = 12;
    if (colors >= 0) {
        cinfo->quantize_colors = TRUE;
        cinfo->two_pass_quantize = two_pass;
        cinfo->desired_number_of_colors = colors;
        if (external)
            set_external_palette(cinfo, colors);
    }
    if (scan != 0) {
        cinfo->buffered_image = TRUE;
        cinfo->do_block_smoothing = scan < 0;
        scan = abs(scan);
    }
    while (!jpeg_start_decompress(cinfo))
        reveal_input_byte(cinfo);
    if (prefix) {
        while (cinfo->input_scan_number < scan)
            if (jpeg_consume_input(cinfo) == JPEG_SUSPENDED)
                ERREXIT(cinfo, JERR_INPUT_EOF);
        if (!jpeg_start_output(cinfo, scan))
            ERREXIT(cinfo, JERR_INPUT_EOF);
    } else if (scan > 0) {
        int status;
        do {
            status = jpeg_consume_input(cinfo);
            if (status == JPEG_SUSPENDED)
                reveal_input_byte(cinfo);
        } while (status != JPEG_REACHED_EOI &&
                 (status != JPEG_SCAN_COMPLETED || cinfo->input_scan_number < scan));
        while (!jpeg_start_output(cinfo, scan))
            reveal_input_byte(cinfo);
    }
    if (trace)
        trace_pipeline(cinfo);
    JDIMENSION x = 0;
    JDIMENSION end_row = cinfo->output_height;
    if (region) {
        x = strtoul(region[0], NULL, 10);
        JDIMENSION width = strtoul(region[1], NULL, 10);
        JDIMENSION skip = strtoul(region[2], NULL, 10);
        JDIMENSION rows = strtoul(region[3], NULL, 10);
        if (cinfo->data_precision <= 8) {
            jpeg_crop_scanline(cinfo, &x, &width);
            if (strcmp(region[2], "-"))
                jpeg_skip_scanlines(cinfo, skip);
        } else {
            jpeg12_crop_scanline(cinfo, &x, &width);
            if (strcmp(region[2], "-"))
                jpeg12_skip_scanlines(cinfo, skip);
        }
        if (rows < end_row - cinfo->output_scanline)
            end_row = cinfo->output_scanline + rows;
    }
    word(out, cinfo->output_width);
    word(out, end_row - cinfo->output_scanline);
    word(out, cinfo->data_precision);
    const int packed = cinfo->out_color_space == JCS_RGB565;
    /* Serialize packed RGB565 as one little-endian word per pixel. */
    word(out, packed ? 1 : cinfo->output_components);
    if (region)
        word(out, x);

    const size_t stride = (size_t)cinfo->output_width * cinfo->output_components;
    if (colors >= 0) {
        word(out, cinfo->out_color_components);
        word(out, cinfo->actual_number_of_colors);
        for (int c = 0; c < cinfo->out_color_components; c++) {
            for (int j = 0; j < cinfo->actual_number_of_colors; j++) {
                if (cinfo->data_precision <= 8) {
                    word(out, cinfo->colormap[c][j]);
                } else {
                    J12SAMPARRAY palette = (J12SAMPARRAY)cinfo->colormap;
                    word(out, palette[c][j]);
                }
            }
        }
    }
    /* Allocate through the jpeg memory manager so error_exit can destroy it. */
    J16SAMPROW row = (*cinfo->mem->alloc_large)(
        (j_common_ptr)cinfo, JPOOL_IMAGE, stride * sizeof(J16SAMPLE));
    while (cinfo->output_scanline < end_row) {
        if (cinfo->data_precision <= 8) {
            JSAMPROW row8 = (JSAMPROW)row;
            while (!jpeg_read_scanlines(cinfo, &row8, 1)) {
                if (prefix)
                    goto prefix_done;
                reveal_input_byte(cinfo);
            }
            fwrite(row8, 1, packed ? 2 * cinfo->output_width : stride, out);
        } else {
            if (cinfo->data_precision <= 12) {
                J12SAMPROW row12 = (J12SAMPROW)row;
                while (!jpeg12_read_scanlines(cinfo, &row12, 1)) {
                    if (prefix)
                        goto prefix_done;
                    reveal_input_byte(cinfo);
                }
            } else {
                while (!jpeg16_read_scanlines(cinfo, &row, 1)) {
                    if (prefix)
                        goto prefix_done;
                    reveal_input_byte(cinfo);
                }
            }
            if (packed) {
                /* The 12-bit kernels advance in 16-bit samples after each
                   packed pair. Skip the two unwritten words between pairs. */
                for (size_t x = 0; x < cinfo->output_width; x++)
                    word(out, row[2 * x - (x % 2)]);
            } else {
                for (size_t i = 0; i < stride; i++)
                    word(out, row[i]);
            }
        }
    }
prefix_done:
    if (prefix) {
        if (fseek(out, 2, SEEK_SET))
            ERREXIT(cinfo, JERR_FILE_WRITE);
        word(out, cinfo->output_scanline);
        return;
    }
    if (region && cinfo->output_scanline < cinfo->output_height) {
        JDIMENSION remaining = cinfo->output_height - cinfo->output_scanline;
        if (cinfo->data_precision <= 8)
            jpeg_skip_scanlines(cinfo, remaining);
        else
            jpeg12_skip_scanlines(cinfo, remaining);
    }
    if (scan > 0) {
        while (!jpeg_finish_output(cinfo))
            reveal_input_byte(cinfo);
        while (!jpeg_input_complete(cinfo)) {
            if (jpeg_consume_input(cinfo) == JPEG_SUSPENDED)
                reveal_input_byte(cinfo);
        }
    }
    while (!jpeg_finish_decompress(cinfo))
        reveal_input_byte(cinfo);
}

static void raw_samples(j_decompress_ptr cinfo, FILE *out, char **args, int force12, int imcu)
{
    cinfo->dct_method = (J_DCT_METHOD)atoi(args[0]);
    cinfo->scale_num = atoi(args[1]);
    cinfo->scale_denom = atoi(args[2]);
    cinfo->raw_data_out = TRUE;
    if (force12)
        cinfo->data_precision = 12;
    jpeg_start_decompress(cinfo);
    word(out, cinfo->output_width);
    word(out, cinfo->output_height);
    word(out, cinfo->data_precision);
    word(out, cinfo->num_components);

    JSAMPARRAY planes8[MAX_COMPONENTS];
    J12SAMPARRAY planes12[MAX_COMPONENTS];
    JDIMENSION rows_per_group[MAX_COMPONENTS];
    for (int c = 0; c < cinfo->num_components; c++) {
        jpeg_component_info *component = &cinfo->comp_info[c];
        JDIMENSION width = component->width_in_blocks * component->DCT_h_scaled_size;
        JDIMENSION rows = component->v_samp_factor * component->DCT_v_scaled_size;
        rows_per_group[c] = rows;
        j_common_ptr common = (j_common_ptr)cinfo;
        if (cinfo->data_precision <= 8) {
            planes8[c] = (*cinfo->mem->alloc_small)(common, JPOOL_IMAGE, rows * sizeof(JSAMPROW));
            for (JDIMENSION y = 0; y < rows; y++)
                planes8[c][y] = (*cinfo->mem->alloc_large)(common, JPOOL_IMAGE, width);
        } else {
            planes12[c] = (*cinfo->mem->alloc_small)(common, JPOOL_IMAGE, rows * sizeof(J12SAMPROW));
            for (JDIMENSION y = 0; y < rows; y++)
                planes12[c][y] = (*cinfo->mem->alloc_large)(common, JPOOL_IMAGE, width * sizeof(J12SAMPLE));
        }
        word(out, component->component_id);
        word(out, component->downsampled_width);
        word(out, component->downsampled_height);
        word(out, component->h_samp_factor);
        word(out, component->v_samp_factor);
        word(out, component->DCT_h_scaled_size);
    }
    if (imcu) {
        JDIMENSION lines = cinfo->max_v_samp_factor * cinfo->min_DCT_v_scaled_size;
        for (JDIMENSION group = 0; cinfo->output_scanline < cinfo->output_height; group++) {
            word(out, cinfo->output_scanline);
            JDIMENSION consumed = cinfo->data_precision <= 8 ?
                jpeg_read_raw_data(cinfo, planes8, lines) : jpeg12_read_raw_data(cinfo, planes12, lines);
            word(out, consumed);
            for (int c = 0; c < cinfo->num_components; c++) {
                const jpeg_component_info *component = &cinfo->comp_info[c];
                JDIMENSION width = component->width_in_blocks * component->DCT_h_scaled_size;
                JDIMENSION total = component->height_in_blocks * component->DCT_v_scaled_size;
                JDIMENSION rows = total - group * rows_per_group[c];
                if (rows > rows_per_group[c])
                    rows = rows_per_group[c];
                word(out, width);
                word(out, rows);
                for (JDIMENSION y = 0; y < rows; y++)
                    for (JDIMENSION x = 0; x < width; x++)
                        word(out, cinfo->data_precision <= 8 ? planes8[c][y][x] : planes12[c][y][x]);
            }
        }
        jpeg_finish_decompress(cinfo);
        return;
    }
    long long offsets[MAX_COMPONENTS];
    long long next = _ftelli64(out);
    for (int c = 0; c < cinfo->num_components; c++) {
        const jpeg_component_info *component = &cinfo->comp_info[c];
        offsets[c] = next;
        next += 2LL * component->downsampled_width * component->downsampled_height;
    }

    JDIMENSION group = 0;
    JDIMENSION lines = cinfo->max_v_samp_factor * cinfo->min_DCT_v_scaled_size;
    while (cinfo->output_scanline < cinfo->output_height) {
        if (cinfo->data_precision <= 8)
            jpeg_read_raw_data(cinfo, planes8, lines);
        else
            jpeg12_read_raw_data(cinfo, planes12, lines);
        for (int c = 0; c < cinfo->num_components; c++) {
            const jpeg_component_info *component = &cinfo->comp_info[c];
            if (_fseeki64(out, offsets[c], SEEK_SET))
                ERREXIT(cinfo, JERR_FILE_WRITE);
            for (JDIMENSION y = 0; y < rows_per_group[c] &&
                 group * rows_per_group[c] + y < component->downsampled_height; y++) {
                for (JDIMENSION x = 0; x < component->downsampled_width; x++)
                    word(out, cinfo->data_precision <= 8 ? planes8[c][y][x] : planes12[c][y][x]);
                offsets[c] += 2LL * component->downsampled_width;
            }
        }
        group++;
    }
    jpeg_finish_decompress(cinfo);
}

static int decode(FILE *in, FILE *out, int dump_coefficients, char **args, int trace, int force12, int dither, int colors, int two_pass, int external, char **region, int scan, int raw, int suspending, size_t prefix)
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
    if (suspending || prefix) {
        start_suspending_source(&cinfo, in);
        if (prefix) {
            struct suspending_source *source = (struct suspending_source *)cinfo.src;
            if (prefix > (size_t)(source->end - source->pub.next_input_byte))
                ERREXIT(&cinfo, JERR_INPUT_EOF);
            source->end = source->pub.next_input_byte + prefix;
            source->pub.bytes_in_buffer = prefix;
        }
    } else {
        jpeg_stdio_src(&cinfo, in);
    }
    while (jpeg_read_header(&cinfo, TRUE) == JPEG_SUSPENDED)
        reveal_input_byte(&cinfo);
    if (dump_coefficients)
        coefficients(&cinfo, out);
    else if (raw)
        raw_samples(&cinfo, out, args, raw % 100 == 12, raw >= 100);
    else
        pixels(&cinfo, out, args, trace, force12, dither, colors, two_pass, external, region, scan, prefix != 0);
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

static int benchmark(const char *path, unsigned repeats, int profile)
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
        if (profile && (cinfo.progressive_mode || cinfo.arith_code ||
                        cinfo.jpeg_color_space != JCS_YCbCr))
            ERREXIT(&cinfo, JERR_NOTIMPL);
        jpeg_start_decompress(&cinfo);
        if (profile) {
            if (cinfo.master->lossless || !cinfo.cconvert || !cinfo.idct || !cinfo.idct->idct_simd)
                ERREXIT(&cinfo, JERR_NOTIMPL);
            install_decode_profile(&cinfo);
        }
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
    if (profile)
        report_profile(repeats, finish.QuadPart - start.QuadPart, freq.QuadPart);
    free(data);
    return 0;
}

/* Same packed source bytes and options as examples/encode.rs. */
static void configure_huffman(j_compress_ptr cinfo)
{
    for (int index = 2; index <= 3; index++) {
        JHUFF_TBL *dc = jpeg_alloc_huff_table((j_common_ptr)cinfo);
        JHUFF_TBL *ac = jpeg_alloc_huff_table((j_common_ptr)cinfo);
        memset(dc, 0, sizeof(*dc));
        memset(ac, 0, sizeof(*ac));
        dc->bits[5] = 16;
        ac->bits[8] = 1;
        ac->bits[9] = 255;
        for (int value = 0; value < 16; value++)
            dc->huffval[value] = index == 2 ? 15 - value : value;
        for (int value = 0; value < 256; value++)
            ac->huffval[value] = index == 2 ? 255 - value : value;
        cinfo->dc_huff_tbl_ptrs[index] = dc;
        cinfo->ac_huff_tbl_ptrs[index] = ac;
    }
    for (int ci = 0; ci < cinfo->num_components; ci++) {
        int chroma = ci == 1 || ci == 2;
        cinfo->comp_info[ci].dc_tbl_no = 2 + chroma;
        cinfo->comp_info[ci].ac_tbl_no = 3 - chroma;
    }
}

static int encode_file(char **args, int profile, const char *action)
{
    const int widths[] = {0, 1, 3, 3, 4, 4, 3, 4, 3, 4, 4, 4, 4, 4, 4, 4};
    const unsigned width = atoi(args[2]), height = atoi(args[3]);
    const int input_color = atoi(args[4]), jpeg_color = atoi(args[5]);
    if (input_color < 1 || input_color > 15 || jpeg_color < 1 || jpeg_color > 5)
        return 2;
    const int requested = atoi(args[10]);
    const int custom_huffman = requested >= 80 && requested <= 115;
    const volatile int source_mode = custom_huffman ? requested - 80 : requested;
    const int raw = source_mode >= 40 && source_mode < 76;
    const volatile int requested_mode = raw ? source_mode - 40 : source_mode;
    const int lossy12 = requested_mode >= 20 && requested_mode <= 35;
    const int mode = lossy12 ? requested_mode - 20 : requested_mode;
    const int precision = lossy12 ? 12 : mode >= 1000 ? mode / 1000 : 8;
    const size_t stride = (size_t)width * widths[input_color] * (precision > 8 ? 2 : 1);
    size_t size = stride * height;
    size_t raw_strides[4] = {0}, raw_offsets[4] = {0};
    if (raw) {
        const int count = widths[jpeg_color];
        const char *sampling = args[8];
        unsigned max_h = 1, max_v = 1;
        if (strlen(sampling) != (size_t)count * 2)
            return 2;
        for (int ci = 0; ci < count; ci++) {
            const unsigned h = sampling[2 * ci] - '0', v = sampling[2 * ci + 1] - '0';
            if (h < 1 || h > 4 || v < 1 || v > 4)
                return 2;
            if (max_h < h) max_h = h;
            if (max_v < v) max_v = v;
        }
        size = 0;
        for (int ci = 0; ci < count; ci++) {
            const unsigned h = sampling[2 * ci] - '0', v = sampling[2 * ci + 1] - '0';
            const size_t blocks = ((size_t)width * h + max_h * 8 - 1) / (max_h * 8);
            const size_t rows = ((height + max_v * 8 - 1) / (max_v * 8)) * v * 8;
            raw_offsets[ci] = size;
            raw_strides[ci] = (blocks * 8 + 3) * (precision > 8 ? 2 : 1);
            size += rows * raw_strides[ci];
        }
    }
    const int repeats = atoi(args[14]);
    if (profile && repeats < 2) return 2;
    const unsigned icc_size = atoi(args[13]);
    unsigned char *pixels = malloc(size);
    unsigned char *icc = icc_size ? malloc(icc_size) : NULL;
    FILE *in = fopen(args[0], "rb");
    if (!in || !pixels || fread(pixels, 1, size, in) != size || (icc_size && !icc)) {
        if (in) fclose(in);
        free(pixels);
        free(icc);
        return 2;
    }
    fclose(in);
    for (unsigned i = 0; i < icc_size; i++)
        icc[i] = (unsigned char)(i * 37 + i / 7);

    static struct jpeg_compress_struct cinfo;
    static struct diagnostics errors;
    static unsigned char *encoded;
    static unsigned long length;
    cinfo.err = jpeg_std_error(&errors.base);
    errors.base.error_exit = error_exit;
    errors.base.emit_message = emit_message;
    if (setjmp(errors.fatal)) {
        jpeg_destroy_compress(&cinfo);
        free(encoded);
        free(pixels);
        free(icc);
        return 1;
    }

    LARGE_INTEGER start, finish, freq;
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&start);
    for (int repeat = 0; repeat < repeats; repeat++) {
        free(encoded);
        encoded = NULL;
        length = 0;
        jpeg_create_compress(&cinfo);
        jpeg_mem_dest(&cinfo, &encoded, &length);
        cinfo.image_width = width;
        cinfo.image_height = height;
        cinfo.in_color_space = (J_COLOR_SPACE)input_color;
        cinfo.input_components = widths[input_color];
        jpeg_set_defaults(&cinfo);
        jpeg_set_colorspace(&cinfo, (J_COLOR_SPACE)jpeg_color);
        const int baseline = atoi(args[7]);
        jpeg_set_quality(&cinfo, atoi(args[6]), baseline);
        const int custom_scale = atoi(args[12]);
        if (custom_scale >= 0) {
            unsigned int base[64];
            for (unsigned i = 0; i < 64; i++)
                base[i] = (i * 37 + 7) % 231 + 1;
            jpeg_add_quant_table(&cinfo, 2, base, custom_scale, baseline);
            cinfo.comp_info[0].quant_tbl_no = 2;
        }
        const char *sampling = args[8];
        if (strcmp(sampling, "-")) {
            for (int ci = 0; ci < cinfo.num_components; ci++) {
                cinfo.comp_info[ci].h_samp_factor = sampling[ci * 2] - '0';
                cinfo.comp_info[ci].v_samp_factor = sampling[ci * 2 + 1] - '0';
            }
        }
        const int restart = atoi(args[9]);
        if (restart < 0)
            cinfo.restart_in_rows = -restart;
        else
            cinfo.restart_interval = (unsigned)restart;
        cinfo.data_precision = precision;
        if (mode >= 1000)
            jpeg_enable_lossless(&cinfo, mode / 100 % 10, mode % 100);
        cinfo.optimize_coding = mode % 2;
        if (mode == 2 || mode == 5 || mode == 8)
            jpeg_simple_progression(&cinfo);
        jpeg_scan_info script[16];
        if (mode == 3 || mode == 6 || mode == 9) {
            int index = 0;
            for (int ci = 0; ci < cinfo.num_components; ci++) {
                script[index++] = (jpeg_scan_info){1, {ci}, 0, 0, 0, 1};
                script[index++] = (jpeg_scan_info){1, {ci}, 1, 17, 0, 0};
                script[index++] = (jpeg_scan_info){1, {ci}, 18, 63, 0, 0};
                script[index++] = (jpeg_scan_info){1, {ci}, 0, 0, 1, 0};
            }
            cinfo.scan_info = script;
            cinfo.num_scans = index;
        }
        if (mode >= 10 && mode <= 15) {
            const int count = cinfo.num_components;
            const int split = count == 1 || mode < 12 ? 1 : count - 1;
            int index = 0;
            if (split < count) {
                script[index] = (jpeg_scan_info){count - split, {0}, 0, 63, 0, 0};
                for (int ci = split; ci < count; ci++)
                    script[index].component_index[ci - split] = ci;
                index++;
            }
            script[index] = (jpeg_scan_info){split, {0}, 0, 63, 0, 0};
            for (int ci = 0; ci < split; ci++)
                script[index].component_index[ci] = ci;
            cinfo.scan_info = script;
            cinfo.num_scans = index + 1;
        }
        cinfo.dct_method = (J_DCT_METHOD)atoi(args[11]);
        cinfo.smoothing_factor = atoi(args[15]);
        cinfo.arith_code = (mode >= 4 && mode <= 9) || (mode >= 14 && mode <= 15);
        if (mode >= 7 && mode <= 9) {
            for (int i = 0; i < 2; i++) {
                cinfo.arith_dc_L[i] = i + 1;
                cinfo.arith_dc_U[i] = i + 3;
                cinfo.arith_ac_K[i] = i * 9 + 3;
            }
        }
        if (icc_size) {
            cinfo.density_unit = 1;
            cinfo.X_density = 300;
            cinfo.Y_density = 240;
        }
        if (profile && (precision != 8 || mode != 0 || cinfo.dct_method != JDCT_ISLOW ||
                        jpeg_color != JCS_YCbCr || input_color != JCS_RGB))
            ERREXIT(&cinfo, JERR_NOTIMPL);
        cinfo.raw_data_in = raw;
        if (custom_huffman)
            configure_huffman(&cinfo);
        if (strcmp(action, "encode")) {
            jpeg_write_tables(&cinfo);
            if (!strcmp(action, "tables")) {
                jpeg_destroy_compress(&cinfo);
                break;
            }
            free(encoded);
            encoded = NULL;
            length = 0;
            jpeg_mem_dest(&cinfo, &encoded, &length);
        }
        jpeg_start_compress(&cinfo, !strcmp(action, "encode"));
        if (profile)
            install_encode_profile(&cinfo, repeat == 0);
        if (icc_size) {
            static const JOCTET exif[] = "Exif\0\0test";
            static const JOCTET comment[] = "test comment";
            jpeg_write_marker(&cinfo, JPEG_APP0 + 1, exif, sizeof(exif) - 1);
            jpeg_write_marker(&cinfo, JPEG_COM, comment, sizeof(comment) - 1);
            jpeg_write_icc_profile(&cinfo, icc, icc_size);
        }
        while (cinfo.next_scanline < cinfo.image_height) {
            if (raw) {
                JSAMPROW rows8[4][32], *planes8[4];
                J12SAMPROW rows12[4][32], *planes12[4];
                const unsigned lines = cinfo.max_v_samp_factor * 8;
                const unsigned imcu = cinfo.next_scanline / lines;
                for (int ci = 0; ci < cinfo.num_components; ci++) {
                    const unsigned rows = cinfo.comp_info[ci].v_samp_factor * 8;
                    for (unsigned y = 0; y < rows; y++) {
                        unsigned char *sample_row = pixels + raw_offsets[ci] +
                            (imcu * rows + y) * raw_strides[ci];
                        rows8[ci][y] = sample_row;
                        rows12[ci][y] = (J12SAMPROW)sample_row;
                    }
                    planes8[ci] = rows8[ci];
                    planes12[ci] = rows12[ci];
                }
                if (precision == 8)
                    jpeg_write_raw_data(&cinfo, planes8, lines);
                else
                    jpeg12_write_raw_data(&cinfo, planes12, lines);
                continue;
            }
            JSAMPROW row = pixels + cinfo.next_scanline * stride;
            if (precision <= 8) {
                jpeg_write_scanlines(&cinfo, &row, 1);
            } else if (precision <= 12) {
                J12SAMPROW row12 = (J12SAMPROW)row;
                jpeg12_write_scanlines(&cinfo, &row12, 1);
            } else {
                J16SAMPROW row16 = (J16SAMPROW)row;
                jpeg16_write_scanlines(&cinfo, &row16, 1);
            }
        }
        jpeg_finish_compress(&cinfo);
        jpeg_destroy_compress(&cinfo);
    }
    QueryPerformanceCounter(&finish);
    if (repeats > 1)
        printf("%.3f ms/encode (%lu bytes)\n",
               1000.0 * (finish.QuadPart - start.QuadPart) / freq.QuadPart / repeats, length);
    if (profile)
        report_profile(repeats, finish.QuadPart - start.QuadPart, freq.QuadPart);
    FILE *out = fopen(args[1], "wb");
    int status = 2;
    if (out) {
        size_t written = fwrite(encoded, 1, length, out);
        if (fclose(out) == 0 && written == length)
            status = 0;
    }
    free(encoded);
    free(pixels);
    free(icc);
    return status;
}

static void emit_blob(FILE *out, const unsigned char *data, unsigned long length)
{
    for (int i = 0; i < 4; i++)
        fputc((length >> (i * 8)) & 255, out);
    fwrite(data, 1, length, out);
}

static int table_state(char **args)
{
    FILE *out = fopen(args[0], "wb");
    if (!out)
        return 2;
    int precision = atoi(args[1]);
    int optimized = atoi(args[2]);
    struct jpeg_compress_struct encoder;
    struct jpeg_decompress_struct decoder;
    struct jpeg_error_mgr encoder_errors, decoder_errors;
    encoder.err = jpeg_std_error(&encoder_errors);
    decoder.err = jpeg_std_error(&decoder_errors);
    jpeg_create_compress(&encoder);
    jpeg_create_decompress(&decoder);
    encoder.image_width = 19;
    encoder.image_height = 17;
    encoder.in_color_space = JCS_RGB;
    encoder.input_components = 3;
    jpeg_set_defaults(&encoder);
    encoder.data_precision = precision;
    encoder.optimize_coding = optimized;
    if (optimized == 2)
        jpeg_simple_progression(&encoder);
    unsigned char *data = NULL;
    unsigned long size = 0;
    for (int pass = 0; pass < 5; pass++) {
        data = NULL;
        size = 0;
        if (pass == 3) {
            size = 4096;
            data = malloc(size);
            if (!data)
                return 2;
        }
        jpeg_mem_dest(&encoder, &data, &size);
        if (pass == 0 || pass == 1) {
            jpeg_write_tables(&encoder);
            emit_blob(out, data, size);
            jpeg_mem_src(&decoder, data, size);
            if (jpeg_read_header(&decoder, FALSE) != JPEG_HEADER_TABLES_ONLY)
                return 2;
            if (pass == 0) {
                jpeg_suppress_tables(&encoder, TRUE);
                encoder.quant_tbl_ptrs[1]->sent_table = FALSE;
                encoder.ac_huff_tbl_ptrs[0]->sent_table = FALSE;
            }
        } else {
            if (pass == 2) {
                encoder.quant_tbl_ptrs[0]->sent_table = FALSE;
                encoder.dc_huff_tbl_ptrs[1]->sent_table = FALSE;
            }
            if (pass == 3) {
                jpeg_start_compress(&encoder, FALSE);
                jpeg_abort_compress(&encoder);
                free(data);
                continue;
            }
            if (pass == 4)
                jpeg_suppress_tables(&encoder, FALSE);
            jpeg_start_compress(&encoder, FALSE);
            while (encoder.next_scanline < encoder.image_height) {
                JSAMPLE bytes[57];
                J12SAMPLE words[57];
                for (int x = 0; x < 57; x++) {
                    unsigned int sample = x * 53 + encoder.next_scanline * 193 + x * encoder.next_scanline;
                    bytes[x] = sample & 255;
                    words[x] = sample & 4095;
                }
                if (precision == 8) {
                    JSAMPROW row = bytes;
                    jpeg_write_scanlines(&encoder, &row, 1);
                } else {
                    J12SAMPROW row = words;
                    jpeg12_write_scanlines(&encoder, &row, 1);
                }
            }
            jpeg_finish_compress(&encoder);
            emit_blob(out, data, size);
            jpeg_mem_src(&decoder, data, size);
            jpeg_read_header(&decoder, TRUE);
            jpeg_start_decompress(&decoder);
            while (decoder.output_scanline < decoder.output_height) {
                if (precision == 8) {
                    JSAMPLE row[57];
                    JSAMPROW ptr = row;
                    jpeg_read_scanlines(&decoder, &ptr, 1);
                    for (int x = 0; x < 57; x++)
                        word(out, row[x]);
                } else {
                    J12SAMPLE row[57];
                    J12SAMPROW ptr = row;
                    jpeg12_read_scanlines(&decoder, &ptr, 1);
                    for (int x = 0; x < 57; x++)
                        word(out, row[x]);
                }
            }
            if (pass == 2)
                jpeg_abort_decompress(&decoder);
            else
                jpeg_finish_decompress(&decoder);
        }
        free(data);
    }
    jpeg_destroy_decompress(&decoder);
    jpeg_destroy_compress(&encoder);
    return fclose(out) != 0;
}

struct hook_context {
    FILE *out;
    int restart_action;
};

static int source_byte(j_decompress_ptr cinfo)
{
    if (cinfo->src->bytes_in_buffer == 0 && !(*cinfo->src->fill_input_buffer)(cinfo))
        ERREXIT(cinfo, JERR_CANT_SUSPEND);
    cinfo->src->bytes_in_buffer--;
    return *cinfo->src->next_input_byte++;
}

static boolean inspect_marker(j_decompress_ptr cinfo)
{
    struct hook_context *context = cinfo->client_data;
    int length = source_byte(cinfo) << 8;
    length += source_byte(cinfo) - 2;
    word(context->out, cinfo->unread_marker);
    word(context->out, length);
    while (length-- > 0)
        word(context->out, source_byte(cinfo));
    return TRUE;
}

static boolean inspect_restart(j_decompress_ptr cinfo, int desired)
{
    struct hook_context *context = cinfo->client_data;
    if (context->restart_action == 3) {
        for (;;) {
            int marker = cinfo->unread_marker;
            word(context->out, marker);
            word(context->out, desired);
            if (marker == JPEG_RST0 + desired) {
                cinfo->unread_marker = 0;
                return TRUE;
            }
            if (marker < JPEG_RST0 || marker >= JPEG_RST0 + 8)
                return TRUE;
            do {
                while (source_byte(cinfo) != 0xff) {}
                do {
                    marker = source_byte(cinfo);
                } while (marker == 0xff);
            } while (marker == 0);
            cinfo->unread_marker = marker;
        }
    }
    word(context->out, cinfo->unread_marker);
    word(context->out, desired);
    if (context->restart_action == 1)
        cinfo->unread_marker = 0;
    else if (context->restart_action == 0)
        return jpeg_resync_to_restart(cinfo, desired);
    return TRUE;
}

static void quiet_message(j_common_ptr cinfo, int level)
{
    (void)cinfo;
    (void)level;
}

static int decoder_hooks(char **args)
{
    FILE *in = fopen(args[0], "rb");
    FILE *out = fopen(args[1], "wb");
    if (!in || !out)
        return 2;
    struct jpeg_decompress_struct cinfo;
    struct jpeg_error_mgr errors;
    struct hook_context context = { out, atoi(args[2]) };
    cinfo.err = jpeg_std_error(&errors);
    cinfo.err->emit_message = quiet_message;
    jpeg_create_decompress(&cinfo);
    cinfo.client_data = &context;
    jpeg_stdio_src(&cinfo, in);
    cinfo.src->resync_to_restart = inspect_restart;
    jpeg_save_markers(&cinfo, JPEG_APP0, 1);
    jpeg_save_markers(&cinfo, JPEG_APP0 + 2, 3);
    jpeg_save_markers(&cinfo, JPEG_APP0 + 14, 1);
    jpeg_save_markers(&cinfo, JPEG_COM, 65535);
    jpeg_save_markers(&cinfo, JPEG_APP0 + 1, 8);
    jpeg_set_marker_processor(&cinfo, JPEG_APP0 + 1, inspect_marker);
    if (atoi(args[3]))
        jpeg_set_marker_processor(&cinfo, JPEG_APP0 + 14, inspect_marker);
    jpeg_read_header(&cinfo, TRUE);
    cinfo.buffered_image = TRUE;
    jpeg_start_decompress(&cinfo);
    while (jpeg_consume_input(&cinfo) != JPEG_REACHED_EOI) {}
    jpeg_start_output(&cinfo, cinfo.input_scan_number);
    word(out, 0xffff);
    for (jpeg_saved_marker_ptr marker = cinfo.marker_list; marker; marker = marker->next) {
        word(out, marker->marker);
        word(out, marker->original_length);
        word(out, marker->data_length);
        for (unsigned int i = 0; i < marker->data_length; i++)
            word(out, marker->data[i]);
    }
    word(out, 0xffff);
    size_t stride = (size_t)cinfo.output_width * cinfo.output_components;
    void *row = malloc(stride * sizeof(J12SAMPLE));
    if (!row)
        return 2;
    while (cinfo.output_scanline < cinfo.output_height) {
        if (cinfo.data_precision <= 8) {
            JSAMPROW samples = row;
            jpeg_read_scanlines(&cinfo, &samples, 1);
            for (size_t x = 0; x < stride; x++)
                word(out, samples[x]);
        } else {
            J12SAMPROW samples = row;
            jpeg12_read_scanlines(&cinfo, &samples, 1);
            for (size_t x = 0; x < stride; x++)
                word(out, samples[x]);
        }
    }
    jpeg_finish_output(&cinfo);
    jpeg_finish_decompress(&cinfo);
    free(row);
    jpeg_destroy_decompress(&cinfo);
    fclose(in);
    return fclose(out) != 0;
}

static int write_coefficients(char **args)
{
    FILE *in = fopen(args[0], "rb");
    FILE *out = fopen(args[1], "wb");
    if (!in || !out)
        return 2;
    struct jpeg_decompress_struct input;
    struct jpeg_compress_struct output;
    struct jpeg_error_mgr input_errors, output_errors;
    input.err = jpeg_std_error(&input_errors);
    output.err = jpeg_std_error(&output_errors);
    jpeg_create_decompress(&input);
    jpeg_create_compress(&output);
    jpeg_stdio_src(&input, in);
    jpeg_stdio_dest(&output, out);
    jpeg_read_header(&input, TRUE);
    jvirt_barray_ptr *arrays = jpeg_read_coefficients(&input);
    jpeg_copy_critical_parameters(&input, &output);
    output.optimize_coding = atoi(args[2]);
    output.arith_code = atoi(args[3]);
    output.restart_in_rows = atoi(args[4]);
    if (atoi(args[5]))
        jpeg_simple_progression(&output);
    if (atoi(args[6])) {
        for (int c = 0; c < input.num_components; c++) {
            jpeg_component_info *component = &input.comp_info[c];
            for (JDIMENSION y = 0; y < component->height_in_blocks; y++) {
                JBLOCKARRAY row = (*input.mem->access_virt_barray)(
                    (j_common_ptr)&input, arrays[c], y, 1, TRUE);
                for (JDIMENSION x = 0; x < component->width_in_blocks; x++) {
                    memset(row[0][x], 0, sizeof(JBLOCK));
                    row[0][x][0] = (int)((x * 13 + y * 17 + c * 11) % 101) - 50;
                    row[0][x][1] = (int)((x * 5 + y * 7 + c * 3) % 31) - 15;
                    row[0][x][63] = (int)((x * 7 + y * 5 + c * 13) % 17) - 8;
                }
            }
        }
    }
    jpeg_write_coefficients(&output, arrays);
    jpeg_write_marker(&output, JPEG_COM, (const JOCTET *)"coefficient oracle", 18);
    jpeg_finish_compress(&output);
    jpeg_finish_decompress(&input);
    jpeg_destroy_compress(&output);
    jpeg_destroy_decompress(&input);
    fclose(in);
    return fclose(out) != 0;
}

static int replace_palette(char **args)
{
    FILE *in = fopen(args[0], "rb");
    FILE *out = fopen(args[1], "wb");
    if (!in || !out)
        return 2;
    struct jpeg_decompress_struct cinfo;
    struct jpeg_error_mgr errors;
    cinfo.err = jpeg_std_error(&errors);
    jpeg_create_decompress(&cinfo);
    jpeg_stdio_src(&cinfo, in);
    jpeg_read_header(&cinfo, TRUE);
    cinfo.buffered_image = TRUE;
    cinfo.quantize_colors = TRUE;
    cinfo.enable_external_quant = TRUE;
    cinfo.dither_mode = atoi(args[2]);
    jpeg_start_decompress(&cinfo);
    while (jpeg_consume_input(&cinfo) != JPEG_REACHED_EOI) {}
    void *row = malloc(cinfo.output_width * sizeof(J12SAMPLE));
    if (!row)
        return 2;
    for (int i = 0; i < 3; i++) {
        const int colors = i == 1 ? 61 : (i == 2 ? 17 : 37);
        set_external_palette(&cinfo, colors);
        /* Reorder entries to verify that the old inverse map is discarded. */
        for (int c = 0; c < 3; c++)
            for (int x = 0; x < colors / 2; x++) {
                int opposite = colors - x - 1;
                if (i != 1)
                    continue;
                if (cinfo.data_precision <= 8) {
                    JSAMPROW samples = cinfo.colormap[c];
                    JSAMPLE temp = samples[x];
                    samples[x] = samples[opposite];
                    samples[opposite] = temp;
                } else {
                    J12SAMPROW samples = ((J12SAMPARRAY)cinfo.colormap)[c];
                    J12SAMPLE temp = samples[x];
                    samples[x] = samples[opposite];
                    samples[opposite] = temp;
                }
            }
        jpeg_new_colormap(&cinfo);
        jpeg_start_output(&cinfo, cinfo.input_scan_number);
        word(out, cinfo.actual_number_of_colors);
        for (int c = 0; c < 3; c++)
            for (int x = 0; x < colors; x++)
                word(out, cinfo.data_precision <= 8 ? cinfo.colormap[c][x] :
                     ((J12SAMPARRAY)cinfo.colormap)[c][x]);
        while (cinfo.output_scanline < cinfo.output_height) {
            if (cinfo.data_precision <= 8) {
                JSAMPROW samples = row;
                jpeg_read_scanlines(&cinfo, &samples, 1);
                for (JDIMENSION x = 0; x < cinfo.output_width; x++)
                    word(out, samples[x]);
            } else {
                J12SAMPROW samples = row;
                jpeg12_read_scanlines(&cinfo, &samples, 1);
                for (JDIMENSION x = 0; x < cinfo.output_width; x++)
                    word(out, samples[x]);
            }
        }
        jpeg_finish_output(&cinfo);
    }
    jpeg_finish_decompress(&cinfo);
    free(row);
    jpeg_destroy_decompress(&cinfo);
    fclose(in);
    return fclose(out) != 0;
}

static int dimensions(char **args)
{
    if (!strcmp(args[0], "compress")) {
        struct jpeg_compress_struct cinfo;
        struct jpeg_error_mgr errors;
        cinfo.err = jpeg_std_error(&errors);
        jpeg_create_compress(&cinfo);
        cinfo.image_width = strtoul(args[1], NULL, 10);
        cinfo.image_height = strtoul(args[2], NULL, 10);
        cinfo.input_components = 1;
        cinfo.in_color_space = JCS_GRAYSCALE;
        jpeg_set_defaults(&cinfo);
        if (atoi(args[3]))
            jpeg_enable_lossless(&cinfo, 1, 0);
        jpeg_calc_jpeg_dimensions(&cinfo);
        printf("%u %u %d %d\n", cinfo.jpeg_width, cinfo.jpeg_height,
               cinfo.min_DCT_h_scaled_size, cinfo.min_DCT_v_scaled_size);
        jpeg_destroy_compress(&cinfo);
        return 0;
    }
    struct jpeg_decompress_struct cinfo;
    struct jpeg_error_mgr errors;
    FILE *in = fopen(args[1], "rb");
    if (!in)
        return 2;
    cinfo.err = jpeg_std_error(&errors);
    jpeg_create_decompress(&cinfo);
    jpeg_stdio_src(&cinfo, in);
    jpeg_read_header(&cinfo, TRUE);
    cinfo.scale_num = strtoul(args[2], NULL, 10);
    cinfo.scale_denom = strtoul(args[3], NULL, 10);
    if (!strcmp(args[0], "core")) {
        jpeg_core_output_dimensions(&cinfo);
    } else {
        if (atoi(args[4]) >= 0)
            cinfo.out_color_space = (J_COLOR_SPACE)atoi(args[4]);
        cinfo.do_fancy_upsampling = atoi(args[5]);
        cinfo.quantize_colors = atoi(args[6]);
        jpeg_calc_output_dimensions(&cinfo);
        printf("%d %d %d\n", cinfo.out_color_components, cinfo.output_components,
               cinfo.rec_outbuf_height);
    }
    printf("%u %u %d %d\n", cinfo.output_width, cinfo.output_height,
           cinfo.min_DCT_h_scaled_size, cinfo.min_DCT_v_scaled_size);
    for (int i = 0; i < cinfo.num_components; i++) {
        const jpeg_component_info *c = &cinfo.comp_info[i];
        printf("%d %d %u %u\n", c->DCT_h_scaled_size, c->DCT_v_scaled_size,
               c->downsampled_width, c->downsampled_height);
    }
    jpeg_destroy_decompress(&cinfo);
    fclose(in);
    return 0;
}

int main(int argc, char **argv)
{
    if (argc == 5 && !strcmp(argv[1], "table-state"))
        return table_state(argv + 2);
    if (argc == 6 && !strcmp(argv[1], "decoder-hooks"))
        return decoder_hooks(argv + 2);
    if (argc == 9 && !strcmp(argv[1], "write-coefficients"))
        return write_coefficients(argv + 2);
    if (argc == 5 && !strcmp(argv[1], "replace-palette"))
        return replace_palette(argv + 2);
    if ((argc == 6 || argc == 9) && !strcmp(argv[1], "dimensions"))
        return dimensions(argv + 2);
    const int profile = getenv("LX_JPEG_PROFILE") != NULL;
    if (argc == 18 && (!strcmp(argv[1], "encode") || !strcmp(argv[1], "tables") ||
                       !strcmp(argv[1], "abbreviated")))
        return encode_file(argv + 2, profile, argv[1]);
    if (argc == 4 && !strcmp(argv[1], "bench"))
        return benchmark(argv[2], strtoul(argv[3], NULL, 10), profile);
    int coeff = argc == 4 && !strcmp(argv[1], "coeff");
    int trace = argc == 9 && !strcmp(argv[1], "paths");
    int force12 = (argc >= 9 && argc <= 12) && !strcmp(argv[1], "pixels12");
    int pix = ((argc >= 9 && argc <= 12) && !strcmp(argv[1], "pixels")) ||
              trace || force12;
    char **region = (argc == 14 || argc == 15) && !strcmp(argv[1], "region")
                    ? argv + 10 : NULL;
    int suspending = argc == 11 && !strcmp(argv[1], "buffered-stream");
    size_t prefix = argc == 12 && !strcmp(argv[1], "buffered-prefix") ? strtoul(argv[11], NULL, 10) : 0;
    int scan = (argc == 11 && (!strcmp(argv[1], "buffered") || suspending)) || prefix ? atoi(argv[10]) : 0;
    int dither = (pix || region || scan != 0) && argc >= 10 ? atoi(argv[9]) : -1;
    int colors = pix && argc >= 11 ? atoi(argv[10]) : 0;
    int external = pix && argc == 12 && !strcmp(argv[11], "external");
    int two_pass = colors < 0;
    colors = pix && argc >= 11 ? abs(colors) : -1;
    if (region && argc == 15) {
        colors = atoi(argv[14]);
        two_pass = colors < 0;
        colors = abs(colors);
    }
    int raw = argc == 7 && !strcmp(argv[1], "raw") ? 8 :
              argc == 7 && !strcmp(argv[1], "raw12") ? 12 :
              argc == 7 && !strcmp(argv[1], "raw-imcu") ? 108 :
              argc == 7 && !strcmp(argv[1], "raw-imcu12") ? 112 : 0;
    int gen = argc == 17 && !strcmp(argv[1], "gen");
    if (!coeff && !pix && !gen && !region && scan == 0 && !raw) {
        fprintf(stderr,
                "bench INPUT REPEATS\n"
                "coeff INPUT OUTPUT\n"
                "pixels|pixels12|paths INPUT OUTPUT DCT FANCY SCALE_NUM SCALE_DENOM OUT_COLOR [DITHER [SIGNED_COLORS [external]]]\n"
                "region INPUT OUTPUT DCT FANCY SCALE_NUM SCALE_DENOM OUT_COLOR DITHER "
                "X WIDTH SKIP|- ROWS [SIGNED_COLORS]\n"
                "buffered|buffered-stream INPUT OUTPUT DCT FANCY SCALE_NUM SCALE_DENOM OUT_COLOR DITHER SIGNED_SCAN\n"
                "buffered-prefix INPUT OUTPUT DCT FANCY SCALE_NUM SCALE_DENOM OUT_COLOR DITHER SIGNED_SCAN BYTES\n"
                "raw|raw12 INPUT OUTPUT DCT SCALE_NUM SCALE_DENOM\n"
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
    int result = gen ? generate(out, argv + 3) : decode(in, out, coeff, argv + 4, trace, force12, dither, colors, two_pass, external, region, scan, raw, suspending, prefix);
    int failed = ferror(out);
    if (fclose(out) || failed)
        result = 2;
    if (in)
        fclose(in);
    return result;
}





