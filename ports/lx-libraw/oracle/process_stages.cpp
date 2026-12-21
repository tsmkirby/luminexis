#include <libraw/libraw.h>
#include <omp.h>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <chrono>
#include <vector>

// Call the shipped archive's stages on fully initialized rasters.
class StageProbe : public LibRaw {
    bool dump_wavelet_levels = false;

public:
    void run(unsigned test) {
        auto &s = imgdata.sizes;
        auto &p = imgdata.params;
        auto &id = imgdata.idata;
        auto &internal = libraw_internal_data.internal_output_params;
        s.width = test == 44 ? 163 : test == 45 ? 64 : test == 47 ? 529 : test == 48 ? 10 : test == 82 ? 259 : 123;
        s.height = test == 44 ? 145 : test == 45 ? 67 : test == 47 ? 523 : test == 48 ? 9 : test == 82 ? 81 : 101;
        id.filters = test % 2 ? 0x1e1e1e1e : 0xb4b4b4b4;
        id.colors = 3;
        internal.shrink = test == 2 || test == 3 || test == 17 || test == 23 || test == 27 || test == 44;
        p.half_size = test == 3 || test == 23;
        p.four_color_rgb = test == 1 || test == 22;
        s.iwidth = internal.shrink ? (s.width + 1) / 2 : s.width;
        s.iheight = internal.shrink ? (s.height + 1) / 2 : s.height;
        imgdata.image = static_cast<ushort (*)[4]>(calloc(s.iwidth * s.iheight, sizeof(*imgdata.image)));
        uint32_t random = 91;
        for (unsigned i = 0; i < unsigned(s.iwidth) * s.iheight; ++i)
            for (unsigned c = 0; c < 4; ++c) {
                random = random * 1664525u + 1013904223u;
                const unsigned value = random >> 16;
                imgdata.image[i][c] = test >= 15 && test <= 17
                    ? (i % 199 == 0 ? 65535 : 1000 + 80 * c + value % 59)
                    : i % 199 == 0 && test >= 12 ? 0 : value;
                if (test == 76 || test == 77 || test == 80 || test == 81)
                    imgdata.image[i][c] = i % 199 == 0 ? value : 64 + c * 7 + value % 31;
                if (((test >= 50 && test <= 52) || (test >= 73 && test <= 82)) &&
                    c != unsigned(FC(i / s.iwidth, i % s.iwidth)))
                    imgdata.image[i][c] = 0;
                if (test >= 26 && test <= 28) {
                    const unsigned seed_values[] = {27000, 20000, 0, 24500};
                    bool seed = test != 28 && ((i / s.iwidth / 8 + i % s.iwidth / 8) % 6 == 0);
                    imgdata.image[i][c] = c == 2
                        ? (seed ? 31000 : 65000 - value % 500)
                        : (seed ? seed_values[c] + value % 100 : 55000 + value % 10000);
                }
            }
        auto start = std::chrono::steady_clock::now();
        switch (test) {
        case 0: case 1: case 2: case 3:
            pre_interpolate();
            if (id.filters)
                lin_interpolate();
            break;
        case 4: case 5:
            p.med_passes = test - 3;
            median_filter();
            break;
        case 6: case 7: case 8:
            s.pixel_aspect = test == 6 ? 0.7 : test == 7 ? 1.6 : 1.0;
            stretch();
            break;
        case 9: case 10: case 11:
            internal.fuji_width = test == 9 ? 50 : 100;
            internal.shrink = test == 10;
            id.colors = test == 11 ? 4 : 3;
            fuji_rotate();
            break;
        case 12: case 13: case 14: {
            float gains[4] = {1.25f, 0.7f, 1.5f, 0.93f};
            auto *black = imgdata.color.cblack;
            if (test >= 13)
                for (unsigned c = 0; c < 4; ++c)
                    black[c] = 70 + c * 9;
            if (test == 14) {
                black[4] = 3;
                black[5] = 2;
                for (unsigned i = 0; i < 6; ++i)
                    black[6 + i] = i * 29;
            }
            scale_colors_loop(gains);
            break;
        }
        case 15: case 16: case 17:
            imgdata.color.maximum = 65535;
            green_matching();
            if (test == 17) {
                s.width = s.iwidth;
                s.height = s.iheight;
            }
            break;
        case 18:
            pre_interpolate();
            break;
        case 19: case 20:
            pre_interpolate();
            ppg_interpolate();
            break;
        case 21: case 22:
            pre_interpolate();
            vng_interpolate();
            break;
        case 23:
            pre_interpolate();
            id.colors = 3;
            for (unsigned i = 0; i < unsigned(s.width) * s.height; ++i)
                imgdata.image[i][1] = (imgdata.image[i][1] + imgdata.image[i][3]) >> 1;
            break;
        case 24: case 25: case 26: case 27: case 28: case 29: {
            const float gains[] = {0.53f, 0.41f, 1.f, 0.61f};
            const int modes[] = {2, 2, 3, 6, 4, 1};
            memcpy(imgdata.color.pre_mul, gains, sizeof(gains));
            id.colors = test == 25 || test == 27 ? 4 : 3;
            p.highlight = modes[test - 24];
            s.width = s.iwidth;
            s.height = s.iheight;
            if (p.highlight == 2)
                blend_highlights();
            if (p.highlight > 2)
                recover_highlights();
            break;
        }
        case 30: case 31: case 32: case 33: case 34: case 35:
        case 36: case 37: case 38: case 39: case 40: case 41: case 49: {
            id.colors = test == 49 ? 2 : test == 39 ? 1 : test % 2 == 0 ? 4 : 3;
            id.filters = 0;
            internal.raw_color = test == 40;
            p.output_color = test == 38 ? 0 : test == 39 || test == 40 || test == 49 ? 1 : test == 41 ? 9 : test - 29;
            const float matrix[3][4] = {
                {1.37f, -0.235f, -0.107f, 0.13f},
                {-0.11f, 1.67f, -0.43f, -0.02f},
                {0.105f, -0.52f, 1.28f, 0.095f},
            };
            memcpy(imgdata.color.rgb_cam, matrix, sizeof(matrix));
            libraw_internal_data.output_data.histogram =
                static_cast<int (*)[LIBRAW_HISTOGRAM_SIZE]>(calloc(4, sizeof(int[LIBRAW_HISTOGRAM_SIZE])));
            convert_to_rgb();
            break;
        }
        case 42: case 43: case 44: case 45: {
            if (test == 43) {
                id.filters = 0;
                id.colors = 4;
            }
            const float gains[] = {2.1f, 1.f, 1.6f, 1.07f};
            const unsigned black[] = {17, 29, 31, 33};
            imgdata.color.maximum = test == 43 ? 65535 : 8191;
            imgdata.color.black = 23;
            memcpy(imgdata.color.pre_mul, gains, sizeof(gains));
            memcpy(imgdata.color.cblack, black, sizeof(black));
            p.threshold = test == 44 ? 10000.f : 120.f;
            wavelet_denoise();
            s.width = s.iwidth;
            s.height = s.iheight;
            dump_wavelet_levels = true;
            break;
        }
        case 46: case 47: case 48: case 82: {
            const float matrix[3][4] = {
                {1.37f, -0.235f, -0.107f, 0.13f},
                {-0.11f, 1.67f, -0.43f, -0.02f},
                {0.105f, -0.52f, 1.28f, 0.095f},
            };
            memcpy(imgdata.color.rgb_cam, matrix, sizeof(matrix));
            pre_interpolate();
            ahd_interpolate();
            break;
        }
        case 50: case 51: case 52: case 73:
            pre_interpolate();
            dcb(test == 73 ? 2 : test - 50, test == 73);
            break;
        case 74: case 75: case 76: case 77:
            pre_interpolate();
            dht_interpolate();
            break;
        case 78: case 79: case 80: case 81: {
            const float matrix[3][4] = {
                {1.37f, -0.235f, -0.107f, 0.13f},
                {-0.11f, 1.67f, -0.43f, -0.02f},
                {0.105f, -0.52f, 1.28f, 0.095f},
            };
            memcpy(imgdata.color.rgb_cam, matrix, sizeof(matrix));
            pre_interpolate();
            aahd_interpolate();
            break;
        }
        }
        if (test < 53 || (test >= 73 && test <= 82))
            printf("%.9f\n", std::chrono::duration<double>(std::chrono::steady_clock::now() - start).count());
    }

    bool export_test(const char *path, unsigned test) {
        auto &s = imgdata.sizes;
        auto &p = imgdata.params;
        auto &id = imgdata.idata;
        auto &metadata = imgdata.other;
        imgdata.progress_flags = LIBRAW_PROGRESS_FUJI_ROTATE;
        s.pixel_aspect = 1.;
        s.flip = (test - 53) & 7;
        id.colors = test == 61 ? 1 : test == 62 || test == 85 ? 4 : 3;
        p.output_bps = test % 2 ? 8 : 16;
        p.no_auto_bright = test % 3 == 0;
        p.bright = test % 2 ? 1.f : 0.8f;
        if (test == 59) {
            p.gamm[0] = 0;
            p.gamm[1] = 3;
        }
        p.output_tiff = test == 63 || test == 64 || test == 71 || test == 72;
        p.output_flags = test == 61 || test == 62 ? LIBRAW_OUTPUT_FLAGS_PPMMETA : 0;
        strcpy(id.make, "LX");
        strcpy(id.model, "Oracle Camera");
        strcpy(id.cdesc, "RGBG");
        strcpy(metadata.desc, "output probe");
        strcpy(metadata.artist, "Test Operator");
        metadata.iso_speed = 400;
        metadata.shutter = 0.0125f;
        metadata.aperture = 5.6f;
        metadata.focal_len = 80.f;
        metadata.timestamp = 1234567890;
        if (test >= 86 && test <= 90) {
            auto &thumb = imgdata.thumbnail;
            thumb.twidth = 8;
            thumb.theight = 4;
            thumb.tcolors = test == 86 ? 1 : 3;
            thumb.tlength = 32 * thumb.tcolors;
            thumb.tformat = test <= 87 ? LIBRAW_THUMBNAIL_BITMAP :
                test == 90 ? LIBRAW_THUMBNAIL_JPEGXL : LIBRAW_THUMBNAIL_JPEG;
            thumb.thumb = static_cast<char *>(malloc(thumb.tlength));
            memset(thumb.thumb, 21, thumb.tlength);
            thumb.thumb[thumb.tlength - 1] = 0;
            if (test == 88)
                memcpy(thumb.thumb + 6, "Exif", 5);
            return dcraw_thumb_writer(path) == 0;
        }
        auto *hist = static_cast<int (*)[LIBRAW_HISTOGRAM_SIZE]>(calloc(4, sizeof(int[LIBRAW_HISTOGRAM_SIZE])));
        libraw_internal_data.output_data.histogram = hist;
        for (unsigned i = 0; i < unsigned(s.width) * s.height; ++i)
            for (int c = 0; c < id.colors; c++) {
                if (i % 7 == 0)
                    imgdata.image[i][c] >>= 2;
                hist[c][imgdata.image[i][c] >> 3]++;
            }
        if (test == 71 || test == 72) {
            auto *profile = static_cast<unsigned *>(malloc(8));
            const unsigned char payload[] = {0, 0, 0, 8, 'I', 'C', 'C', 0};
            memcpy(profile, payload, sizeof payload);
            libraw_internal_data.output_data.oprof = profile;
            if (test == 71) {
                metadata.gpsdata[0] = 41;
                metadata.gpsdata[1] = 1;
                metadata.gpsdata[29] = 'N';
                metadata.gpsdata[30] = 'W';
            }
        }
        if (test >= 83 && test <= 85) {
            int width, height, colors, bits;
            get_mem_image_format(&width, &height, &colors, &bits);
            const int pitch = width * colors * (bits / 8) + 14;
            std::vector<unsigned char> buffer(size_t(height) * pitch, 0xa5);
            const bool reverse = test == 84;
            auto *first = buffer.data() + (reverse ? (height - 1) * pitch : 0);
            if (copy_mem_image(first, reverse ? -pitch : pitch, test != 85))
                return false;
            FILE *out = fopen(path, "wb");
            if (!out)
                return false;
            const bool ok = fwrite(buffer.data(), 1, buffer.size(), out) == buffer.size();
            return !fclose(out) && ok;
        }
        if ((test >= 61 && test <= 64) || test >= 70)
            return dcraw_ppm_tiff_writer(path) == 0;
        libraw_processed_image_t *memory = nullptr;
        if (test >= 65) {
            auto &thumb = imgdata.thumbnail;
            thumb.tlength = 96;
            thumb.twidth = 8;
            thumb.theight = 4;
            thumb.tcolors = 3;
            thumb.tformat = test == 65 ? LIBRAW_THUMBNAIL_BITMAP :
                test == 68 ? LIBRAW_THUMBNAIL_H265 :
                test == 69 ? LIBRAW_THUMBNAIL_JPEGXL : LIBRAW_THUMBNAIL_JPEG;
            thumb.thumb = static_cast<char *>(malloc(thumb.tlength));
            memset(thumb.thumb, 21, thumb.tlength);
            if (test == 66)
                memcpy(thumb.thumb + 6, "Exif", 5);
            thumb.thumb[thumb.tlength - 1] = 0;
            memory = dcraw_make_mem_thumb(nullptr);
        } else {
            memory = dcraw_make_mem_image(nullptr);
        }
        if (!memory)
            return false;
        FILE *out = fopen(path, "wb");
        const uint32_t layout[] = {memory->type, memory->width, memory->height, memory->colors,
                                   memory->bits, memory->data_size};
        const bool ok = out && fwrite(layout, sizeof layout, 1, out) == 1 &&
            fwrite(memory->data, 1, memory->data_size, out) == memory->data_size;
        dcraw_clear_mem(memory);
        return out && !fclose(out) && ok;
    }

    bool dump(FILE *out) const {
        uint32_t state[] = {imgdata.sizes.width, imgdata.sizes.height, imgdata.idata.filters,
            static_cast<uint32_t>(imgdata.idata.colors),
            static_cast<uint32_t>(libraw_internal_data.internal_output_params.mix_green)};
        size_t count = size_t(state[0]) * state[1];
        if (fwrite(state, sizeof(uint32_t), 5, out) != 5
            || fwrite(imgdata.image, sizeof(*imgdata.image), count, out) != count)
            return false;
        const auto *histogram = libraw_internal_data.output_data.histogram;
        if (dump_wavelet_levels) {
            const auto &color = imgdata.color;
            uint32_t levels[] = {color.maximum, color.black,
                color.cblack[0], color.cblack[1], color.cblack[2], color.cblack[3]};
            return fwrite(levels, sizeof(uint32_t), 6, out) == 6;
        }
        if (!histogram)
            return true;
        uint32_t raw = libraw_internal_data.internal_output_params.raw_color;
        return fwrite(&raw, sizeof(raw), 1, out) == 1
            && fwrite(histogram, sizeof(*histogram), 4, out) == 4;
    }
};

static bool dump_bayer_buffer(unsigned test, const char *path) {
    const unsigned strides[] = {32, 40, 40, 40, 48, 64};
    const unsigned flags[] = {0, 1, 0, 0, 0, 0x23};
    const unsigned width = test == 2 ? 30 : 32, height = 24;
    const unsigned margin = test == 0 ? 0 : 2;
    std::vector<unsigned char> bytes(strides[test] * height);
    for (unsigned i = 0; i < bytes.size(); ++i)
        bytes[i] = test == 5 ? (i * 37 + 17) % 32 : (i * 37 + 17) % 256;
    LibRaw raw;
    if (raw.open_bayer(bytes.data(), bytes.size(), width, height, margin, margin,
                       margin, margin, 22, 0x94, 1, flags[test], 14))
        return false;
    const auto &s = raw.imgdata.sizes;
    const uint32_t state[] = {s.raw_width, s.raw_height, s.width, s.height, static_cast<uint32_t>(s.flip),
                            raw.imgdata.idata.filters, raw.imgdata.color.maximum,
                            raw.imgdata.color.black};
    if (raw.unpack())
        return false;
    FILE *out = fopen(path, "wb");
    if (!out)
        return false;
    const uint32_t maximum = raw.imgdata.color.maximum;
    const bool ok = fwrite(state, sizeof state, 1, out) == 1 &&
        fwrite(&maximum, sizeof maximum, 1, out) == 1 &&
        fwrite(raw.imgdata.rawdata.raw_image, sizeof(uint16_t), width * height, out) == width * height;
    return !fclose(out) && ok;
}

int main(int argc, char **argv) {
    if (argc != 4)
        return 2;
    omp_set_dynamic(0);
    omp_set_num_threads(atoi(argv[3]));
    _putenv_s("TZ", "UTC0");
    _tzset();
    StageProbe probe;
    const unsigned test = strtoul(argv[1], nullptr, 10);
    if (test >= 91 && test <= 96) {
        const auto begin = std::chrono::steady_clock::now();
        const bool ok = dump_bayer_buffer(test - 91, argv[2]);
        printf("%.9f\n", std::chrono::duration<double>(std::chrono::steady_clock::now() - begin).count());
        return !ok;
    }
    probe.run(test);
    if ((test >= 53 && test <= 72) || (test >= 83 && test <= 90)) {
        const auto begin = std::chrono::steady_clock::now();
        const bool ok = probe.export_test(argv[2], test);
        printf("%.9f\n", std::chrono::duration<double>(std::chrono::steady_clock::now() - begin).count());
        return !ok;
    }
    FILE *out = fopen(argv[2], "wb");
    if (!out)
        return 2;
    bool ok = probe.dump(out);
    return fclose(out) || !ok;
}
