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

static void cr3_preview(FILE *out, int index, int rc, const libraw_thumbnail_t *thumbnail)
{
    char path[96];
    if (rc) {
        snprintf(path, sizeof path, "%d.%d", index, rc);
        field(out, "preview", path, NULL, 0);
    } else {
        snprintf(path, sizeof path, "%d.0.%u.%u.%u.%u", index, thumbnail->tformat,
                 thumbnail->twidth, thumbnail->theight, thumbnail->tcolors);
        field(out, "preview", path, thumbnail->thumb, thumbnail->tlength);
    }
}

int main(int argc, char **argv)
{
    if (argc != 6 || (strcmp(argv[1], "full") && strcmp(argv[1], "crx-track")
                       && strcmp(argv[1], "crx-mosaic") && strcmp(argv[1], "cr3-previews"))) {
        fprintf(stderr, "usage: archive_dump full|crx-track|crx-mosaic|cr3-previews input output workers shot_select\n");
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

    if (!strcmp(argv[1], "crx-mosaic")) {
        FILE *input = fopen(argv[2], "rb");
        long size = -1;
        if (input && !fseek(input, 0, SEEK_END)) {
            size = ftell(input);
            rewind(input);
        }
        void *bytes = size > 0 ? malloc((size_t)size) : NULL;
        int complete = bytes && fread(bytes, 1, (size_t)size, input) == (size_t)size;
        if (input)
            fclose(input);
        double begin = omp_get_wtime();
        int rc = complete ? libraw_open_buffer(raw, bytes, (size_t)size) : -1;
        double open_seconds = omp_get_wtime() - begin;
        begin = omp_get_wtime();
        if (!rc && !strcmp(libraw_unpack_function_name(raw), "crxLoadRaw()"))
            rc = libraw_unpack(raw);
        double unpack_seconds = omp_get_wtime() - begin;
        complete = !rc && raw->rawdata.raw_image;
        if (complete) {
            fprintf(out, "CRX mosaic %u %u %u\n", raw->rawdata.sizes.raw_width,
                    raw->rawdata.sizes.raw_height, raw->color.maximum);
            complete = pixels(out, &raw->rawdata);
        } else if (rc == LIBRAW_REQUEST_FOR_NONEXISTENT_IMAGE) {
            fprintf(out, "CRX unpack status %d\n", rc);
            complete = 1;
        } else {
            fprintf(stderr, "expected a CRX mosaic, status %d\n", rc);
        }
        libraw_close(raw);
        free(bytes);
        if (ferror(out))
            complete = 0;
        if (fclose(out))
            complete = 0;
        printf("%.9f %.9f\n", open_seconds, unpack_seconds);
        return complete ? 0 : 2;
    }

    double begin = omp_get_wtime();
    int rc = libraw_open_file(raw, argv[2]);
    double open_seconds = omp_get_wtime() - begin;
    if (!strcmp(argv[1], "cr3-previews")) {
        int complete = !rc && !strcmp(libraw_unpack_function_name(raw), "crxLoadRaw()");
        if (complete) {
            fputs("CR3 previews 1\n", out);
            field(out, "metadata", "xmp", raw->idata.xmpdata, raw->idata.xmplen);
            write_libraw_gps_info_t(out, "gps", &raw->other.parsed_gps);
            field(out, "canon", "model_id", &raw->lens.makernotes.CamID,
                  sizeof raw->lens.makernotes.CamID);
            field(out, "exposure", "iso", &raw->other.iso_speed, sizeof raw->other.iso_speed);
            field(out, "exposure", "shutter", &raw->other.shutter, sizeof raw->other.shutter);
            field(out, "exposure", "aperture", &raw->other.aperture, sizeof raw->other.aperture);
            field(out, "exposure", "focal_length", &raw->other.focal_len, sizeof raw->other.focal_len);
            const int count = raw->thumbs_list.thumbcount;
            for (int i = 0; i < count && i < LIBRAW_THUMBNAIL_MAXCOUNT; ++i) {
                char path[96];
                const libraw_thumbnail_item_t *item = &raw->thumbs_list.thumblist[i];
                snprintf(path, sizeof path, "%d.%lld.%u.%u.%u", i, (long long)item->toffset,
                         item->tlength, item->twidth, item->theight);
                field(out, "item", path, NULL, 0);
            }
            rc = libraw_unpack_thumb(raw);
            cr3_preview(out, -1, rc, &raw->thumbnail);
            for (int i = 0; i < count && i < LIBRAW_THUMBNAIL_MAXCOUNT; ++i) {
                raw->progress_flags &= ~LIBRAW_PROGRESS_THUMB_LOAD;
                raw->thumbnail.tcolors = 0;
                rc = libraw_unpack_thumb_ex(raw, i);
                cr3_preview(out, i, rc, &raw->thumbnail);
            }
        }
        libraw_close(raw);
        if (ferror(out))
            complete = 0;
        if (fclose(out))
            complete = 0;
        return complete ? 0 : 2;
    }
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
