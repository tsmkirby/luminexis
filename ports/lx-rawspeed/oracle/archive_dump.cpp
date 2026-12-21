// SPDX-License-Identifier: LGPL-2.1-or-later
// Trace the public RawImage state from darktable's vendored RawSpeed archive.

#include "adt/DefaultInitAllocatorAdaptor.h"
#include "common/RawImage.h"
#include "common/RawspeedException.h"
#include "decoders/RawDecoder.h"
#include "decoders/RawDecoderException.h"
#include "io/FileIOException.h"
#include "io/FileReader.h"
#include "io/IOException.h"
#include "metadata/CameraMetaData.h"
#include "metadata/CameraMetadataException.h"
#include "parsers/CiffParserException.h"
#include "parsers/FiffParserException.h"
#include "parsers/RawParser.h"
#include "parsers/TiffParserException.h"

#include <bit>
#include <chrono>
#include <cstdint>
#include <cstdlib>
#include <fstream>
#include <iostream>
#include <memory>
#include <stdexcept>
#include <string_view>

#include "shared_probe.h"

static_assert(std::endian::native == std::endian::little);

extern "C" int rawspeed_get_number_of_processor_cores() {
  const char* value = std::getenv("OMP_NUM_THREADS");
  int count = value ? std::atoi(value) : 1;
  return count > 0 ? count : 1;
}

namespace {
using namespace rawspeed;

void hex(std::ostream& out, std::string_view value) {
  constexpr std::string_view digits = "0123456789abcdef";
  for (unsigned char byte : value)
    out << digits[byte >> 4] << digits[byte & 15];
}

void string_field(std::ostream& out, std::string_view key,
                  std::string_view value) {
  out << key << '=';
  hex(out, value);
  out << '\n';
}

void point_field(std::ostream& out, std::string_view key, iPoint2D point) {
  out << key << '=' << point.x << ',' << point.y << '\n';
}

void dump(std::ostream& out, RawImage& image, bool no_samples) {
  const auto uncropped = image->getUncroppedDim();
  const bool is_float = image->getDataType() == RawImageType::F32;
  out << "LXRAWSPEED 1\nstatus=ok\n";
  point_field(out, "dimensions", image->dim);
  point_field(out, "uncropped_dimensions", uncropped);
  point_field(out, "crop_offset", image->getCropOffset());
  out << "type=" << (is_float ? "f32" : "u16")
      << "\ncpp=" << image->getCpp() << "\nbpp=" << image->getBpp()
      << "\npitch=" << image->pitch << "\npadding=" << image->padding
      << "\nis_cfa=" << image->isCFA << '\n';
  const auto cfa_size = image->cfa.getSize();
  point_field(out, "cfa_size", cfa_size);
  out << "cfa=";
  for (int y = 0; y < cfa_size.y; ++y) {
    for (int x = 0; x < cfa_size.x; ++x)
      out << int(image->cfa.getColorAt(x, y)) << ',';
  }
  out << "\nblack_level=" << image->blackLevel << "\nblack_level_separate=";
  if (image->blackLevelSeparate) {
    const auto& black = *image->blackLevelSeparate;
    out << black.width() << ',' << black.height() << ':';
    for (int y = 0; y < black.height(); ++y)
      for (int x = 0; x < black.width(); ++x)
        out << black(y, x) << ',';
  } else {
    out << '-';
  }
  out << "\nwhite_point=";
  if (image->whitePoint)
    out << *image->whitePoint;
  else
    out << '-';

  out << "\nblack_areas=";
  for (const auto& area : image->blackAreas)
    out << area.offset << ',' << area.size << ',' << area.isVertical << ';';
  out << "\nbad_pixel_positions=";
  for (auto pos : image->mBadPixelPositions)
    out << pos << ',';
  out << "\nbad_pixel_map_pitch=" << image->mBadPixelMapPitch
      << "\nbad_pixel_map=";
  if (!image->mBadPixelMap.empty())
    hex(out, {reinterpret_cast<const char*>(image->mBadPixelMap.data()),
              image->mBadPixelMap.size()});
  out << "\ndither_scale=" << image->mDitherScale
      << "\nno_samples=" << no_samples << '\n';

  const auto& meta = image->metadata;
  out << "pixel_aspect_ratio_bits="
      << std::bit_cast<uint64_t>(meta.pixelAspectRatio)
      << "\nwhite_balance_bits=";
  if (meta.wbCoeffs) {
    for (float coefficient : *meta.wbCoeffs)
      out << std::bit_cast<uint32_t>(coefficient) << ',';
  } else {
    out << '-';
  }
  out << "\ncolor_matrix=";
  for (const auto& rational : meta.colorMatrix)
    out << rational.num << ',' << rational.den << ';';
  out << "\nfuji_rotation_pos=" << meta.fujiRotationPos << '\n';
  point_field(out, "subsampling", meta.subsampling);
  string_field(out, "make", meta.make);
  string_field(out, "model", meta.model);
  string_field(out, "mode", meta.mode);
  string_field(out, "canonical_make", meta.canonical_make);
  string_field(out, "canonical_model", meta.canonical_model);
  string_field(out, "canonical_alias", meta.canonical_alias);
  string_field(out, "canonical_id", meta.canonical_id);
  out << "iso_speed=" << meta.isoSpeed << '\n';

  const auto errors = image->getErrors();
  out << "errors=";
  for (const auto& error : errors) {
    hex(out, error);
    out << ';';
  }
  out << "\n\n";

  // The uncropped pixels preserve both the image and the black-area samples.
  // Omit allocator padding, whose bytes are unspecified.
  const auto samples = image->getByteDataAsUncroppedArray2DRef();
  for (int y = 0; y < samples.height(); ++y)
    out.write(reinterpret_cast<const char*>(&samples(y, 0)), samples.width());
}

const char* classify(const std::exception& error) {
  if (dynamic_cast<const FileIOException*>(&error)) return "FileIo";
  if (dynamic_cast<const IOException*>(&error)) return "Io";
  if (dynamic_cast<const CameraMetadataException*>(&error)) return "CameraMetadata";
  if (dynamic_cast<const TiffParserException*>(&error)) return "TiffParser";
  if (dynamic_cast<const CiffParserException*>(&error)) return "CiffParser";
  if (dynamic_cast<const FiffParserException*>(&error)) return "FiffParser";
  if (dynamic_cast<const RawParserException*>(&error)) return "RawParser";
  if (dynamic_cast<const RawDecoderException*>(&error)) return "RawDecoder";
  if (dynamic_cast<const RawspeedException*>(&error)) return "RawSpeed";
  if (dynamic_cast<const std::out_of_range*>(&error)) return "OutOfRange";
  if (dynamic_cast<const std::invalid_argument*>(&error)) return "InvalidArgument";
  if (dynamic_cast<const std::bad_alloc*>(&error)) return "Allocation";
  return "StdException";
}

auto decode(Buffer bytes, const CameraMetaData& metadata, auto mark) {
  mark("dispatch");
  auto decoder = RawParser(bytes).getDecoder(&metadata);
  decoder->failOnUnknown = true;
  mark("check_support");
  decoder->checkSupport(&metadata);
  mark("decode_raw");
  decoder->decodeRaw();
  mark("decode_metadata");
  decoder->decodeMetaData(&metadata);
  return decoder;
}

void dump_error(std::ostream& out, const char* stage,
                const std::exception& error) {
  out << "LXRAWSPEED 1\nstatus=error\nstage=" << stage
      << "\nkind=" << classify(error) << '\n';
  string_field(out, "message", error.what());
  out << '\n';
}

int time_stages(char** argv) {
  using Clock = std::chrono::steady_clock;
  const auto ns = [](Clock::duration elapsed) {
    return std::chrono::duration_cast<std::chrono::nanoseconds>(elapsed).count();
  };
  const auto iterations = std::stoul(argv[5]);
  if (iterations == 0) return 2;

  auto start = Clock::now();
  CameraMetaData metadata(argv[2]);
  const auto xml_ns = ns(Clock::now() - start);
  start = Clock::now();
  auto [storage, bytes] = FileReader(argv[3]).readFile();
  const auto read_ns = ns(Clock::now() - start);
  std::cout << xml_ns << ',' << read_ns << '\n';

  for (unsigned long i = 0; i < iterations; ++i) {
    const char* stage = "dispatch";
    int64_t parse_ns = 0;
    int64_t raw_ns = 0;
    start = Clock::now();
    auto previous = start;
    const auto account = [&](Clock::time_point now) {
      if (std::string_view(stage) == "decode_raw")
        raw_ns += ns(now - previous);
      else
        parse_ns += ns(now - previous);
      previous = now;
    };
    std::unique_ptr<RawDecoder> decoder;
    std::exception_ptr rejection;
    try {
      decoder = decode(bytes, metadata, [&](const char* next) {
        account(Clock::now());
        stage = next;
      });
    } catch (const std::exception&) {
      rejection = std::current_exception();
    }
    const auto finish = Clock::now();
    account(finish);
    std::ofstream out(argv[4], std::ios::binary);
    if (!out) return 3;
    if (rejection) {
      try {
        std::rethrow_exception(rejection);
      } catch (const std::exception& error) {
        dump_error(out, stage, error);
      }
    } else {
      dump(out, decoder->mRaw, decoder->noSamples);
    }
    out.close();
    if (!out) return 5;
    const auto dump_ns = ns(Clock::now() - finish);
    std::cout << (rejection ? "error" : "ok") << ',' << parse_ns << ','
              << raw_ns << ',' << ns(finish - start) << ',' << dump_ns << '\n';
  }
  return 0;
}
} // namespace

int main(int argc, char** argv) {
  if (argc == 6 && std::string_view(argv[1]) == "--stages") {
    try {
      return time_stages(argv);
    } catch (const std::exception& error) {
      std::cerr << error.what() << '\n';
      return 4;
    }
  }
  if (argc == 5 && std::string_view(argv[1]) == "--shared") {
    try {
      unsigned iterations = std::stoul(argv[3]);
      if (iterations == 0) return 2;
      auto image = shared_probe(argv[2], iterations);
      std::ofstream out(argv[4], std::ios::binary);
      if (!out) return 3;
      dump(out, image, false);
      out.close();
      return out ? 0 : 5;
    } catch (const std::exception& error) {
      std::cerr << error.what() << '\n';
      return 4;
    }
  }
  if (argc != 4) {
    std::cerr << "usage: archive_dump cameras.xml input.raw output.lxrs\n";
    return 2;
  }
  std::ofstream out;
  const char* stage = "camera_database";
  try {
    CameraMetaData metadata(argv[1]);
    stage = "read";
    auto [storage, bytes] = FileReader(argv[2]).readFile();
    auto decoder = decode(bytes, metadata, [&](const char* next) { stage = next; });

    // I/O failures in the oracle itself are process errors.
    out.open(argv[3], std::ios::binary);
    if (!out) return 3;
    dump(out, decoder->mRaw, decoder->noSamples);
  } catch (const std::exception& error) {
    if (out.is_open()) {
      std::cerr << "could not serialize decoded image: " << error.what() << '\n';
      return 4;
    }
    out.open(argv[3], std::ios::binary);
    if (!out) return 3;
    dump_error(out, stage, error);
  }
  out.close();
  return out ? 0 : 5;
}


