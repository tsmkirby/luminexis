#include <libraw/libraw.h>
#include <cstdio>
#include <cstring>
#include <vector>

#include "crx_types.h"

int crxSetupImageData(crx_data_header_t *, CrxImage *, int16_t *, int64_t, int64_t, uint8_t *, int32_t);
int crxFreeImageData(CrxImage *);

static bool dump_crx_media(FILE *out, LibRaw_abstract_datastream *input, crx_data_header_t h)
{
    if (h.mdatHdrSize <= 0 || static_cast<unsigned>(h.mdatHdrSize) > h.MediaSize)
        return false;
    std::vector<uint8_t> headers(h.mdatHdrSize);
    if (input->seek(h.MediaOffset, SEEK_SET) ||
        input->read(headers.data(), 1, h.mdatHdrSize) != h.mdatHdrSize)
        return false;
    if (h.nPlanes == 4) {
        h.f_width >>= 1;
        h.f_height >>= 1;
        h.tileWidth >>= 1;
        h.tileHeight >>= 1;
    }

    // Setup stores pointers into this row pair and reads the media headers and QP.
    std::vector<int16_t> output(4 * static_cast<size_t>(h.f_width) + 2);
    CrxImage image{};
    image.input = input;
    if (crxSetupImageData(&h, &image, output.data(), h.MediaOffset, h.MediaSize,
                          headers.data(), h.mdatHdrSize)) {
        crxFreeImageData(&image);
        return false;
    }
    for (unsigned row = 0; row < image.tileRows; ++row) {
        for (unsigned column = 0; column < image.tileCols; ++column) {
            const auto &tile = image.tiles[row * image.tileCols + column];
            std::fprintf(out, "tile %u %u %u %u %u %u\n", column, row, tile.width,
                         tile.height, tile.mdatQPDataSize, tile.mdatExtraSize);
            for (unsigned plane = 0; plane < image.nPlanes; ++plane) {
                const auto &component = tile.comps[plane];
                std::fprintf(out, "plane %u %u\n", unsigned(component.supportsPartial),
                             unsigned(component.roundedBitsMask));
                for (unsigned band = 0; band < image.subbandCount; ++band) {
                    const auto &subband = component.subBands[band];
                    std::fprintf(out, "band %lld %u %d %d %u\n",
                                 static_cast<long long>(subband.dataSize), unsigned(subband.supportsPartial),
                                 subband.qParam, subband.qStepBase, subband.qStepMult);
                }
            }
            if (tile.qStep) {
                for (unsigned level = 0; level < image.levels; ++level) {
                    const auto &step = tile.qStep[level];
                    std::fprintf(out, "qp %d %d\n", step.width, step.height);
                    std::fwrite(step.qStepTbl, sizeof *step.qStepTbl, size_t(step.width) * step.height, out);
                    std::fputc('\n', out);
                }
            }
        }
    }
    crxFreeImageData(&image);
    std::fputs("crx end\n", out);
    return true;
}

extern "C" int dump_crx_track(FILE *out, libraw_data_t *raw)
{
    libraw_decoder_info_t decoder{};
    if (libraw_get_decoder_info(raw, &decoder) != 0 ||
        !decoder.decoder_name || std::strcmp(decoder.decoder_name, "crxLoadRaw()") != 0)
        return 0;

    auto *owner = static_cast<LibRaw *>(raw->parent_class);
    const auto &state = owner->get_internal_data_pointer()->unpacker_data;
    const int index = state.crx_track_selected;
    if (index < 0 || index >= LIBRAW_CRXTRACKS_MAXCOUNT)
        return 0;
    const auto &h = state.crx_header[index];
    std::fprintf(out,
        "track %d %u %lld %u\n"
        "cmp1 %d %d %d %d %d %d %d %d %d %d %d %d %d %d\n",
        index, raw->idata.raw_count, static_cast<long long>(h.MediaOffset), h.MediaSize,
        h.version, h.f_width, h.f_height, h.tileWidth, h.tileHeight, h.nBits,
        h.nPlanes, h.cfaLayout, h.encType, h.imageLevels, h.hasTileCols,
        h.hasTileRows, h.mdatHdrSize, h.medianBits);
    return dump_crx_media(out, owner->get_internal_data_pointer()->internal_data.input, h);
}

extern "C" void dump_process_histogram(FILE *out, libraw_data_t *raw)
{
    auto *owner = static_cast<LibRaw *>(raw->parent_class);
    const auto *histogram = owner->get_internal_data_pointer()->output_data.histogram;
    const size_t bytes = 4 * sizeof(*histogram);
    std::fprintf(out, "result.histogram %zu\n", bytes);
    std::fwrite(histogram, 1, bytes, out);
    std::fputc('\n', out);
}
