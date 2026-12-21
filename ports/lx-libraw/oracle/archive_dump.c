#include <libraw/libraw.h>
#include <omp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int dump_crx_track(FILE *out, libraw_data_t *raw);

static void field(FILE *out, const char *path, const char *name,
                  const void *data, size_t size)
{
    fprintf(out, "%s.%s %zu\n", path, name, size);
    if (size)
        fwrite(data, 1, size, out);
    fputc('\n', out);
}

static void write_string_list(FILE *out, const char *path, const char *name, char **list)
{
    size_t count = 0;
    if (list)
        while (list[count])
            ++count;
    field(out, path, name, &count, sizeof count);
    for (size_t i = 0; i < count; ++i)
        field(out, path, name, list[i], strlen(list[i]) + 1);
}

#include "metadata_fields.h"

static void status(FILE *out, const char *name, int code)
{
    field(out, "status", name, &code, sizeof code);
}

static int pixels(FILE *out, const libraw_rawdata_t *data)
{
    const unsigned char *rows = NULL;
    const char *name = NULL;
    size_t sample_bytes = 0;
#define PIXEL_TYPE(member, type) \
    if (data->member) { \
        rows = (const unsigned char *)data->member; \
        name = type; \
        sample_bytes = sizeof *data->member; \
    }
    PIXEL_TYPE(raw_image, "u16x1")
    else PIXEL_TYPE(color3_image, "u16x3")
    else PIXEL_TYPE(color4_image, "u16x4")
    else PIXEL_TYPE(float_image, "f32x1")
    else PIXEL_TYPE(float3_image, "f32x3")
    else PIXEL_TYPE(float4_image, "f32x4")
#undef PIXEL_TYPE
    if (!rows) {
        field(out, "pixels", "none", NULL, 0);
        return 1;
    }
    const size_t row_size = sample_bytes * data->sizes.raw_width;
    const size_t pitch = data->sizes.raw_pitch ? data->sizes.raw_pitch : row_size;
    if (pitch < row_size) {
        fprintf(stderr, "Unpacked pitch %zu is smaller than row size %zu\n", pitch, row_size);
        return 0;
    }
    fprintf(out, "pixels.%s %zu\n", name, row_size * data->sizes.raw_height);
    for (size_t r = 0; r < data->sizes.raw_height; ++r)
        fwrite(rows + r * pitch, 1, row_size, out);
    fputc('\n', out);
    return 1;
}

int main(int argc, char **argv)
{
    if (argc != 6 || (strcmp(argv[1], "full") && strcmp(argv[1], "crx-track"))) {
        fprintf(stderr, "usage: archive_dump full|crx-track input output workers shot_select\n");
        return 2;
    }
    FILE *out = fopen(argv[3], "wb");
    if (!out)
        return 2;
    omp_set_dynamic(0);
    omp_set_num_threads(atoi(argv[4]));
    libraw_data_t *raw = libraw_init(0);
    if (!raw) {
        fclose(out);
        return 2;
    }
    raw->rawparams.shot_select = (unsigned)strtoul(argv[5], NULL, 10);
    raw->rawparams.use_rawspeed = 0;
    raw->rawparams.use_dngsdk = 0;

    double begin = omp_get_wtime();
    int rc = libraw_open_file(raw, argv[2]);
    double open_seconds = omp_get_wtime() - begin;
    if (!strcmp(argv[1], "crx-track")) {
        if (rc)
            fprintf(out, "open %d\n", rc);
        else if (!dump_crx_track(out, raw))
            fputs("no crx track\n", out);
        libraw_close(raw);
        return fclose(out) == 0 ? 0 : 2;
    }

    double unpack_seconds = 0;
    double image_seconds = 0;
    int complete = 1;
    fputs("LXLIBRAW 1\n", out);
    status(out, "open", rc);
    if (!rc) {
        libraw_decoder_info_t decoder = {0};
        if (libraw_get_decoder_info(raw, &decoder) == 0 && decoder.decoder_name) {
            field(out, "open", "decoder", decoder.decoder_name, strlen(decoder.decoder_name));
            field(out, "open", "decoder_flags", &decoder.decoder_flags, sizeof decoder.decoder_flags);
        }
        write_libraw_data_t(out, "open", raw);

        begin = omp_get_wtime();
        rc = libraw_unpack(raw);
        unpack_seconds = omp_get_wtime() - begin;
        status(out, "unpack", rc);
        if (!rc) {
            write_libraw_data_t(out, "unpack", raw);
            complete = pixels(out, &raw->rawdata);
            begin = omp_get_wtime();
            rc = libraw_raw2image(raw);
            image_seconds = omp_get_wtime() - begin;
            status(out, "raw2image", rc);
            if (!rc) {
                write_libraw_data_t(out, "raw2image", raw);
                const size_t size = (size_t)raw->sizes.iwidth * raw->sizes.iheight * sizeof *raw->image;
                field(out, "image", "u16x4", raw->image, size);
            }
        }

        rc = libraw_unpack_thumb(raw);
        status(out, "thumbnail", rc);
        if (!rc)
            write_libraw_thumbnail_t(out, "thumbnail", &raw->thumbnail);
        const int count = raw->thumbs_list.thumbcount;
        for (int i = 0; i < count && i < LIBRAW_THUMBNAIL_MAXCOUNT; ++i) {
            char path[48];
            snprintf(path, sizeof path, "thumbnail[%d]", i);
            rc = libraw_unpack_thumb_ex(raw, i);
            field(out, path, "status", &rc, sizeof rc);
            if (!rc)
                write_libraw_thumbnail_t(out, path, &raw->thumbnail);
        }
    }
    libraw_close(raw);
    if (ferror(out))
        complete = 0;
    if (fclose(out))
        complete = 0;
    printf("%.9f %.9f %.9f\n", open_seconds, unpack_seconds, image_seconds);
    return complete ? 0 : 2;
}
