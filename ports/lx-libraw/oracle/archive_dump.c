#include <libraw/libraw.h>
#include <omp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#include <windows.h>
#endif

int dump_crx_track(FILE *out, libraw_data_t *raw);
void dump_process_histogram(FILE *out, libraw_data_t *raw);

static double sensor_time(void)
{
#ifdef _WIN32
    LARGE_INTEGER frequency, counter;
    if (QueryPerformanceFrequency(&frequency) && QueryPerformanceCounter(&counter))
        return (double)counter.QuadPart / (double)frequency.QuadPart;
#endif
    return omp_get_wtime();
}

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

#define PROJECT(path, value, member) field(out, path, #member, &(value)->member, sizeof (value)->member)
#define PROJECT_TEXT(path, value, member) field(out, path, #member, (value)->member, strlen((value)->member))

static void import_color(FILE *out, const char *path, const libraw_colordata_t *color)
{
    PROJECT(path, color, cam_mul);
    PROJECT(path, color, pre_mul);
    PROJECT(path, color, rgb_cam);
    PROJECT(path, color, cam_xyz);
    PROJECT(path, color, black);
    field(out, path, "cblack", color->cblack, 4 * sizeof color->cblack[0]);
    PROJECT(path, color, black_stat);
    PROJECT(path, color, maximum);
    PROJECT(path, color, linear_max);
    PROJECT(path, color, raw_bps);
    PROJECT(path, color, WB_Coeffs);
    PROJECT(path, color, WBCT_Coeffs);
}

static void import_bitmap(FILE *out, libraw_data_t *raw, const char *path)
{
    int rc = libraw_raw2image(raw);
    status(out, path, rc);
    if (!rc) {
        write_libraw_image_sizes_t(out, path, &raw->sizes);
        const size_t size = (size_t)raw->sizes.iwidth * raw->sizes.iheight * sizeof *raw->image;
        field(out, path, "u16x4", raw->image, size);
    }
}

static void cr3_import(FILE *out, libraw_data_t *raw, int rc)
{
    fputs("CR3 import 1\n", out);
    status(out, "open", rc);
    if (rc)
        return;
    write_libraw_image_sizes_t(out, "open.sizes", &raw->sizes);
    write_libraw_iparams_t(out, "open.idata", &raw->idata);
    import_color(out, "open.color", &raw->color);
    PROJECT("canon", &raw->makernotes.canon, ColorDataVer);
    PROJECT("canon", &raw->makernotes.canon, ColorDataSubVer);
    PROJECT("canon", &raw->makernotes.canon, AverageBlackLevel);
    PROJECT("canon", &raw->makernotes.canon, ChannelBlackLevel);
    PROJECT("canon", &raw->makernotes.canon, NormalWhiteLevel);
    PROJECT("canon", &raw->makernotes.canon, SpecularWhiteLevel);
    PROJECT("canon", &raw->makernotes.canon, SensorWidth);
    PROJECT("canon", &raw->makernotes.canon, SensorHeight);
    write_libraw_area_t(out, "canon.DefaultCropAbsolute", &raw->makernotes.canon.DefaultCropAbsolute);
    const libraw_canon_makernotes_t *canon = &raw->makernotes.canon;
    PROJECT("canon", canon, Quality);
    PROJECT("canon", canon, RecordMode);
    PROJECT("canon", canon, SRAWQuality);
    PROJECT("canon", canon, wbi);
    PROJECT("canon", canon, ISOgain);
    PROJECT("canon", canon, RF_lensID);
    PROJECT("canon", canon, AutoLightingOptimizer);
    PROJECT("canon", canon, HighlightTonePriority);
    PROJECT("canon", canon, CanonLog);
    PROJECT("canon", canon, multishot);
    PROJECT("canon", canon, AFMicroAdjMode);
    PROJECT("canon", canon, AFMicroAdjValue);
    const libraw_shootinginfo_t *shooting = &raw->shootinginfo;
    PROJECT("shooting", shooting, DriveMode);
    PROJECT("shooting", shooting, FocusMode);
    PROJECT("shooting", shooting, MeteringMode);
    PROJECT("shooting", shooting, AFPoint);
    PROJECT("shooting", shooting, ExposureMode);
    PROJECT("shooting", shooting, ExposureProgram);
    PROJECT("shooting", shooting, ImageStabilization);
    PROJECT_TEXT("shooting", shooting, BodySerial);
    PROJECT_TEXT("shooting", shooting, InternalBodySerial);
    const libraw_lensinfo_t *lens = &raw->lens;
    PROJECT_TEXT("lens", lens, LensMake);
    PROJECT_TEXT("lens", lens, Lens);
    PROJECT_TEXT("lens", lens, LensSerial);
    PROJECT("lens", lens, FocalLengthIn35mmFormat);
    PROJECT("lens", lens, MinFocal);
    PROJECT("lens", lens, MaxFocal);
    PROJECT("lens", lens, MaxAp4MinFocal);
    PROJECT("lens", lens, MaxAp4MaxFocal);
    PROJECT("lens", lens, EXIF_MaxAp);
    PROJECT_TEXT("lens.makernotes", &lens->makernotes, Lens);
    PROJECT("lens.makernotes", &lens->makernotes, FocalType);
    PROJECT("lens.makernotes", &lens->makernotes, FocalUnits);
    PROJECT("lens.makernotes", &lens->makernotes, MinFocal);
    PROJECT("lens.makernotes", &lens->makernotes, MaxFocal);
    PROJECT("lens.makernotes", &lens->makernotes, CurFocal);
    PROJECT("lens.makernotes", &lens->makernotes, MaxAp);
    PROJECT("lens.makernotes", &lens->makernotes, MinAp);
    PROJECT("lens.makernotes", &lens->makernotes, CurAp);
    PROJECT("other", &raw->other, iso_speed);
    PROJECT("other", &raw->other, shutter);
    PROJECT("other", &raw->other, aperture);
    PROJECT("other", &raw->other, focal_len);
    PROJECT("other", &raw->other, shot_order);
    PROJECT_TEXT("other", &raw->other, desc);
    PROJECT_TEXT("other", &raw->other, artist);
    rc = libraw_unpack(raw);
    status(out, "unpack", rc);
    if (rc)
        return;
    write_libraw_image_sizes_t(out, "rawdata.sizes", &raw->rawdata.sizes);
    write_libraw_iparams_t(out, "rawdata.iparams", &raw->rawdata.iparams);
    import_color(out, "rawdata.color", &raw->rawdata.color);
    if (pixels(out, &raw->rawdata)) {
        import_bitmap(out, raw, "raw2image");
        raw->params.half_size = 1;
        raw->params.user_flip = 90;
        import_bitmap(out, raw, "raw2image_half");
        rc = libraw_adjust_to_raw_inset_crop(raw, 3, 0.5f);
        field(out, "crop", "selected", &rc, sizeof rc);
        rc = libraw_adjust_sizes_info_only(raw);
        status(out, "oriented_sizes", rc);
        if (!rc)
            write_libraw_image_sizes_t(out, "oriented_sizes", &raw->sizes);

        rc = libraw_unpack_thumb(raw);
        cr3_preview(out, -1, rc, &raw->thumbnail);
        rc = libraw_unpack_thumb(raw);
        cr3_preview(out, -2, rc, &raw->thumbnail);
        rc = libraw_unpack_thumb_ex(raw, LIBRAW_THUMBNAIL_MAXCOUNT);
        cr3_preview(out, -3, rc, &raw->thumbnail);
        rc = libraw_unpack_thumb_ex(raw, 0);
        cr3_preview(out, -4, rc, &raw->thumbnail);
        for (int i = 0; i < raw->thumbs_list.thumbcount && i < LIBRAW_THUMBNAIL_MAXCOUNT; ++i) {
            rc = libraw_unpack_thumb_ex(raw, i);
            cr3_preview(out, i, rc, &raw->thumbnail);
        }
        rc = libraw_unpack_thumb(raw);
        cr3_preview(out, -5, rc, &raw->thumbnail);
    }
}

static void x3f_pixels(FILE *out, libraw_data_t *raw, int rc, double timings[3])
{
    fputs("X3F pixels 1\n", out);
    status(out, "open", rc);
    if (rc)
        return;
    PROJECT_TEXT("open", &raw->idata, make);
    PROJECT_TEXT("open", &raw->idata, model);
    const libraw_image_sizes_t *sizes = &raw->sizes;
    PROJECT("open", sizes, raw_width);
    PROJECT("open", sizes, raw_height);
    PROJECT("open", sizes, width);
    PROJECT("open", sizes, height);
    PROJECT("open", sizes, left_margin);
    PROJECT("open", sizes, top_margin);
    PROJECT("open", sizes, raw_pitch);
    PROJECT("open", sizes, flip);
    PROJECT("open", &raw->color, black);
    PROJECT("open", &raw->color, maximum);
    double begin = omp_get_wtime();
    rc = libraw_unpack(raw);
    timings[1] = omp_get_wtime() - begin;
    status(out, "unpack", rc);
    if (rc)
        return;
    int complete = pixels(out, &raw->rawdata);
    if (!complete)
        return;
    begin = omp_get_wtime();
    rc = libraw_raw2image(raw);
    timings[2] = omp_get_wtime() - begin;
    status(out, "raw2image", rc);
    if (!rc) {
        const size_t count = (size_t)sizes->iwidth * sizes->iheight;
        field(out, "image", "u16x4", raw->image, count * sizeof *raw->image);
    }
    rc = libraw_unpack_thumb(raw);
    status(out, "thumbnail", rc);
    if (!rc)
        cr3_preview(out, -1, rc, &raw->thumbnail);
}


static void *read_input(const char *path, size_t *length)
{
    FILE *input = fopen(path, "rb");
    if (!input)
        return NULL;
    long size = -1;
    if (!fseek(input, 0, SEEK_END)) {
        size = ftell(input);
        rewind(input);
    }
    void *bytes = size > 0 ? malloc((size_t)size) : NULL;
    if (bytes && fread(bytes, 1, (size_t)size, input) != (size_t)size) {
        free(bytes);
        bytes = NULL;
    }
    fclose(input);
    if (bytes)
        *length = (size_t)size;
    return bytes;
}

int main(int argc, char **argv)
{
    const int corpus_process = argc == 6 && (!strcmp(argv[1], "process-srgb") ||
        !strcmp(argv[1], "process-ahd") || !strcmp(argv[1], "process-half"));
    const int process_state = argc == 6 && !strcmp(argv[1], "process-state");
    if (argc != 6 || (strcmp(argv[1], "full") && strcmp(argv[1], "crx-track")
                       && strcmp(argv[1], "crx-mosaic") && strcmp(argv[1], "cr3-previews")
                       && strcmp(argv[1], "cr3-import") && strcmp(argv[1], "x3f-pixels")
                       && strcmp(argv[1], "dng-sensor") && strcmp(argv[1], "sensor")
                       && strcmp(argv[1], "dng-float") && strcmp(argv[1], "dng-float-int") && strcmp(argv[1], "tiff-metadata")
                       && strcmp(argv[1], "exif-lens") && strcmp(argv[1], "exif-capture")
                       && strcmp(argv[1], "x3f-metadata")
                       && strcmp(argv[1], "ciff-metadata") && strcmp(argv[1], "cr3-process-half")
                       && strcmp(argv[1], "cr3-process-ahd") && strcmp(argv[1], "cr3-process-srgb")
                       && strcmp(argv[1], "cr3-process-dcb") && strcmp(argv[1], "cr3-process-dcb-enhanced")
                       && strcmp(argv[1], "cr3-process-dht") && strcmp(argv[1], "cr3-process-aahd")
                       && strcmp(argv[1], "pentax-metadata") && strcmp(argv[1], "panasonic-metadata") && strcmp(argv[1], "olympus-metadata") && strcmp(argv[1], "maker-notes")
                       && strcmp(argv[1], "phase-one-metadata")
                       && !corpus_process && !process_state
                       && strcmp(argv[1], "x3f-process") && strcmp(argv[1], "x3f-process-half")
                       && strcmp(argv[1], "x3f-process-srgb"))) {
        fprintf(stderr, "usage: archive_dump MODE input output workers shot_select\n");
        return 2;
    }
    const int stream = corpus_process && !strcmp(argv[3], "-");
    FILE *out = stream ? stdout : fopen(argv[3], "wb");
#ifdef _WIN32
    if (stream && _setmode(_fileno(out), _O_BINARY) < 0)
        return 2;
#endif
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

    const int half_size = !strcmp(argv[1], "cr3-process-half") || !strcmp(argv[1], "x3f-process-half") ||
        !strcmp(argv[1], "process-half");
    const int srgb = !strcmp(argv[1], "cr3-process-srgb") || !strcmp(argv[1], "x3f-process-srgb") ||
        !strcmp(argv[1], "process-srgb");
    const int enhanced = !strcmp(argv[1], "cr3-process-dcb-enhanced");
    const int dcb = enhanced || !strcmp(argv[1], "cr3-process-dcb");
    const int dht = !strcmp(argv[1], "cr3-process-dht");
    const int aahd = !strcmp(argv[1], "cr3-process-aahd");
    const int x3f = !strncmp(argv[1], "x3f-process", 11);
    if (process_state) {
        size_t size = 0;
        void *bytes = read_input(argv[2], &size);
        int rc = bytes ? libraw_open_buffer(raw, bytes, size) : -1;
        if (!rc)
            rc = libraw_unpack(raw);
        if (!rc) {
            const libraw_image_sizes_t *s = &raw->sizes;
            const libraw_colordata_t *c = &raw->color;
            fprintf(out, "%s\n%u %u %u %u %u %u %u %08x %d %.17g\n",
                libraw_unpack_function_name(raw), s->raw_width, s->raw_height,
                s->width, s->height, s->left_margin, s->top_margin, s->raw_pitch,
                raw->idata.filters, raw->idata.colors, s->pixel_aspect);
            fprintf(out, "%u %u", c->maximum, c->black);
            const uint64_t levels = 6 + (uint64_t)c->cblack[4] * c->cblack[5];
            for (unsigned i = 0; i < levels && i < LIBRAW_CBLACK_SIZE; ++i)
                fprintf(out, " %u", c->cblack[i]);
            for (int i = 0; i < 4; ++i)
                fprintf(out, " %a", c->pre_mul[i]);
            fputc('\n', out);
            for (int i = 0; i < 3; ++i)
                fprintf(out, "%a %a %a %a\n", c->rgb_cam[i][0], c->rgb_cam[i][1],
                    c->rgb_cam[i][2], c->rgb_cam[i][3]);
        }
        libraw_close(raw);
        free(bytes);
        return fclose(out) || rc ? 2 : 0;
    }
    if (corpus_process || half_size || srgb || dcb || dht || aahd || x3f || !strcmp(argv[1], "cr3-process-ahd")) {
        size_t size = 0;
        void *bytes = read_input(argv[2], &size);
        if (!bytes) {
            libraw_close(raw);
            fclose(out);
            fprintf(stderr, "could not read process input\n");
            return 2;
        }
        const double begin = sensor_time();
        int rc = libraw_open_buffer(raw, bytes, size);
        const double opened = sensor_time();
        if (corpus_process) {
            fputs("LibRaw process 1\n", out);
            status(out, "open", rc);
        }
        if (!corpus_process && !rc && strcmp(libraw_unpack_function_name(raw), x3f ? "x3f_load_raw()" : "crxLoadRaw()"))
            rc = -1;
        if (!rc) {
            rc = libraw_unpack(raw);
            if (corpus_process)
                status(out, "unpack", rc);
        }
        const double unpacked = sensor_time();
        raw->params.half_size = half_size;
        if (dcb) {
            raw->params.user_qual = 4;
            raw->params.dcb_iterations = 2;
            raw->params.dcb_enhance_fl = enhanced;
        } else if (dht || aahd) {
            raw->params.user_qual = dht ? 11 : 12;
        } else if (!srgb) {
            raw->params.user_qual = 3;
            raw->params.no_auto_scale = 1;
            raw->params.output_color = 0;
        }
        if (!rc) {
            rc = libraw_dcraw_process(raw);
            if (corpus_process)
                status(out, "process", rc);
        }
        const double processed = sensor_time();
        if (!rc) {
            const uint32_t shape[] = {raw->sizes.width, raw->sizes.height,
                (uint32_t)raw->idata.colors, raw->idata.filters};
            if (x3f)
                fprintf(out, "X3F process 1\n");
            else if (!corpus_process)
                fprintf(out, "CR3 process %s 1\n",
                    enhanced ? "enhanced" : dcb ? "dcb" : dht ? "dht" : aahd ? "aahd" :
                    srgb ? "srgb" : half_size ? "half" : "ahd");
            field(out, "result", "shape", shape, sizeof shape);
            field(out, "result", "pixels", raw->image, (size_t)shape[0] * shape[1] * sizeof(*raw->image));
            dump_process_histogram(out, raw);
            fprintf(stream ? stderr : stdout, "%.9f %.9f %.9f\n",
                opened - begin, unpacked - opened, processed - unpacked);
        }
        libraw_close(raw);
        free(bytes);
        const int write_error = ferror(out);
        if (fclose(out) || write_error) {
            fprintf(stderr, "could not write process dump %s\n", argv[3]);
            return 2;
        }
        if (!corpus_process && rc) {
            fprintf(stderr, "LibRaw process path returned %d\n", rc);
            return 2;
        }
        return 0;
    }
    if (!strcmp(argv[1], "phase-one-metadata")) {
        const int rc = libraw_open_file(raw, argv[2]);
        if (!rc) {
            fputs("Phase One metadata 1\n", out);
            write_libraw_p1_makernotes_t(out, "phaseone", &raw->makernotes.phaseone);
            PROJECT("common", &raw->makernotes.common, SensorTemperature);
            PROJECT("common", &raw->makernotes.common, SensorTemperature2);
        }
        libraw_close(raw);
        return fclose(out) || rc ? 2 : 0;
    }
    if (!strcmp(argv[1], "olympus-metadata")) {
        int rc = libraw_open_file(raw, argv[2]);
        if (!rc) {
            const libraw_makernotes_lens_t *lens = &raw->lens.makernotes;
            fputs("OLYMPUS metadata 1\n", out);
            PROJECT("lens", lens, LensID);
            PROJECT("lens", lens, LensMount);
            PROJECT("lens", lens, LensFormat);
            PROJECT_TEXT("lens", &raw->lens, LensSerial);
            PROJECT_TEXT("lens", lens, Lens);
            PROJECT("lens", lens, MinFocal);
            PROJECT("lens", lens, MaxFocal);
            PROJECT("lens", lens, MaxAp4MinFocal);
            PROJECT("lens", lens, MaxAp4MaxFocal);
            PROJECT("lens", lens, MaxAp4CurFocal);
            PROJECT("lens", lens, TeleconverterID);
            PROJECT_TEXT("lens", lens, Teleconverter);
            PROJECT_TEXT("lens", lens, Attachment);
        }
        libraw_close(raw);
        return fclose(out) || rc ? 2 : 0;
    }
    if (!strcmp(argv[1], "panasonic-metadata")) {
        int rc = libraw_open_file(raw, argv[2]);
        if (!rc) {
            fputs("PANASONIC metadata 1\n", out);
            write_libraw_panasonic_makernotes_t(out, "panasonic", &raw->makernotes.panasonic);
            field(out, "panasonic", "LensID", &raw->lens.makernotes.LensID,
                  sizeof raw->lens.makernotes.LensID);
        }
        libraw_close(raw);
        return fclose(out) || rc ? 2 : 0;
    }
    if (!strcmp(argv[1], "pentax-metadata")) {
        const int rc = libraw_open_file(raw, argv[2]);
        if (!rc) {
            const libraw_pentax_makernotes_t *note = &raw->makernotes.pentax;
            const uint32_t values[] = {
                note->Quality, note->FocusMode[0], note->FocusPosition,
                note->AFPointSelected[0], note->AFPointSelected_Area, note->AFPointsInFocus,
                (uint32_t)note->AFPointsInFocus_version, (uint16_t)note->AFAdjustment,
                (uint16_t)raw->shootinginfo.MeteringMode, (uint8_t)raw->shootinginfo.ImageStabilization,
                (uint32_t)raw->makernotes.common.ColorSpace,
            };
            const float readings[] = {raw->makernotes.common.CameraTemperature,
                raw->lens.makernotes.CurAp, raw->lens.makernotes.CurFocal};
            fprintf(out, "PENTAX metadata 1\n");
            field(out, "pentax", "values", values, sizeof values);
            field(out, "pentax", "readings", readings, sizeof readings);
            field(out, "pentax", "drive", note->DriveMode, 4);
            field(out, "pentax", "range", note->DynamicRangeExpansion, 4);
            const uint32_t af[] = {note->FocusMode[1], note->AFPointSelected[1],
                note->AFPointMode, note->MultiExposure, raw->makernotes.common.afcount};
            field(out, "pentax", "af", af, sizeof af);
            for (int i = 0; i < raw->makernotes.common.afcount; ++i) {
                const libraw_afinfo_item_t *item = &raw->makernotes.common.afdata[i];
                const uint32_t layout[] = {item->AFInfoData_tag, (uint16_t)item->AFInfoData_order};
                field(out, "af_info", "layout", layout, sizeof layout);
                field(out, "af_info", "bytes", item->AFInfoData, item->AFInfoData_length);
            }
            field(out, "pentax", "wb", raw->color.WB_Coeffs, sizeof raw->color.WB_Coeffs);
            field(out, "pentax", "cct", raw->color.WBCT_Coeffs, sizeof raw->color.WBCT_Coeffs);
            const libraw_makernotes_lens_t *lens = &raw->lens.makernotes;
            const float lens_values[] = {lens->MaxAp4CurFocal, lens->MinAp4CurFocal,
                lens->MinAp4MinFocal, lens->LensFStops, lens->MinFocusDistance, lens->FocusRangeIndex};
            field(out, "lens", "id", &lens->LensID, sizeof lens->LensID);
            field(out, "lens", "values", lens_values, sizeof lens_values);
        }
        libraw_close(raw);
        return fclose(out) || rc ? 2 : 0;
    }
    if (!strcmp(argv[1], "ciff-metadata")) {
        int rc = libraw_open_file(raw, argv[2]);
        if (!rc) {
            float fields[] = {raw->other.iso_speed, raw->other.shutter, raw->other.aperture,
                raw->other.focal_len, raw->color.flash_used, raw->color.canon_ev};
            uint32_t values[8];
            memcpy(values, fields, sizeof fields);
            values[6] = raw->other.shot_order;
            values[7] = raw->makernotes.common.ColorSpace;
            fprintf(out, "CIFF metadata 1\n");
            field(out, "ciff", "artist", raw->other.artist, strlen(raw->other.artist));
            field(out, "ciff", "firmware", raw->makernotes.common.firmware, strlen(raw->makernotes.common.firmware));
            field(out, "ciff", "body_serial", raw->shootinginfo.BodySerial, strlen(raw->shootinginfo.BodySerial));
            field(out, "ciff", "values", values, sizeof values);
        }
        libraw_close(raw);
        return fclose(out) || rc ? 2 : 0;
    }
    if (!strcmp(argv[1], "x3f-metadata")) {
        int rc = libraw_open_file(raw, argv[2]);
        if (!rc) {
            const libraw_imgother_t *other = &raw->other;
            const libraw_makernotes_lens_t *lens = &raw->lens.makernotes;
            const float values[] = {
                other->iso_speed, other->shutter, other->aperture, other->focal_len,
                lens->FocalLengthIn35mmFormat, raw->makernotes.common.SensorTemperature,
                lens->MinFocal, lens->MaxFocal, lens->MaxAp4CurFocal, lens->MinAp4CurFocal
            };
            const uint16_t classification[] = {
                lens->CameraMount, lens->CameraFormat, lens->LensMount, lens->LensFormat
            };
            const int64_t timestamp = other->timestamp;
            fputs("X3F metadata 1\n", out);
            field(out, "x3f", "readings", values, sizeof values);
            field(out, "x3f", "timestamp", &timestamp, sizeof timestamp);
            PROJECT_TEXT("x3f", (&raw->shootinginfo), BodySerial);
            PROJECT_TEXT("x3f", (&raw->color), model2);
            PROJECT("x3f", lens, LensID);
            field(out, "x3f", "classification", classification, sizeof classification);
        }
        libraw_close(raw);
        return fclose(out) || rc ? 2 : 0;
    }
    if (!strcmp(argv[1], "exif-capture")) {
        int rc = libraw_open_file(raw, argv[2]);
        if (!rc) {
            const libraw_metadata_common_t *common = &raw->makernotes.common;
            const float values[] = {
                common->exifAmbientTemperature, common->exifHumidity, common->exifPressure,
                common->exifWaterDepth, common->exifAcceleration, common->exifCameraElevationAngle
            };
            fputs("EXIF capture 1\n", out);
            field(out, "exif", "environment", values, sizeof values);
            PROJECT("color", (&raw->color), ImageUniqueID);
            PROJECT("color", (&raw->color), RawDataUniqueID);
            PROJECT("color", (&raw->color), OriginalRawFileName);
        }
        libraw_close(raw);
        return fclose(out) || rc ? 2 : 0;
    }
    if (!strcmp(argv[1], "exif-lens")) {
        int rc = libraw_open_file(raw, argv[2]);
        if (!rc) {
            const libraw_lensinfo_t *lens = &raw->lens;
            const float readings[] = {lens->MinFocal, lens->MaxFocal, lens->MaxAp4MinFocal,
                lens->MaxAp4MaxFocal, lens->dng.MinFocal, lens->dng.MaxFocal,
                lens->dng.MaxAp4MinFocal, lens->dng.MaxAp4MaxFocal, lens->EXIF_MaxAp};
            fputs("EXIF lens 1\n", out);
            field(out, "lens", "readings", readings, sizeof readings);
            PROJECT("lens", lens, FocalLengthIn35mmFormat);
            PROJECT_TEXT("lens", lens, LensMake);
            PROJECT_TEXT("lens", lens, Lens);
            PROJECT_TEXT("lens", lens, LensSerial);
        }
        libraw_close(raw);
        return fclose(out) || rc ? 2 : 0;
    }
    if (!strcmp(argv[1], "tiff-metadata")) {
        int rc = libraw_open_file(raw, argv[2]);
        if (!rc) {
            const libraw_gps_info_t *gps = &raw->other.parsed_gps;
            const uint8_t colorspace = (uint8_t)raw->color.ExifColorSpace;
            const uint8_t flags[] = {gps->altref, gps->latref, gps->longref, gps->gpsstatus, gps->gpsparsed};
            fprintf(out, "TIFF metadata 1\n");
            field(out, "exif", "colorspace", &colorspace, sizeof colorspace);
            field(out, "gps", "latitude", gps->latitude, sizeof gps->latitude);
            field(out, "gps", "longitude", gps->longitude, sizeof gps->longitude);
            field(out, "gps", "timestamp", gps->gpstimestamp, sizeof gps->gpstimestamp);
            field(out, "gps", "altitude", &gps->altitude, sizeof gps->altitude);
            field(out, "gps", "flags", flags, sizeof flags);
        }
        libraw_close(raw);
        return fclose(out) || rc ? 2 : 0;
    }

    int float_dng = !strcmp(argv[1], "dng-float");
    int float_int = !strcmp(argv[1], "dng-float-int");
    if (float_dng || float_int || !strcmp(argv[1], "sensor")) {
        if (float_dng)
            raw->rawparams.options &= ~LIBRAW_RAWOPTIONS_CONVERTFLOAT_TO_INT;
        size_t size = 0;
        void *bytes = read_input(argv[2], &size);
        double begin = sensor_time();
        int rc = bytes ? libraw_open_buffer(raw, bytes, size) : -1;
        double open_seconds = sensor_time() - begin;
        double unpack_seconds = 0;
        int complete = 0;
        if (!rc) {
            const char *decoder = libraw_unpack_function_name(raw);
            begin = sensor_time();
            rc = libraw_unpack(raw);
            unpack_seconds = sensor_time() - begin;
            if (rc == LIBRAW_FILE_UNSUPPORTED && !(float_dng || float_int)) {
                complete = fprintf(out, "Sensor unpack status %d\n", rc) >= 0;
            } else if (!rc && (!(float_dng || float_int) || !strcmp(decoder, "uncompressed_fp_dng_load_raw()")
                        || !strcmp(decoder, "deflate_dng_load_raw()"))) {
                fprintf(out, "Sensor %s %u %u\n", decoder, raw->rawdata.sizes.raw_width,
                        raw->rawdata.sizes.raw_height);
                complete = pixels(out, &raw->rawdata);
                if (float_dng || float_int)
                    field(out, "color", "fmaximum", &raw->color.fmaximum, sizeof raw->color.fmaximum);
                if (float_int) {
                    field(out, "color", "maximum", &raw->rawdata.color.maximum, sizeof raw->rawdata.color.maximum);
                    field(out, "color", "fnorm", &raw->rawdata.color.fnorm, sizeof raw->rawdata.color.fnorm);
                    field(out, "sizes", "raw_pitch", &raw->rawdata.sizes.raw_pitch, sizeof raw->rawdata.sizes.raw_pitch);
                }
            }
        } else if (bytes && rc == LIBRAW_FILE_UNSUPPORTED) {
            complete = fprintf(out, "Sensor open status %d\n", rc) >= 0;
        }
        libraw_close(raw);
        free(bytes);
        printf("%.9f %.9f\n", open_seconds, unpack_seconds);
        if (ferror(out)) complete = 0;
        return fclose(out) || !complete ? 2 : 0;
    }

    if (!strcmp(argv[1], "dng-sensor")) {
        size_t size = 0;
        void *bytes = read_input(argv[2], &size);
        double begin = omp_get_wtime();
        int rc = bytes ? libraw_open_buffer(raw, bytes, size) : -1;
        double open_seconds = omp_get_wtime() - begin;
        double unpack_seconds = 0;
        int complete = 0;
        if (!rc && raw->idata.dng_version) {
            const char *decoder = libraw_unpack_function_name(raw);
            const char *kind = !strcmp(decoder, "packed_dng_load_raw()") ? "packed"
                : !strcmp(decoder, "lossless_dng_load_raw()") ? "lossless-jpeg" : NULL;
            if (kind) {
                begin = omp_get_wtime();
                rc = libraw_unpack(raw);
                unpack_seconds = omp_get_wtime() - begin;
                if (!rc && raw->rawdata.raw_image) {
                    fprintf(out, "DNG %s %u %u\n", kind, raw->rawdata.sizes.raw_width,
                            raw->rawdata.sizes.raw_height);
                    complete = pixels(out, &raw->rawdata);
                }
            }
        }
        libraw_close(raw);
        free(bytes);
        printf("%.9f %.9f\n", open_seconds, unpack_seconds);
        if (ferror(out)) complete = 0;
        return fclose(out) || !complete ? 2 : 0;
    }

    if (!strcmp(argv[1], "x3f-pixels")) {
        double timings[3] = {0};
        size_t size = 0;
        void *bytes = read_input(argv[2], &size);
        double begin = omp_get_wtime();
        int rc = bytes ? libraw_open_buffer(raw, bytes, size) : -1;
        timings[0] = omp_get_wtime() - begin;
        x3f_pixels(out, raw, rc, timings);
        libraw_close(raw);
        free(bytes);
        printf("%.9f %.9f %.9f\n", timings[0], timings[1], timings[2]);
        int complete = !ferror(out);
        return fclose(out) || !complete ? 2 : 0;
    }

    if (!strcmp(argv[1], "crx-mosaic")) {
        size_t size = 0;
        void *bytes = read_input(argv[2], &size);
        double begin = omp_get_wtime();
        int rc = bytes ? libraw_open_buffer(raw, bytes, size) : -1;
        double open_seconds = omp_get_wtime() - begin;
        begin = omp_get_wtime();
        if (!rc && !strcmp(libraw_unpack_function_name(raw), "crxLoadRaw()"))
            rc = libraw_unpack(raw);
        double unpack_seconds = omp_get_wtime() - begin;
        int complete = !rc && raw->rawdata.raw_image;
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
    if (!strcmp(argv[1], "maker-notes")) {
        fputs("LibRaw maker notes 1\n", out);
        status(out, "open", rc);
        if (!rc) {
            write_libraw_makernotes_t(out, "open.makernotes", &raw->makernotes);
            write_libraw_lensinfo_t(out, "open.lens", &raw->lens);
            rc = libraw_unpack(raw);
            status(out, "unpack", rc);
            if (!rc) {
                write_libraw_makernotes_t(out, "unpack.makernotes", &raw->makernotes);
                write_libraw_lensinfo_t(out, "unpack.lens", &raw->lens);
            }
            rc = libraw_unpack_thumb(raw);
            status(out, "thumbnail", rc);
            if (!rc) {
                write_libraw_makernotes_t(out, "thumbnail.makernotes", &raw->makernotes);
                write_libraw_lensinfo_t(out, "thumbnail.lens", &raw->lens);
            }
        }
        libraw_close(raw);
        const int complete = !ferror(out);
        return fclose(out) || !complete ? 2 : 0;
    }
    if (!strcmp(argv[1], "cr3-import")) {
        cr3_import(out, raw, rc);
        libraw_close(raw);
        int complete = !ferror(out);
        return fclose(out) || !complete ? 2 : 0;
    }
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
