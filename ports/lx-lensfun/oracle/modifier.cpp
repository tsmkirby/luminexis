// Lensfun 0.3.4 DLL modifier oracle.
// SPDX-License-Identifier: LGPL-3.0-only

#include <lensfun/lensfun.h>
#include <windows.h>
#include <fcntl.h>
#include <io.h>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <cwchar>
#include <initializer_list>
#include <vector>
#include <algorithm>
#include <type_traits>

static void word(uint32_t value)
{
    const unsigned char bytes[] = {
        static_cast<unsigned char>(value),
        static_cast<unsigned char>(value >> 8),
        static_cast<unsigned char>(value >> 16),
        static_cast<unsigned char>(value >> 24)
    };
    std::fwrite(bytes, 1, sizeof(bytes), stdout);
}

static void real(float value)
{
    uint32_t bits;
    std::memcpy(&bits, &value, sizeof(bits));
    word(bits);
}

static unsigned int cpu_flags()
{
    using Detect = unsigned int (*)();
    auto detect = reinterpret_cast<Detect>(
        GetProcAddress(GetModuleHandleW(L"liblensfun.dll"), "_Z23_lf_detect_cpu_featuresv"));
    return detect ? detect() : 0;
}

static void sweep()
{
    constexpr int max_width = 19;
    constexpr int max_height = 17;
    alignas(16) float output[max_width * max_height * 6 + 4];
    for (int width : {1, 2, 3, 4, 5, 8, 9, max_width}) {
        for (int height : {1, 2, 3, max_height}) {
            for (int di = 0; di < 4; ++di) {
                for (int ti = 0; ti < 3; ++ti) {
                    for (bool reverse : {false, true}) {
                        for (float scale : {1.0f, 0.91f, 0.0f}) {
                            for (float offset : {0.0f, 0.027f}) {
                                lfLens lens;
                                lens.CropFactor = 1.25f;
                                lens.AspectRatio = 4.0f / 3.0f;
                                lens.CenterX = offset;
                                lens.CenterY = -offset;
                                lfModifier *modifier = lf_modifier_new(&lens, 1.72f, width, height);
                                lfLensCalibDistortion d = {static_cast<lfDistortionModel>(di), 35.f, {-0.065f, 0.023f, 0.038f}};
                                lfLensCalibTCA t = {static_cast<lfTCAModel>(ti), 35.f, {1.005f, 0.99f, offset, -offset, 0.002f, -0.003f}};
                                word(lf_modifier_add_coord_callback_distortion(modifier, &d, reverse));
                                word(lf_modifier_add_subpixel_callback_TCA(modifier, &t, reverse));
                                real(lf_modifier_get_auto_scale(modifier, reverse));
                                if (scale != 1.0f)
                                    word(lf_modifier_add_coord_callback_scale(modifier, scale, reverse));
                                for (int unaligned : {0, 1}) {
                                    float *result = output + unaligned * 2;
                                    const auto test = [&](auto apply, int channels) {
                                        const bool applied = apply(modifier, 0.19f, -0.25f, width, height, result);
                                        word(applied);
                                        if (applied)
                                            for (int element = 0; element < width * height * channels; ++element)
                                                real(result[element]);
                                    };
                                    test(lf_modifier_apply_geometry_distortion, 2);
                                    test(lf_modifier_apply_subpixel_distortion, 6);
                                    test(lf_modifier_apply_subpixel_geometry_distortion, 6);
                                }
                                lf_modifier_destroy(modifier);
                            }
                        }
                    }
                }
            }
        }
    }
}


static void geometry_sweep()
{
    alignas(16) float output[11 * 7 * 2];
    for (int from = 0; from <= 8; ++from) {
        for (int to = 0; to <= 8; ++to) {
            for (float focal : {1.25f, 7.2f, 17.0f, 180.f}) {
                for (bool reverse : {false, true}) {
                    for (int mode : {0, 1, 2, 3}) {
                        lfLens lens;
                        lens.Type = static_cast<lfLensType>(from);
                        lens.CropFactor = 1.25f;
                        lens.AspectRatio = 4.0f / 3.0f;
                        auto target = static_cast<lfLensType>(to);
                        lfModifier *modifier = lf_modifier_new(&lens, 1.72f, 11, 7);
                        if (mode != 0) {
                            lfLensCalibDistortion d = {LF_DIST_MODEL_PTLENS, focal, {-0.065f, 0.023f, 0.038f}};
                            lens.AddCalibDistortion(&d);
                        }
                        if (mode == 2) {
                            lfLensCalibRealFocal real_focal = {focal, focal * 1.11f};
                            lens.AddCalibRealFocal(&real_focal);
                        }
                        if (mode == 3) {
                            lfLensCalibFov fov = {focal, 96.4f};
                            lens.AddCalibFov(&fov);
                        }
                        word(lf_modifier_initialize(modifier, &lens, LF_PF_F32, focal, 2.8f, 1.0f,
                            1.0f, target, LF_MODIFY_GEOMETRY | LF_MODIFY_DISTORTION, reverse));
                        const bool applied = lf_modifier_apply_geometry_distortion(modifier, 0.0f, 0.0f, 11, 7, output);
                        word(applied);
                        if (applied)
                            for (float value : output)
                                real(value);
                        lf_modifier_destroy(modifier);
                    }
                }
            }
        }
    }
}

template<typename T>
static void color_value(T value)
{
    if constexpr (std::is_same_v<T, float>) {
        real(value);
    } else if constexpr (std::is_same_v<T, double>) {
        uint64_t bits;
        std::memcpy(&bits, &value, sizeof(bits));
        word(static_cast<uint32_t>(bits));
        word(static_cast<uint32_t>(bits >> 32));
    } else {
        word(value);
    }
}

template<typename T>
static void color_format_sweep(lfPixelFormat format)
{
    constexpr int capacity = (19 * 4 + 8) * 3;
    alignas(16) T output[capacity + 8];
    for (int width : {1, 3, 4, 5, 8, 9, 19}) {
        for (int height : {1, 3}) {
            for (bool reverse : {false, true}) {
                for (int vignette = 0; vignette <= 2; ++vignette) {
                    lfLens lens;
                    lens.CropFactor = 1.25f;
                    lens.AspectRatio = 4.0f / 3.0f;
                    lens.CenterX = 0.013f;
                    lens.CenterY = -0.045f;
                    lfModifier *modifier = lf_modifier_new(&lens, 1.72f, 21, 13);
                    lfLensCalibVignetting v = {
                        vignette ? LF_VIGNETTING_MODEL_PA : LF_VIGNETTING_MODEL_NONE,
                        35.0f, 2.8f, 0.8f, {vignette == 2 ? -1.37f : -0.34f, 0.067f, -0.03f}
                    };
                    word(lf_modifier_add_color_callback_vignetting(modifier, &v, format, reverse));
                    constexpr int roles[] = {
                        0, LF_CR_1(INTENSITY), LF_CR_1(UNKNOWN), LF_CR_1(RED), LF_CR_1(GREEN), LF_CR_1(BLUE),
                        LF_CR_3(RED,GREEN,BLUE), LF_CR_4(RED,GREEN,BLUE,UNKNOWN), LF_CR_4(RED,GREEN,BLUE,INTENSITY),
                        LF_CR_3(RED,NEXT,GREEN), LF_CR_3(GREEN,NEXT,BLUE), LF_CR_3(UNKNOWN,NEXT,INTENSITY),
                        LF_CR_8(RED,GREEN,NEXT,BLUE,UNKNOWN,NEXT,INTENSITY,GREEN)
                    };
                    for (int role : roles) {
                        for (int offset : {0, 1}) {
                            T *pixels = output + offset;
                            int stride = width * 4 + (offset ? 2 : 8);
                            for (int i = 0; i < stride * height; ++i) {
                                if constexpr (std::is_floating_point_v<T>)
                                    pixels[i] = static_cast<T>(i % 9 - 2) / static_cast<T>(7);
                                else
                                    pixels[i] = static_cast<T>(static_cast<uint32_t>(i + 17) * UINT32_C(141650963));
                            }
                            word(lf_modifier_apply_color_modification(modifier, pixels, 1.5f, 0.25f, width, height, role, stride * sizeof(T)));
                            for (int i = 0; i < stride * height; ++i)
                                color_value(pixels[i]);
                        }
                    }
                    lf_modifier_destroy(modifier);
                }
            }
        }
    }
}

static void benchmark()
{
    using clock = std::chrono::steady_clock;
    constexpr int width = 1920;
    constexpr int height = 1080;
    lfLens lens;
    lens.CropFactor = 1.25f;
    lens.AspectRatio = 1.5f;
    lfLensCalibDistortion d = {LF_DIST_MODEL_PTLENS, 35.f, {-0.065f, 0.023f, 0.038f}};
    lfLensCalibTCA t = {LF_TCA_MODEL_POLY3, 35.f, {1.005f, 0.99f, 0.027f, -0.027f, 0.002f, -0.003f}};
    lfModifier *modifier = lf_modifier_new(&lens, 1.72f, width, height);
    lf_modifier_add_coord_callback_distortion(modifier, &d, false);
    lf_modifier_add_subpixel_callback_TCA(modifier, &t, false);

    std::vector<float> storage(width * height * 6 + 4);
    uintptr_t address = reinterpret_cast<uintptr_t>(storage.data());
    float *output = storage.data() + ((16 - (address & 15)) & 15) / sizeof(float);
    auto bench = [&](const char *label, auto apply, int rows, int iterations) {
        apply(modifier, 0, 0, width, rows, output);
        const auto start = clock::now();
        for (int i = 0; i < iterations; ++i)
            apply(modifier, 0, 0, width, rows, output);
        const auto ns = std::chrono::duration<double, std::nano>(clock::now() - start).count() / iterations;
        std::printf("%s %.1f ns/call\n", label, ns);
    };
    bench("geometry row", lf_modifier_apply_geometry_distortion, 1, 2000);
    bench("subpixel row", lf_modifier_apply_subpixel_distortion, 1, 2000);
    bench("combined row", lf_modifier_apply_subpixel_geometry_distortion, 1, 2000);
    bench("geometry frame", lf_modifier_apply_geometry_distortion, height, 20);
    bench("subpixel frame", lf_modifier_apply_subpixel_distortion, height, 20);
    bench("combined frame", lf_modifier_apply_subpixel_geometry_distortion, height, 20);
    lfLensCalibVignetting v = {LF_VIGNETTING_MODEL_PA, 35.f, 2.8f, 0.8f, {-0.34f, 0.067f, -0.03f}};
    lf_modifier_add_color_callback_vignetting(modifier, &v, LF_PF_F32, false);
    auto color = [](auto *m, float x, float y, int width, int height, float *pixels) {
        return lf_modifier_apply_color_modification(
            m, pixels, x, y, width, height, LF_CR_4(RED,GREEN,BLUE,UNKNOWN), width * 4 * sizeof(float));
    };
    std::fill(output, output + width * height * 4, 0.21f);
    bench("F32 RGBA color row", color, 1, 2000);
    std::fill(output, output + width * height * 4, 0.21f);
    bench("F32 RGBA color frame", color, height, 20);

    lf_modifier_destroy(modifier);
}

int main(int argc, char **argv)
{
    wchar_t module[MAX_PATH];
    if (!GetModuleFileNameW(GetModuleHandleW(L"liblensfun.dll"), module, MAX_PATH))
        return 3;
    std::fwprintf(stderr, L"Oracle DLL: %ls\n", module);
    std::fwprintf(stderr, L"Oracle CPU flags: 0x%x\n", cpu_flags());
    if (argc == 2 && std::strcmp(argv[1], "--bench") == 0)
        benchmark();
    else {
        _setmode(_fileno(stdout), _O_BINARY);
        if (argc == 2 && std::strcmp(argv[1], "--geometry") == 0)
            geometry_sweep();
        else if (argc == 2 && std::strcmp(argv[1], "--color") == 0) {
            color_format_sweep<uint8_t>(LF_PF_U8);
            color_format_sweep<uint16_t>(LF_PF_U16);
            color_format_sweep<uint32_t>(LF_PF_U32);
            color_format_sweep<float>(LF_PF_F32);
            color_format_sweep<double>(LF_PF_F64);
        } else
            sweep();
    }
    return std::ferror(stdout) ? 4 : 0;
}




