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
#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#endif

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

static int dump(const char *input, const char *output, FILE *stream)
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
  const int streamed = strcmp(output, "-") == 0;
  FILE *out = streamed ? stream : fopen(output, "wb");
  const size_t size = (result == DT_IMAGEIO_OK && buffer.buf)
                      ? (size_t)image.width * image.height * dt_iop_buffer_dsc_to_bpp(&image.buf_dsc) : 0;
  int failed = out == NULL;
  if(out)
  {
    fprintf(out, "LXRAWSPEED-DLL 1\nresult=%d\n", (int)result);
    if(streamed) fprintf(out, "payload_bytes=%zu\n", size);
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
      if(fwrite(buffer.buf, 1, size, out) != size)
      {
        perror("write RAW pixels");
        failed = 1;
      }
    }
    else
    {
      fputc('\n', out);
      if(result == DT_IMAGEIO_OK)
      {
        fprintf(stderr, "%s: RAW loader returned success without a pixel buffer\n", input);
        failed = 1;
      }
    }
    const int flush_failed = fflush(out) != 0;
    if(flush_failed || ferror(out))
    {
      perror("flush RAW record");
      failed = 1;
    }
    if(!streamed && fclose(out))
    {
      perror("close RAW dump");
      failed = 1;
    }
  }
  if(failed) fprintf(stderr, "%s: could not write complete RAW record to %s\n", input, output);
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
  FILE *stream = NULL;
  for(int i = 7; i < argc; i += 2)
  {
    if(strcmp(argv[i], "-") != 0) continue;
#ifdef _WIN32
    // Keep the original stdout for the binary records. Route darktable's
    // diagnostic stdout to stderr before loading or initializing anything.
    const int output_fd = _dup(_fileno(stdout));
    if(output_fd < 0 || _dup2(_fileno(stderr), _fileno(stdout)) != 0
       || _setmode(output_fd, _O_BINARY) < 0 || !(stream = _fdopen(output_fd, "wb")))
    {
      perror("open RAW record stream");
      return 2;
    }
    break;
#else
    fprintf(stderr, "RAW record streaming is available on Windows\n");
    return 2;
#endif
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
    failed |= dump(argv[i], argv[i + 1], stream);
  dt_cleanup();
  if(stream && fclose(stream))
  {
    perror("close RAW record stream");
    failed = 1;
  }
  return failed ? 4 : 0;
}

