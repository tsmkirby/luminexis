/* SPDX-License-Identifier: GPL-3.0-or-later */
#include <exiv2/exiv2.hpp>

// Match the darktable 5.6.2 Windows build's Exiv2 0.27.7 interpretation
// of the maker notes that contribute to exposure's highlight compensation.
extern "C" float dtb_export_highlight_bias(const char *path, float native_bias)
{
  try
  {
    auto image = Exiv2::ImageFactory::open(path);
    image->readMetadata();
    const auto &exif = image->exifData();
    const auto pentax = exif.findKey(Exiv2::ExifKey("Exif.Pentax.DynamicRangeExpansion"));
    if(pentax != exif.end())
    {
      // The 0.27 path reads the first formatted byte of the undefined value.
      const auto bytes = pentax->toString();
      return !bytes.empty() && bytes.front() == '1' ? 1.0f : 0.0f;
    }
    const auto development = exif.findKey(Exiv2::ExifKey("Exif.Fujifilm.DevelopmentDynamicRange"));
    const auto automatic = exif.findKey(Exiv2::ExifKey("Exif.Fujifilm.AutoDynamicRange"));
    if(development == exif.end() && automatic != exif.end())
      return 0.0f; // 0.27.7 does not recognize AutoDynamicRange.
  }
  catch(const Exiv2::Error &)
  {
    // Preserve the metadata already read during import if it cannot be reread.
  }
  return native_bias;
}
