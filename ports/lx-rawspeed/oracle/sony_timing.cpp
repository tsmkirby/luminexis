// SPDX-License-Identifier: LGPL-2.1-or-later

#include "decoders/RawDecoder.h"
#include "io/FileReader.h"
#include "metadata/CameraMetaData.h"
#include "parsers/RawParser.h"

#include <chrono>
#include <cstdlib>
#include <iostream>
#include <string>

extern "C" int rawspeed_get_number_of_processor_cores() {
  const char* value = std::getenv("OMP_NUM_THREADS");
  const int count = value ? std::atoi(value) : 1;
  return count > 0 ? count : 1;
}

int main(int argc, char** argv) {
  if (argc != 4)
    return 2;
  try {
    using namespace rawspeed;
    using Clock = std::chrono::steady_clock;
    const int iterations = std::stoi(argv[3]);
    const CameraMetaData metadata(argv[1]);
    const auto [storage, bytes] = FileReader(argv[2]).readFile();
    const auto decode = [&] {
      try {
        auto decoder = RawParser(bytes).getDecoder(&metadata);
        decoder->failOnUnknown = true;
        decoder->checkSupport(&metadata);
        decoder->decodeRaw();
        decoder->decodeMetaData(&metadata);
        return true;
      } catch (const RawspeedException&) {
        return false;
      }
    };
    const bool decoded = decode();
    std::cout << "ready " << !decoded << std::endl;
    std::string start_message;
    std::getline(std::cin, start_message);
    const auto start = Clock::now();
    for (int i = 0; i < iterations; ++i)
      if (decode() != decoded)
        return 3;
    const auto elapsed = Clock::now() - start;
    std::cout << std::chrono::duration_cast<std::chrono::nanoseconds>(elapsed).count() << '\n';
  } catch (const std::exception& error) {
    std::cerr << error.what() << '\n';
    return 1;
  }
}
