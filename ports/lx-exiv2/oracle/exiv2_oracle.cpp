// SPDX-License-Identifier: GPL-2.0-or-later
#include <windows.h>

#include <exiv2/exiv2.hpp>

#include <chrono>
#include <fstream>
#include <iostream>
#include <memory>
#include <sstream>
#include <stdexcept>
#include <string_view>
#include <type_traits>
#include <vector>

static std::string hex(std::string_view bytes) {
  constexpr char digits[] = "0123456789abcdef";
  std::string output;
  output.reserve(bytes.size() * 2);
  for (unsigned char byte : bytes) {
    output.push_back(digits[byte >> 4]);
    output.push_back(digits[byte & 15]);
  }
  return output;
}

static std::string hex(const Exiv2::byte* data, size_t size) {
  if (size == 0) return {};
  return hex({reinterpret_cast<const char*>(data), size});
}

template <typename Data>
static void dump_data(char family, const Data& data, Exiv2::ByteOrder order,
                      const Exiv2::ExifData* context = nullptr) {
  for (const auto& entry : data) {
    std::vector<Exiv2::byte> bytes(entry.size());
    size_t copied = 0;
    if (!bytes.empty()) {
      if constexpr (std::is_same_v<Data, Exiv2::XmpData>) {
        copied = entry.value().copy(bytes.data(), order);
      } else {
        copied = entry.copy(bytes.data(), order);
      }
    }
    if (copied > bytes.size()) throw std::runtime_error("copy exceeded advertised size");
    std::cout << family << '\t' << hex(entry.key()) << '\t' << entry.typeId() << '\t'
              << entry.count() << '\t' << hex(bytes.data(), copied) << '\t'
              << hex(entry.toString()) << '\t' << hex(entry.print(context)) << '\n';
  }
}

static void dump_image(const char* path) {
  auto image = Exiv2::ImageFactory::open(path);
  image->readMetadata();
  const auto order = image->byteOrder();
  std::cout << "IMAGE\t" << static_cast<int>(image->imageType()) << '\t' << order << '\n';
  dump_data('E', image->exifData(), order == Exiv2::invalidByteOrder ? Exiv2::bigEndian : order,
            &image->exifData());
  dump_data('I', image->iptcData(), Exiv2::bigEndian);
  dump_data('X', image->xmpData(), Exiv2::bigEndian);
  std::cout << "PACKET\t" << hex(image->xmpPacket()) << '\n';
}

static void write_fixture(const char* path, std::string_view operation) {
  if (operation == "modify") {
    auto image = Exiv2::ImageFactory::open(path);
    image->readMetadata();
    image->exifData()["Exif.Image.Orientation"] = uint16_t{1};
    image->iptcData()["Iptc.Application2.Caption"] = "Edited fixture";
    image->xmpData()["Xmp.xmp.Label"] = "Edited & verified";
    image->writeXmpFromPacket(false);
    image->writeMetadata();
    return;
  }
  Exiv2::ImageType type;
  if (operation == "jpeg") type = Exiv2::ImageType::jpeg;
  else if (operation == "exv") type = Exiv2::ImageType::exv;
  else if (operation == "png") type = Exiv2::ImageType::png;
  else if (operation == "jp2") type = Exiv2::ImageType::jp2;
  else throw std::runtime_error("unknown fixture type");

  auto image = Exiv2::ImageFactory::create(type, path);
  image->exifData()["Exif.Image.Make"] = "LUMINEXIS fixture";
  image->exifData()["Exif.Image.Orientation"] = uint16_t{6};
  image->iptcData()["Iptc.Application2.Caption"] = "Original fixture";
  image->xmpData()["Xmp.xmp.Label"] = "Original <fixture>";
  image->writeXmpFromPacket(false);
  image->writeMetadata();
}

static void stream_trace(const char* path) {
  const bool memory = std::string_view(path) == "mem";
  std::unique_ptr<Exiv2::BasicIo> stream;
  if (memory) stream = std::make_unique<Exiv2::MemIo>();
  else stream = std::make_unique<Exiv2::FileIo>(path);
  auto& io = *stream;
  if ((memory ? io.open() : static_cast<Exiv2::FileIo&>(io).open("w+b")) != 0)
    throw std::runtime_error("could not open stream");
  std::string cmd;
  while (std::cin >> cmd) {
    if (cmd == "open") {
      std::cout << (io.open() == 0);
    } else if (cmd == "read" || cmd == "buffer") {
      size_t count;
      std::cin >> count;
      try {
        if (cmd == "read") {
          std::vector<Exiv2::byte> bytes(count);
          const auto size = io.read(bytes.data(), count);
          std::cout << hex(bytes.data(), size);
        } else {
          const auto bytes = io.read(count);
          std::cout << hex(bytes.c_data(), bytes.size());
        }
      } catch (const Exiv2::Error&) {
        std::cout << "err";
      }
    } else if (cmd == "seek") {
      char base;
      int64_t offset;
      std::cin >> base >> offset;
      const auto origin = base == 's' ? Exiv2::BasicIo::beg :
                          base == 'c' ? Exiv2::BasicIo::cur : Exiv2::BasicIo::end;
      std::cout << (io.seek(offset, origin) == 0);
    } else if (cmd == "write") {
      size_t count;
      int value;
      std::cin >> count >> value;
      const std::vector<Exiv2::byte> bytes(count, static_cast<Exiv2::byte>(value));
      std::cout << io.write(bytes.data(), count);
    } else if (cmd == "get") {
      std::cout << io.getb();
    } else if (cmd == "put") {
      int value;
      std::cin >> value;
      std::cout << io.putb(static_cast<Exiv2::byte>(value));
    } else {
      throw std::runtime_error("unknown stream operation");
    }
    std::cout << '\t' << io.tell() << '\t' << io.size() << '\t' << io.eof()
              << '\t' << (io.error() != 0) << '\n';
  }
}

static void transfer_trace(std::string_view mode, const std::string& destination,
                           const std::string& source) {
  const std::vector<Exiv2::byte> input(4301, 33), initial(4500, 47);
  auto make = [](bool memory, const std::string& path, const std::vector<Exiv2::byte>& bytes)
      -> std::unique_ptr<Exiv2::BasicIo> {
    if (memory) return std::make_unique<Exiv2::MemIo>(bytes.data(), bytes.size());
    auto file = std::make_unique<Exiv2::FileIo>(path);
    if (file->open("w+b") != 0) throw std::runtime_error("could not open transfer fixture");
    file->write(bytes.data(), bytes.size());
    file->open();
    return file;
  };
  auto dst = make(mode[0] == 'm', destination, initial);
  auto src = make(mode[1] == 'm', source, input);
  dst->seek(10, Exiv2::BasicIo::beg);
  src->seek(8, Exiv2::BasicIo::beg);
  dst->transfer(*src);
  std::cout << dst->tell() << '\t' << dst->size() << '\t' << dst->eof() << '\t'
            << src->isopen() << '\t';
  if (mode[1] == 'm') std::cout << src->tell() << '\t' << src->size();
  std::vector<Exiv2::byte> result(dst->size());
  const auto read = dst->read(result.data(), result.size());
  std::cout << '\t' << hex(result.data(), read) << '\n';
}

static void mapping_trace(const char* path) {
  Exiv2::FileIo file(path);
  if (file.open("w+b") != 0) throw std::runtime_error("could not create mapping fixture");
  const std::vector<Exiv2::byte> bytes(8193, 82);
  file.write(bytes.data(), bytes.size());
  file.open();
  file.seek(27, Exiv2::BasicIo::beg);
  for (const bool writable : {false, true}) {
    auto* view = file.mmap(writable);
    std::cout << hex(view + 4094, 4) << '\t';
    if (writable) view[4096] = 42;
    file.munmap();
    std::cout << file.tell() << '\n';
  }
  file.seek(4096, Exiv2::BasicIo::beg);
  std::cout << file.getb() << '\n';
}

static void iptc_trace(const char* path) {
  std::ifstream input(path, std::ios::binary);
  if (!input) throw std::runtime_error("could not open IIM fixture");
  const std::vector<Exiv2::byte> bytes{std::istreambuf_iterator<char>(input), {}};
  Exiv2::IptcData data;
  const auto status = Exiv2::IptcParser::decode(data, bytes.data(), bytes.size());
  std::cout << "STATUS\t" << status << '\n';
  const char* charset = data.detectCharset();
  std::cout << "CHARSET\t" << (charset ? charset : "") << '\n';
  dump_data('I', data, Exiv2::bigEndian);
  const auto encoded = Exiv2::IptcParser::encode(data);
  std::cout << "ENCODED\t" << hex(encoded.c_data(), encoded.size()) << '\n';
}

static void iptc_datasets() {
  for (const auto* list : {Exiv2::IptcDataSets::envelopeRecordList(),
                           Exiv2::IptcDataSets::application2RecordList()}) {
    for (const auto* dataset = list; dataset->number_ != 0xffff; ++dataset) {
      std::cout << dataset->recordId_ << '\t' << dataset->number_ << '\t' << dataset->type_
                << '\t' << dataset->mandatory_ << '\t' << dataset->repeatable_
                << '\t' << dataset->minbytes_ << '\t' << dataset->maxbytes_ << '\t'
                << hex(dataset->name_) << '\t' << hex(dataset->title_) << '\t'
                << hex(dataset->desc_) << '\t' << hex(dataset->photoshop_) << '\n';
    }
  }
}

static void time_memory() {
  const std::vector<Exiv2::byte> source(4096, 173);
  std::vector<Exiv2::byte> output(4096);
  Exiv2::MemIo io(source.data(), source.size());
  size_t checksum = 0;
  constexpr size_t calls = 500000;
  const auto start = std::chrono::steady_clock::now();
  for (size_t i = 0; i < calls; ++i) {
    io.seek(0, Exiv2::BasicIo::beg);
    io.read(output.data(), output.size());
    checksum += output[i % output.size()];
  }
  const auto time = std::chrono::steady_clock::now() - start;
  std::cout << std::chrono::duration_cast<std::chrono::nanoseconds>(time).count() << '\t'
            << calls << '\t' << checksum << '\n';
}

static void time_iptc() {
  std::vector<Exiv2::byte> source;
  for (int index = 0; index < 48; ++index) {
    source.insert(source.end(), {0x1c, 2, 25, 0, 32});
    source.insert(source.end(), 32, 65 + index);
  }
  Exiv2::IptcData data;
  size_t checksum = 0;
  constexpr size_t calls = 10000;
  const auto start = std::chrono::steady_clock::now();
  for (size_t i = 0; i < calls; ++i) {
    if (Exiv2::IptcParser::decode(data, source.data(), source.size()) != 0)
      throw std::runtime_error("timing fixture failed to decode");
    const auto encoded = Exiv2::IptcParser::encode(data);
    checksum += encoded.size() + encoded.c_data()[i % encoded.size()];
  }
  const auto time = std::chrono::steady_clock::now() - start;
  std::cout << std::chrono::duration_cast<std::chrono::nanoseconds>(time).count() << '\t'
            << calls << '\t' << checksum << '\n';
}

int main(int argc, char** argv) {
  try {
    if (argc == 2 && std::string_view(argv[1]) == "identity") {
      const auto module = GetModuleHandleW(L"libexiv2-28.dll");
      wchar_t path[32768];
      if (!module || !GetModuleFileNameW(module, path, 32768)) return 1;
      std::wcout << path << L'\n';
      std::cout << Exiv2::versionString() << '\n';
    } else if (argc == 3 && std::string_view(argv[1]) == "dump") {
      dump_image(argv[2]);
    } else if (argc == 3 && std::string_view(argv[1]) == "trace") {
      stream_trace(argv[2]);
    } else if (argc == 5 && std::string_view(argv[1]) == "transfer") {
      transfer_trace(argv[2], argv[3], argv[4]);
    } else if (argc == 4 && std::string_view(argv[1]) == "fixture") {
      write_fixture(argv[3], argv[2]);
    } else if (argc == 3 && std::string_view(argv[1]) == "map") {
      mapping_trace(argv[2]);
    } else if (argc == 3 && std::string_view(argv[1]) == "iim") {
      iptc_trace(argv[2]);
    } else if (argc == 2 && std::string_view(argv[1]) == "datasets") {
      iptc_datasets();
    } else if (argc == 2 && std::string_view(argv[1]) == "time") {
      time_memory();
    } else if (argc == 2 && std::string_view(argv[1]) == "time-iptc") {
      time_iptc();
    } else {
      return 1;
    }
  } catch (const Exiv2::Error& error) {
    std::cout << "ERROR\t" << static_cast<int>(error.code()) << '\t' << hex(error.what()) << '\n';
    return 2;
  } catch (const std::exception& error) {
    std::cerr << error.what() << '\n';
    return 1;
  }
}
