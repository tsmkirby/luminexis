#include <libraw/libraw.h>
#include <omp.h>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <chrono>

// Call the shipped archive's stages on fully initialized rasters.
class StageProbe : public LibRaw {
public:
    void run(unsigned test) {
        auto &s = imgdata.sizes;
        auto &p = imgdata.params;
        auto &id = imgdata.idata;
        auto &internal = libraw_internal_data.internal_output_params;
        s.width = 123;
        s.height = 101;
        id.filters = test % 2 ? 0x1e1e1e1e : 0xb4b4b4b4;
        id.colors = 3;
        internal.shrink = test == 2 || test == 3 || test == 17;
        p.half_size = test == 3;
        p.four_color_rgb = test == 1;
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
        }
        printf("%.9f\n", std::chrono::duration<double>(std::chrono::steady_clock::now() - start).count());
    }

    bool dump(FILE *out) const {
        uint32_t state[] = {imgdata.sizes.width, imgdata.sizes.height, imgdata.idata.filters,
            static_cast<uint32_t>(imgdata.idata.colors),
            static_cast<uint32_t>(libraw_internal_data.internal_output_params.mix_green)};
        size_t count = size_t(state[0]) * state[1];
        return fwrite(state, sizeof(uint32_t), 5, out) == 5
            && fwrite(imgdata.image, sizeof(*imgdata.image), count, out) == count;
    }
};

int main(int argc, char **argv) {
    if (argc != 4)
        return 2;
    omp_set_dynamic(0);
    omp_set_num_threads(atoi(argv[3]));
    StageProbe probe;
    probe.run(strtoul(argv[1], nullptr, 10));
    FILE *out = fopen(argv[2], "wb");
    if (!out)
        return 2;
    bool ok = probe.dump(out);
    return fclose(out) || !ok;
}
