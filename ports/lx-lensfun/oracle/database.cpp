// Lensfun 0.3.4 DLL database oracle.
// SPDX-License-Identifier: LGPL-3.0-only

#include <lensfun/lensfun.h>
#include <windows.h>
#include <fcntl.h>
#include <io.h>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <cwchar>
#include <fstream>
#include <sstream>
#include <cstdlib>
#include <unordered_map>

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
    static_assert(sizeof(bits) == sizeof(value));
    std::memcpy(&bits, &value, sizeof(bits));
    word(bits);
}

static void string(const char *value)
{
    if (!value) {
        word(UINT32_MAX);
        return;
    }
    size_t length = std::strlen(value);
    word(length);
    std::fwrite(value, 1, length, stdout);
}

template<typename T, typename Emit>
static void list(T *const *items, Emit emit)
{
    size_t size = 0;
    while (items && items[size])
        ++size;
    word(size);
    for (size_t i = 0; i < size; ++i)
        emit(items[i]);
}

static void localized(const char *value)
{
    string(value);
    size_t count = 0;
    if (value) {
        const char *first = value + std::strlen(value) + 1;
        const char *entry = first;
        while (*entry) {
            entry += std::strlen(entry) + 1;
            entry += std::strlen(entry) + 1;
            ++count;
        }
        word(count);
        for (entry = first; count; --count) {
            string(entry);
            entry += std::strlen(entry) + 1;
            string(entry);
            entry += std::strlen(entry) + 1;
        }
    } else {
        word(count);
    }
}

template<size_t N>
static void terms(const float (&values)[N])
{
    for (float value : values)
        real(value);
}

static void mount(const lfMount *value)
{
    localized(value->Name);
    list(value->Compat, string);
}

static void camera(const lfCamera *value)
{
    localized(value->Maker);
    localized(value->Model);
    localized(value->Variant);
    string(value->Mount);
    real(value->CropFactor);
}

static void lens(const lfLens *value)
{
    localized(value->Maker);
    localized(value->Model);
    real(value->MinFocal);
    real(value->MaxFocal);
    real(value->MinAperture);
    real(value->MaxAperture);
    list(value->Mounts, string);
    real(value->CenterX);
    real(value->CenterY);
    real(value->CropFactor);
    real(value->AspectRatio);
    word(value->Type);
    list(value->CalibDistortion, [](const lfLensCalibDistortion *c) {
        word(c->Model); real(c->Focal); terms(c->Terms);
    });
    list(value->CalibTCA, [](const lfLensCalibTCA *c) {
        word(c->Model); real(c->Focal); terms(c->Terms);
    });
    list(value->CalibVignetting, [](const lfLensCalibVignetting *c) {
        word(c->Model); real(c->Focal); real(c->Aperture); real(c->Distance); terms(c->Terms);
    });
    list(value->CalibCrop, [](const lfLensCalibCrop *c) {
        word(c->CropMode); real(c->Focal); terms(c->Crop);
    });
    list(value->CalibFov, [](const lfLensCalibFov *c) {
        real(c->Focal); real(c->FieldOfView);
    });
    list(value->CalibRealFocal, [](const lfLensCalibRealFocal *c) {
        real(c->Focal); real(c->RealFocal);
    });
}

template<typename T>
static std::unordered_map<const T *, uint32_t> ids(const T *const *items)
{
    std::unordered_map<const T *, uint32_t> result;
    for (uint32_t i = 0; items[i]; ++i)
        result.emplace(items[i], i);
    return result;
}

template<typename T>
static void results(const T **items, const std::unordered_map<const T *, uint32_t> &index, bool scored)
{
    list(items, [&](const T *item) {
        word(index.at(item));
        if (scored)
            word(item->Score);
    });
    lf_free(items);
}

static void searches(const lfDatabase *db)
{
    const auto mounts = lf_db_get_mounts(db);
    const auto cameras = lf_db_get_cameras(db);
    const auto lenses = lf_db_get_lenses(db);
    const auto mount_ids = ids(mounts);
    const auto camera_ids = ids(cameras);
    const auto lens_ids = ids(lenses);

    for (size_t i = 0; mounts[i]; ++i) {
        word(mount_ids.at(lf_db_find_mount(db, mounts[i]->Name)));
        string(lf_db_mount_name(db, mounts[i]->Name));
    }

    for (size_t i = 0; cameras[i]; ++i) {
        const auto c = cameras[i];
        results(lf_db_find_cameras(db, c->Maker, c->Model), camera_ids, false);
        results(lf_db_find_cameras(db, nullptr, c->Model), camera_ids, false);
        for (int flags : {0, 1})
            results(lf_db_find_cameras_ext(db, c->Maker, c->Model, flags), camera_ids, true);
        for (int flags : {0, 2})
            results(lf_db_find_lenses_hd(db, c, nullptr, nullptr, flags), lens_ids, true);
    }
    for (size_t i = 0; lenses[i]; ++i) {
        const auto l = lenses[i];
        for (int flags : {0, 1, 2, 3})
            results(lf_db_find_lenses_hd(db, nullptr, l->Maker, l->Model, flags), lens_ids, true);
        for (int flags : {0, 1, 2, 3})
            results(lf_db_find_lenses(db, l, flags), lens_ids, true);
    }
}


static void descriptions()
{
    auto emit = [&](auto describe, auto model) {
        const char *details = nullptr;
        const lfParameter **parameters = nullptr;
        string(describe(model, &details, &parameters));
        string(details);
        list(parameters, [](const lfParameter *p) {
            string(p->Name); real(p->Min); real(p->Max); real(p->Default);
        });
    };
    for (int model = 0; model < 4; ++model)
        emit(lf_get_distortion_model_desc, static_cast<lfDistortionModel>(model));
    for (int model = 0; model < 3; ++model)
        emit(lf_get_tca_model_desc, static_cast<lfTCAModel>(model));
    for (int model = 0; model < 2; ++model)
        emit(lf_get_vignetting_model_desc, static_cast<lfVignettingModel>(model));
    for (int model = 0; model < 3; ++model)
        emit(lf_get_crop_desc, static_cast<lfCropMode>(model));
    for (int type = 0; type < 9; ++type) {
        const char *details = nullptr;
        string(lf_get_lens_type_desc(static_cast<lfLensType>(type), &details));
        string(details);
        word(0);
    }
}

static void interpolation(const lfLens *lens)
{
    auto sample = [&](float focal) {
        lfLensCalibDistortion d;
        const bool have_d = lf_lens_interpolate_distortion(lens, focal, &d);
        word(have_d);
        if (have_d) {
            word(d.Model); real(d.Focal); terms(d.Terms);
        }
        lfLensCalibTCA tca;
        const bool have_tca = lf_lens_interpolate_tca(lens, focal, &tca);
        word(have_tca);
        if (have_tca) {
            word(tca.Model); real(tca.Focal); terms(tca.Terms);
        }
        lfLensCalibCrop crop;
        const bool have_crop = lf_lens_interpolate_crop(lens, focal, &crop);
        word(have_crop);
        if (have_crop) {
            word(crop.CropMode); real(crop.Focal); terms(crop.Crop);
        }
        lfLensCalibFov fov;
        const bool have_fov = lf_lens_interpolate_fov(lens, focal, &fov);
        word(have_fov);
        if (have_fov) {
            real(fov.Focal); real(fov.FieldOfView);
        }
        lfLensCalibRealFocal rf;
        const bool have_rf = lf_lens_interpolate_real_focal(lens, focal, &rf);
        word(have_rf);
        if (have_rf) {
            real(rf.Focal); real(rf.RealFocal);
        }
    };
    auto vignette = [&](float focal, float aperture, float distance) {
        lfLensCalibVignetting vig;
        const bool have_vig = lf_lens_interpolate_vignetting(lens, focal, aperture, distance, &vig);
        word(have_vig);
        if (have_vig) {
            word(vig.Model); real(vig.Focal); real(vig.Aperture); real(vig.Distance); terms(vig.Terms);
        }
    };
    for (int i = -2; i <= 18; ++i) {
        const float focal = lens->MinFocal + (lens->MaxFocal - lens->MinFocal) * (i / 16.0f);
        sample(focal);
        for (float aperture : {1.0f, 1.4f, 2.8f, 4.0f, 5.6f, 8.0f, 22.0f})
            for (float distance : {0.05f, 0.25f, 0.5f, 1.0f, 3.75f, 20.0f, 1000.0f})
                vignette(focal, aperture, distance);
    }
    auto exact = [&](auto items) {
        for (size_t i = 0; items && items[i]; ++i)
            sample(items[i]->Focal);
    };
    exact(lens->CalibDistortion);
    exact(lens->CalibTCA);
    exact(lens->CalibCrop);
    exact(lens->CalibFov);
    exact(lens->CalibRealFocal);
    for (size_t i = 0; lens->CalibVignetting && lens->CalibVignetting[i]; ++i) {
        const auto v = lens->CalibVignetting[i];
        vignette(v->Focal, v->Aperture, v->Distance);
    }
}

static void corpus_searches(const lfDatabase *db, const char *file)
{
    const auto camera_ids = ids(lf_db_get_cameras(db));
    const auto lens_ids = ids(lf_db_get_lenses(db));
    std::ifstream input(file);
    if (!input)
        std::exit(5);
    std::string line;
    while (std::getline(input, line)) {
        if (!line.empty() && line.back() == '\r')
            line.pop_back();
        std::stringstream row(line);
        std::string fields[4];
        for (auto &field : fields)
            std::getline(row, field, '\t');
        const auto cameras = lf_db_find_cameras(db, fields[0].c_str(), fields[1].c_str());
        list(cameras, [&](const lfCamera *c) { word(camera_ids.at(c)); });
        const lfCamera *camera = cameras ? cameras[0] : nullptr;
        for (int flags : {0, 1, 2, 3}) {
            results(lf_db_find_cameras_ext(db, fields[0].c_str(), fields[1].c_str(), flags), camera_ids, true);
            results(lf_db_find_lenses_hd(db, camera, fields[2].c_str(), fields[3].c_str(), flags), lens_ids, true);
            results(lf_db_find_lenses_hd(db, camera, nullptr, fields[3].c_str(), flags), lens_ids, true);
        }
        lf_free(cameras);
    }
}


static void modifier_results(const lfLens *lens)
{
    constexpr int width = 9;
    constexpr int height = 5;
    alignas(16) float coords[width * height * 6] = {};
    alignas(16) float pixels[width * height * 4];
    for (int i : {0, 1, 2}) {
        const float focal = lens->MinFocal + (lens->MaxFocal - lens->MinFocal) * (i / 2.0f);
        for (bool reverse : {false, true}) {
            auto *modifier = lf_modifier_new(lens, lens->CropFactor, width, height);
            const float aperture = lens->MinAperture > 0 ? lens->MinAperture : 4.0f;
            const float scale = i == 1 ? 0.94f : 1.0f;
            word(lf_modifier_initialize(modifier, lens, LF_PF_F32, focal, aperture,
                0.75f + i * 3.0f, scale, LF_RECTILINEAR, LF_MODIFY_ALL, reverse));
            bool applied = lf_modifier_apply_subpixel_geometry_distortion(modifier, 0.0f, 0.0f, width, height, coords);
            word(applied);
            if (applied)
                for (float value : coords)
                    real(value);

            for (size_t j = 0; j < sizeof(pixels) / sizeof(*pixels); ++j)
                pixels[j] = (static_cast<float>(j % 13) - 1.0f) / 11.0f;
            applied = lf_modifier_apply_color_modification(modifier, pixels, 0.0f, 0.0f, width, height,
                LF_CR_4(RED,GREEN,BLUE,UNKNOWN), width * 4 * sizeof(float));
            word(applied);
            if (applied)
                for (float value : pixels)
                    real(value);
            lf_modifier_destroy(modifier);
        }
    }
}

int main(int argc, char **argv)
{
    if (argc != 3)
        return 2;
    wchar_t module[MAX_PATH];
    if (!GetModuleFileNameW(GetModuleHandleW(L"liblensfun.dll"), module, MAX_PATH))
        return 3;
    std::fwprintf(stderr, L"Oracle DLL: %ls\n", module);
    _setmode(_fileno(stdout), _O_BINARY);
    lfDatabase *db = lf_db_new();
    if (!lf_db_load_directory(db, argv[1])) {
        lf_db_destroy(db);
        return 1;
    }
    list(lf_db_get_mounts(db), mount);
    list(lf_db_get_cameras(db), camera);
    list(lf_db_get_lenses(db), lens);
    searches(db);
    descriptions();
    corpus_searches(db, argv[2]);
    const auto lenses = lf_db_get_lenses(db);
    for (size_t i = 0; lenses[i]; ++i)
        interpolation(lenses[i]);
    for (size_t i = 0; lenses[i]; ++i)
        modifier_results(lenses[i]);
    char *xml = lf_db_save(lf_db_get_mounts(db), lf_db_get_cameras(db), lf_db_get_lenses(db));
    string(xml);
    lf_free(xml);
    lf_db_destroy(db);
    return std::ferror(stdout) ? 4 : 0;
}









