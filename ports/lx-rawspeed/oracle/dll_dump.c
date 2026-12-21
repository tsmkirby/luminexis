// SPDX-License-Identifier: GPL-3.0-or-later
// Headless bridge to darktable's exported RawSpeed loader and full mipmap buffer.

#include "common/darktable.h"
#include "common/image.h"
#include "common/mipmap_cache.h"
#include "develop/format.h"
#include "imageio/imageio_rawspeed.h"
#ifdef LX_DUMP_LIBRAW
#include "imageio/imageio_libraw.h"
#endif

#include <inttypes.h>
#include <stdio.h>
#include <string.h>

static void string_field(FILE *out, const char *key, const char *value)
{
  fprintf(out, "%s=", key);
  for(const unsigned char *p = (const unsigned char *)value; *p; ++p)
    fprintf(out, "%02x", (unsigned int)*p);
  fputc('\n', out);
}

static uint32_t bits(float sample)
{
  uint32_t value;
  memcpy(&value, &sample, sizeof(value));
  return value;
}

static int dump(const char *input, const char *output)
{
  dt_image_t image;
  dt_image_init(&image);
  // The bridge is interested only in the RAW loader. Full EXIF import
  // can update GUI selection for certain DNG properties in this build.
  image.exif_inited = TRUE;
  dt_cache_entry_t entry = { 0 };
  dt_mipmap_buffer_t buffer = { .size = DT_MIPMAP_FULL, .cache_entry = &entry };

  const gint64 start = g_get_monotonic_time();
#ifdef LX_DUMP_LIBRAW
  dt_imageio_retval_t result = dt_imageio_open_libraw(&image, input, &buffer);
#else
  dt_imageio_retval_t result = dt_imageio_open_rawspeed(&image, input, &buffer);
#endif
  const gint64 elapsed = g_get_monotonic_time() - start;
  FILE *out = fopen(output, "wb");
  int failed = out == NULL;
  if(out)
  {
    fprintf(out, "LXRAWSPEED-DLL 1\nresult=%d\n", (int)result);
    if(result == DT_IMAGEIO_OK && buffer.buf)
    {
      fprintf(out, "uncropped_dimensions=%d,%d\ndimensions=%d,%d\ncrop_offset=%d,%d\n",
              image.width, image.height, image.p_width, image.p_height,
              image.crop_x, image.crop_y);
      fprintf(out, "bpp=%zu\nchannels=%d\nfilters=%" PRIu32 "\nraw_black_level=%u\n",
              dt_iop_buffer_dsc_to_bpp(&image.buf_dsc), image.buf_dsc.channels,
              image.buf_dsc.filters, (unsigned)image.raw_black_level);
      fprintf(out, "decode_us=%" G_GINT64_FORMAT "\n", elapsed);
      fputs("black_separate=", out);
      for(int i = 0; i < 4; ++i)
        fprintf(out, "%u,", (unsigned)image.raw_black_level_separate[i]);
      fputs("\nxtrans=", out);
      if(image.buf_dsc.filters == 9u)
        for(int y = 0; y < 6; ++y)
          for(int x = 0; x < 6; ++x)
            fprintf(out, "%u,", (unsigned)image.buf_dsc.xtrans[y][x]);
      fputc('\n', out);
      fprintf(out, "white_point=%u\nfuji_rotation_pos=%d\npixel_aspect_ratio_bits=%" PRIu32 "\n",
              (unsigned)image.raw_white_point, image.fuji_rotation_pos,
              bits(image.pixel_aspect_ratio));
      string_field(out, "canonical_make", image.camera_maker);
      string_field(out, "canonical_model", image.camera_model);
      string_field(out, "canonical_alias", image.camera_alias);
      fputs("white_balance_bits=", out);
      for(int i = 0; i < 4; ++i)
        fprintf(out, "%" PRIu32 ",", bits(image.wb_coeffs[i]));
      fputs("\n\n", out);
      const size_t size = (size_t)image.width * image.height * dt_iop_buffer_dsc_to_bpp(&image.buf_dsc);
      failed = fwrite(buffer.buf, 1, size, out) != size;
    }
    else
    {
      fputc('\n', out);
      if(result == DT_IMAGEIO_OK) failed = 1;
    }
    failed |= fclose(out) != 0;
  }
  if(entry.data && buffer.buf) dt_free_align(entry.data);
  return failed;
}

int main(int argc, char **argv)
{
  if(argc < 8 || argc % 2 != 0)
  {
    fprintf(stderr, "usage: dll_dump datadir moduledir configdir cachedir tmpdir input.raw output.lxd [input.raw output.lxd ...]\n");
    return 2;
  }
  char *args[] = {
    "lx-rawspeed-dll-dump",
    "--datadir", argv[1], "--moduledir", argv[2], "--configdir", argv[3],
    "--cachedir", argv[4], "--tmpdir", argv[5], "--library", ":memory:",
    "--conf", "write_sidecar_files=never", "--conf", "opencl=FALSE",
    "--disable-opencl", NULL
  };
  if(dt_init((int)(sizeof(args) / sizeof(*args)) - 1, args, FALSE, FALSE, NULL))
    return 3;
  int failed = 0;
  for(int i = 6; i < argc; i += 2)
    failed |= dump(argv[i], argv[i + 1]);
  dt_cleanup();
  return failed ? 4 : 0;
}

