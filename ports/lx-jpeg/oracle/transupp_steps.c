/* Drive the libjpeg and transupp phases independently against libjpeg-8.dll. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <jpeglib.h>
#include "transupp.h"

static void fail(j_common_ptr info)
{
    char message[JMSG_LENGTH_MAX];
    (*info->err->format_message)(info, message);
    fprintf(stderr, "%s\n", message);
    exit(1);
}

static void discard_message(j_common_ptr info) { (void)info; }

int main(int argc, char **argv)
{
    if (argc != 9 && argc != 11)
        return 2;
    FILE *input = fopen(argv[1], "rb");
    FILE *output = fopen(argv[2], "wb");
    if (!input || !output)
        return 2;

    struct jpeg_decompress_struct src;
    struct jpeg_compress_struct dst;
    struct jpeg_error_mgr src_error, dst_error;
    src.err = jpeg_std_error(&src_error);
    dst.err = jpeg_std_error(&dst_error);
    src_error.error_exit = dst_error.error_exit = fail;
    src_error.output_message = dst_error.output_message = discard_message;
    jpeg_create_decompress(&src);
    jpeg_create_compress(&dst);

    jpeg_transform_info transform = { 0 };
    transform.transform = (JXFORM_CODE)atoi(argv[3]);
    transform.perfect = atoi(argv[4]);
    transform.trim = atoi(argv[5]);
    transform.force_grayscale = atoi(argv[6]);
    JCOPY_OPTION copy = (JCOPY_OPTION)atoi(argv[7]);
    if (strcmp(argv[8], "-") && !jtransform_parse_crop_spec(&transform, argv[8]))
        return 2;
    jpeg_stdio_src(&src, input);
    jcopy_markers_setup(&src, copy);
    jpeg_read_header(&src, TRUE);
    if (argc == 11) {
        src.scale_num = (unsigned int)atoi(argv[9]);
        src.scale_denom = (unsigned int)atoi(argv[10]);
    }
    printf("header %d %d\n", jpeg_has_multiple_scans(&src), jpeg_input_complete(&src));
    if (!jtransform_request_workspace(&src, &transform)) {
        puts("imperfect");
    } else {
        printf("workspace %u %u %d %d %u %u\n",
               transform.output_width, transform.output_height, transform.iMCU_sample_width,
               transform.iMCU_sample_height, transform.x_crop_offset, transform.y_crop_offset);
        jvirt_barray_ptr *src_blocks = jpeg_read_coefficients(&src);
        printf("coefficients %d\n", jpeg_input_complete(&src));
        jpeg_copy_critical_parameters(&src, &dst);
        jvirt_barray_ptr *dst_blocks = jtransform_adjust_parameters(&src, &dst, src_blocks, &transform);
        printf("parameters %u %u %d %d\n", dst.jpeg_width, dst.jpeg_height, dst.data_precision, dst.num_components);
        for (int i = 0; i < dst.num_components; ++i) {
            jpeg_component_info *component = &dst.comp_info[i];
            printf("%d %d %d %d\n", component->component_id, component->h_samp_factor,
                   component->v_samp_factor, component->quant_tbl_no);
        }
        for (int i = 0; i < NUM_QUANT_TBLS; ++i) {
            if (dst.quant_tbl_ptrs[i]) {
                printf("table %d", i);
                for (int j = 0; j < DCTSIZE2; ++j)
                    printf(" %u", dst.quant_tbl_ptrs[i]->quantval[j]);
                putchar('\n');
            }
        }
        jpeg_stdio_dest(&dst, output);
        jpeg_write_coefficients(&dst, dst_blocks);
        jcopy_markers_execute(&src, &dst, copy);
        jtransform_execute_transform(&src, &dst, src_blocks, &transform);
        jpeg_finish_compress(&dst);
        jpeg_finish_decompress(&src);
    }

    jpeg_destroy_compress(&dst);
    jpeg_destroy_decompress(&src);
    fclose(input);
    fclose(output);
    return 0;
}
