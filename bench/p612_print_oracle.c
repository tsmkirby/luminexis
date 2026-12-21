/* Offscreen harness for the pinned darktable print objects. */
#include "common/printing.h"
#include "common/printprof.h"
#include <omp.h>

/* Live v2.4 sRGB output profile parameters from common/colorspaces.c. */
static cmsHPROFILE srgb_output(void)
{
  const cmsCIExyY white = { 0.31271, 0.32902, 1.0 };
  const cmsCIExyYTRIPLE primaries = { { 0.64, 0.33, 1 }, { 0.30, 0.60, 1 }, { 0.15, 0.06, 1 } };
  const double params[] = { 2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045 };
  cmsToneCurve *curve = cmsBuildParametricToneCurve(NULL, 4, params);
  cmsToneCurve *curves[] = { curve, curve, curve };
  cmsHPROFILE profile = cmsCreateRGBProfile(&white, &primaries, curves);
  cmsFreeToneCurve(curve);
  if(profile) cmsSetProfileVersion(profile, 2.4);
  return profile;
}

int main(int argc, char **argv)
{
  if(argc != 15) return 2;
  cmsHPROFILE input = strcmp(argv[1], "-") == 0 ? srgb_output() : cmsOpenProfileFromFile(argv[1], "r");
  cmsHPROFILE output = cmsOpenProfileFromFile(argv[2], "r");
  if(!input || !output) return 3;
  const int depth = atoi(argv[5]);
  const int width = atoi(argv[6]);
  const int height = atoi(argv[7]);
  const size_t count = (size_t)width * height * 3;
  const size_t size = depth == 16 ? 2 : 1;
  void *buffer = malloc(count * size);
  FILE *source = fopen(argv[3], "rb");
  if(!buffer || !source || fread(buffer, size, count, source) != count) return 4;
  fclose(source);
  const double start = omp_get_wtime();
  if(dt_apply_printer_profile(&buffer, width, height, depth, input, output,
                              atoi(argv[8]), atoi(argv[9]))) return 5;
  const double ms = (omp_get_wtime() - start) * 1000.0;
  dt_images_box sheet;
  dt_printing_clear_boxes(&sheet);
  sheet.count = 1;
  sheet.box[0].pos = (dt_image_pos){ 0, 0, 1, 1 };
  dt_printing_setup_page(&sheet, strtof(argv[10], NULL), strtof(argv[11], NULL), atoi(argv[12]));
  /* Use the already supplied image dimensions. Avoid the catalogue lookup. */
  dt_printing_setup_image(&sheet, 0, NO_IMGID, width, height, atoi(argv[13]));
  const int page_width = (int)sheet.page_width;
  const int page_height = (int)sheet.page_height;
  const int x = (int)sheet.box[0].print.x;
  const int y = (int)(sheet.page_height - sheet.box[0].print.y - height);
  if(x < 0 || y < 0 || x + width > page_width || y + height > page_height) return 6;
  const size_t page_size = (size_t)page_width * page_height * 3;
  unsigned char *page = malloc(page_size);
  if(!page) return 7;
  memset(page, 255, page_size);
  for(int row = 0; row < height; row++)
    memcpy(page + ((size_t)(y + row) * page_width + x) * 3,
           (unsigned char *)buffer + (size_t)row * width * 3, (size_t)width * 3);
  FILE *tile_result = fopen(argv[4], "wb");
  FILE *page_result = fopen(argv[14], "wb");
  if(!tile_result || !page_result || fwrite(&ms, sizeof(ms), 1, tile_result) != 1
      || fwrite(buffer, 1, count, tile_result) != count
      || fwrite(page, 1, page_size, page_result) != page_size) return 8;
  fclose(tile_result);
  fclose(page_result);
  free(buffer);
  free(page);
  cmsCloseProfile(input);
  cmsCloseProfile(output);
  return 0;
}
