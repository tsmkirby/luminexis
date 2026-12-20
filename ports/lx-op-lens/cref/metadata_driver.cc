/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "common/darktable.h"
#include "common/exif.h"
#include <windows.h>

int main(int argc, char **argv)
{
  if(argc < 4) return 2;
  HMODULE library = LoadLibraryA(argv[1]);
  if(!library)
  {
    fprintf(stderr, "LoadLibrary failed: %lu\n", GetLastError());
    return 3;
  }
  auto *state = reinterpret_cast<darktable_t *>(GetProcAddress(library, "darktable"));
  using Extract = decltype(&dt_exif_img_check_additional_tags);
  auto extract = reinterpret_cast<Extract>(GetProcAddress(library, "dt_exif_img_check_additional_tags"));
  if(!state || !extract) return 4;
  dt_pthread_mutex_init(&state->exiv2_threadsafe, nullptr);
  FILE *output = fopen(argv[2], "wb");
  if(!output) return 5;
  for(int i = 3; i < argc; ++i)
  {
    dt_image_t image = {};
    extract(&image, argv[i]);
    if(fwrite(&image.exif_correction_type, sizeof image.exif_correction_type, 1, output) != 1 ||
       fwrite(&image.exif_correction_data, sizeof image.exif_correction_data, 1, output) != 1)
      return 6;
    g_list_free_full(image.dng_gain_maps, g_free);
  }
  dt_pthread_mutex_destroy(&state->exiv2_threadsafe);
  return fclose(output);
}
