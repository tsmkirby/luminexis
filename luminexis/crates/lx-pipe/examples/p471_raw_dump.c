/* P4-71 read-only corpus converter. Link against the locally installed LibRaw.
 * Output: little-endian width, height and filter word (u32), followed by a
 * center-cropped, black-subtracted, white-normalized f32 mosaic. This is a
 * common numerical input for the two RCD implementations, not a decoder gate.
 */
#include <libraw/libraw.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv)
{
    if (argc != 5) {
        fprintf(stderr, "usage: p471_raw input.raw output.f32 width height\n");
        return 1;
    }
    libraw_data_t *raw = libraw_init(0);
    if (!raw) return 2;
    int status = libraw_open_file(raw, argv[1]);
    if (!status) status = libraw_unpack(raw);
    if (status || !raw->rawdata.raw_image) {
        fprintf(stderr, "LibRaw: %s\n", libraw_strerror(status));
        libraw_close(raw);
        return 3;
    }
    unsigned width = (unsigned)atoi(argv[3]);
    unsigned height = (unsigned)atoi(argv[4]);
    unsigned raw_width = raw->sizes.raw_width;
    unsigned raw_height = raw->sizes.raw_height;
    if (!width || !height || width > raw_width || height > raw_height ||
        raw->color.maximum <= raw->color.black) {
        libraw_close(raw);
        return 4;
    }
    unsigned x0 = ((raw_width - width) / 2) & ~1u;
    unsigned y0 = ((raw_height - height) / 2) & ~1u;
    unsigned pitch = raw->sizes.raw_pitch / 2;
    if (!pitch) pitch = raw_width;
    fprintf(stderr, "raw %ux%u pitch %u crop %u,%u %ux%u filters %08x black %u max %u margins %u,%u\n",
            raw_width, raw_height, pitch, x0, y0, width, height, raw->idata.filters,
            raw->color.black, raw->color.maximum, raw->sizes.left_margin, raw->sizes.top_margin);
    FILE *output = fopen(argv[2], "wb");
    if (!output) {
        libraw_close(raw);
        return 5;
    }
    float *row = malloc(width * sizeof(float));
    if (!row) {
        fclose(output);
        libraw_close(raw);
        return 6;
    }
    uint32_t header[3] = {width, height, raw->idata.filters};
    int failed = fwrite(header, sizeof(uint32_t), 3, output) != 3;
    float scale = 1.0f / (float)(raw->color.maximum - raw->color.black);
    for (unsigned y = 0; y < height && !failed; ++y) {
        for (unsigned x = 0; x < width; ++x) {
            float sample = (float)raw->rawdata.raw_image[(y + y0) * pitch + x + x0];
            row[x] = (sample - (float)raw->color.black) * scale;
        }
        failed = fwrite(row, sizeof(float), width, output) != width;
    }
    free(row);
    fclose(output);
    libraw_close(raw);
    return failed ? 7 : 0;
}
