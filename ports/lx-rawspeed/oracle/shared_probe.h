// SPDX-License-Identifier: LGPL-2.1-or-later

#include "decompressors/LJpegDecoder.h"
#include "decompressors/UncompressedDecompressor.h"
#include "interpolators/Cr2sRawInterpolator.h"

#include <chrono>
#include <string>
#include <vector>

namespace {
using namespace rawspeed;

RawImage shared_probe(std::string_view name, unsigned iterations) {
  constexpr int width = 3200;
  constexpr int height = 2000;
  auto image = RawImage::create({width, height}, RawImageType::UINT16,
                                name == "sraw420" ? 3 : 1);
  auto pixels = image->getU16DataAsUncroppedArray2DRef();
  const auto tile = iRectangle2D(width, height);
  std::vector<uint8_t> bytes;
  std::vector<uint16_t> packed;
  if (name == "uncompressed") {
    bytes.resize(width * height * 3 / 2);
    for (size_t i = 0; i < bytes.size(); i += 3) {
      bytes[i] = 0xab;
      bytes[i + 1] = 0xc1;
      bytes[i + 2] = 0x23;
    }
  } else if (name == "ljpeg") {
    bytes = {0xff, 0xd8, 0xff, 0xc4, 0, 20, 0, 1};
    bytes.insert(bytes.end(), 16, 0);
    bytes.insert(bytes.end(), {0xff, 0xc3, 0, 11, 12, height >> 8,
                              height & 255, width >> 8, width & 255, 1,
                              1, 0x11, 0, 0xff, 0xda, 0, 8, 1, 1, 0, 1, 0, 0});
    bytes.insert(bytes.end(), width * height / 8, 0);
    bytes.insert(bytes.end(), {0xff, 0xd9, 0, 0, 0, 0, 0, 0});
  } else if (name == "sraw420") {
    image->metadata.subsampling = {2, 2};
    packed.resize(3 * width * height / 2);
    for (int i = 0; i < static_cast<int>(packed.size()); i += 6) {
      for (int j = 0; j < 4; ++j) packed[i + j] = (i + j) % 1024;
      packed[i + 4] = 16384 + (i % 257);
      packed[i + 5] = 16384 - (i % 127);
    }
  } else if (name == "scale") {
    image->blackLevelSeparateStorage = {16, 30, 27, 40};
    image->blackLevelSeparate = Array2DRef(image->blackLevelSeparateStorage.data(), 2, 2);
    image->whitePoint = 4095;
  } else {
    throw std::invalid_argument("unknown shared probe");
  }

  std::chrono::nanoseconds elapsed{};
  for (unsigned i = 0; i < iterations; ++i) {
    if (name == "scale") {
      for (int y = 0; y < height; ++y)
        for (int x = 0; x < width; ++x)
          pixels(y, x) = (x * 13 + y * 3) & 4095;
    }
    const auto start = std::chrono::steady_clock::now();
    if (name == "uncompressed") {
      ByteStream input(DataBuffer(Buffer(bytes.data(), bytes.size()), Endianness::little));
      UncompressedDecompressor decoder(input, image, tile, width * 3 / 2, 12, BitOrder::MSB);
      decoder.readUncompressedRaw();
    } else if (name == "ljpeg") {
      ByteStream input(DataBuffer(Buffer(bytes.data(), bytes.size()), Endianness::big));
      LJpegDecoder decoder(input, image);
      decoder.decode(0, 0, width, height, {width, height}, false);
    } else if (name == "sraw420") {
      Array2DRef<const uint16_t> input(packed.data(), 3 * width, height / 2);
      Cr2sRawInterpolator decoder(image, input, {256, 315, 288}, 17);
      decoder.interpolate(1);
    } else {
      image->scaleBlackWhite();
    }
    elapsed += std::chrono::steady_clock::now() - start;
  }
  std::cerr << name << " ns/op " << elapsed.count() / iterations << '\n';
  return image;
}
} // namespace
