// SPDX-License-Identifier: GPL-2.0-or-later
#include <windows.h>

#include <exiv2/exiv2.hpp>

#include <chrono>
#include <bit>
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
                      const Exiv2::ExifData* context = nullptr, bool model = false) {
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
    if (!model) continue;
    const auto& value = entry.value();
    if (dynamic_cast<const Exiv2::CommentValue*>(&value)) {
      std::cout << "MODEL\t" << Exiv2::comment << '\n';
    } else if constexpr (std::is_same_v<Data, Exiv2::XmpData>) {
      std::cout << "MODEL\t" << value.typeId() << '\t'
                << hex(Exiv2::XmpProperties::ns(entry.groupName()));
      if (const auto* array = dynamic_cast<const Exiv2::XmpArrayValue*>(&value)) {
        for (size_t index = 0; index < array->count(); ++index)
          std::cout << '\t' << hex(array->toString(index));
      } else if (const auto* alt = dynamic_cast<const Exiv2::LangAltValue*>(&value)) {
        for (const auto& [lang, item] : alt->value_)
          std::cout << '\t' << hex("lang=" + lang + " " + item);
      }
      std::cout << '\n';
    }
  }
}

static void dump_image(const char* path, bool model) {
  auto image = Exiv2::ImageFactory::open(path);
  image->readMetadata();
  const auto order = image->byteOrder();
  std::cout << "IMAGE\t" << static_cast<int>(image->imageType()) << '\t' << order << '\n';
  dump_data('E', image->exifData(), order == Exiv2::invalidByteOrder ? Exiv2::bigEndian : order,
            &image->exifData(), model);
  dump_data('I', image->iptcData(), Exiv2::bigEndian, nullptr, model);
  dump_data('X', image->xmpData(), Exiv2::bigEndian, nullptr, model);
  std::cout << "PACKET\t" << hex(image->xmpPacket()) << '\n';
}

static void dump_tiff(const char* path) {
  std::ifstream input(path, std::ios::binary);
  if (!input) throw std::runtime_error("could not open TIFF fixture");
  const std::vector<Exiv2::byte> bytes{std::istreambuf_iterator<char>(input), {}};
  Exiv2::ExifData exif;
  Exiv2::IptcData iptc;
  Exiv2::XmpData xmp;
  const auto order = Exiv2::TiffParser::decode(exif, iptc, xmp, bytes.data(), bytes.size());
  std::cout << "TIFF\t" << order << '\n';
  dump_data('E', exif, order, &exif);
}

static void replace_tiff(const char* path, const char* key, const char* text, bool rebuild) {
  std::ifstream input(path, std::ios::binary);
  if (!input) throw std::runtime_error("could not open TIFF write fixture");
  std::vector<Exiv2::byte> bytes{std::istreambuf_iterator<char>(input), {}};
  input.close();
  Exiv2::ExifData exif;
  Exiv2::IptcData iptc;
  Exiv2::XmpData xmp;
  const auto order = Exiv2::TiffParser::decode(exif, iptc, xmp, bytes.data(), bytes.size());
  if (exif[key].setValue(text) != 0) throw std::runtime_error("invalid replacement text");
  Exiv2::MemIo scratch;
  const auto method = Exiv2::TiffParser::encode(scratch, bytes.data(), bytes.size(), order, exif, iptc, xmp);
  if (method != (rebuild ? Exiv2::wmIntrusive : Exiv2::wmNonIntrusive))
    throw std::runtime_error("unexpected TIFF write method");
  std::ofstream output(path, std::ios::binary | std::ios::trunc);
  if (rebuild)
    output.write(reinterpret_cast<const char*>(scratch.mmap()), scratch.size());
  else
    output.write(reinterpret_cast<const char*>(bytes.data()), bytes.size());
  if (!output) throw std::runtime_error("could not write TIFF fixture copy");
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

static std::string unhex(std::string_view hex_bytes) {
  std::string bytes;
  for (size_t offset = 0; offset < hex_bytes.size(); offset += 2)
    bytes += static_cast<char>(std::stoi(std::string(hex_bytes.substr(offset, 2)), nullptr, 16));
  return bytes;
}

template <typename Function>
static void conversion(const Exiv2::Value& value, Function convert) {
  std::cout << '\t';
  try {
    const auto result = convert();
    std::cout << result << ':' << value.ok();
  } catch (const std::out_of_range&) {
    std::cout << '-';
  }
}

static void value_trace() {
  std::string line;
  while (std::getline(std::cin, line)) {
    std::istringstream words(line);
    unsigned id = 0;
    words >> id;
    auto type = static_cast<Exiv2::TypeId>(id);
    const char* name = Exiv2::TypeInfo::typeName(type);
    auto value = Exiv2::Value::create(type);
    std::cout << id << '\t' << (name ? name : "") << '\t' << Exiv2::TypeInfo::typeSize(type)
              << '\t' << Exiv2::TypeInfo::typeId(name ? name : "");
    std::string operation;
    while (words >> operation) {
      const auto input = unhex(std::string_view(operation).substr(1));
      int status;
      if (operation[0] == 't') {
        status = value->read(input);
      } else if (operation[0] == 'a') {
        status = value->setDataArea(reinterpret_cast<const Exiv2::byte*>(input.data()), input.size());
      } else {
        const auto order = operation[0] == 'l' ? Exiv2::littleEndian : Exiv2::bigEndian;
        status = value->read(reinterpret_cast<const Exiv2::byte*>(input.data()), input.size(), order);
      }
      std::cout << '\t' << status;
    }
    std::cout << '\t' << value->typeId() << '\t' << value->count() << '\t' << value->size();
    const auto area = value->dataArea();
    std::cout << '\t' << hex(area.c_data(), area.size());
    for (auto order : {Exiv2::bigEndian, Exiv2::littleEndian}) {
      std::vector<Exiv2::byte> output(value->size() + 1);
      const auto size = value->copy(output.data(), order);
      std::cout << '\t' << hex(output.data(), size);
    }
    std::cout << '\t' << hex(value->toString());
    for (size_t index : {size_t{0}, value->count() ? value->count() - 1 : size_t{0}, value->count()}) {
      conversion(*value, [&] { return hex(value->toString(index)); });
      conversion(*value, [&] { return value->toInt64(index); });
      conversion(*value, [&] { return value->toUint32(index); });
      conversion(*value, [&] { return std::bit_cast<uint32_t>(value->toFloat(index)); });
      conversion(*value, [&] {
        const auto ratio = value->toRational(index);
        return std::to_string(ratio.first) + "/" + std::to_string(ratio.second);
      });
    }
    std::cout << '\n';
  }
}

static void metadata_tables() {
  std::string family, group;
  while (std::cin >> family >> group) {
    if (family == "E") {
      const auto* tags = Exiv2::ExifTags::tagList(group);
      const auto* ifd = Exiv2::ExifTags::ifdName(group);
      if (!tags) throw std::runtime_error("missing EXIF group " + group);
      for (auto tag = tags; tag->tag_ != 0xffff; ++tag) {
        const Exiv2::ExifKey key(tag->tag_, group);
        std::cout << family << '\t' << group << '\t' << ifd << '\t' << tag->tag_ << '\t'
                  << static_cast<unsigned>(tag->ifdId_) << '\t' << static_cast<unsigned>(tag->sectionId_)
                  << '\t' << tag->typeId_ << '\t' << tag->count_ << '\t' << hex(tag->name_)
                  << '\t' << hex(tag->title_) << '\t' << hex(tag->desc_) << '\t' << key.key() << '\n';
      }
      const Exiv2::ExifKey unknown(0xffff, group);
      std::cout << family << '\t' << group << "\tUNKNOWN\t" << unknown.key()
                << '\t' << unknown.defaultTypeId() << '\t' << Exiv2::ExifTags::defaultCount(unknown) << '\n';
    } else if (family == "X") {
      const auto* properties = Exiv2::XmpProperties::propertyList(group);
      std::cout << family << '\t' << group << '\t' << hex(Exiv2::XmpProperties::ns(group))
                << '\t' << hex(Exiv2::XmpProperties::nsDesc(group)) << '\n';
      for (auto item = properties; item && item->name_; ++item) {
        const Exiv2::XmpKey key(group, item->name_);
        std::cout << family << '\t' << group << '\t' << hex(item->name_)
                  << '\t' << hex(item->title_) << '\t' << hex(item->xmpValueType_)
                  << '\t' << item->typeId_ << '\t' << (item->xmpCategory_ == Exiv2::xmpExternal)
                  << '\t' << hex(item->desc_) << '\t' << key.key() << '\n';
      }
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

static void time_value() {
  constexpr size_t calls = 100000;
  const std::vector<Exiv2::byte> source{0x20, 0, 0, 0, 3, 0, 0, 0, 0x24, 0, 0, 0, 2, 0, 0, 0};
  auto value = Exiv2::Value::create(Exiv2::unsignedRational);
  std::vector<Exiv2::byte> output(source.size());
  size_t checksum = 0;
  const auto start = std::chrono::steady_clock::now();
  for (size_t i = 0; i < calls; ++i) {
    value->read(source.data(), source.size(), Exiv2::littleEndian);
    value->copy(output.data(), Exiv2::bigEndian);
    checksum += value->toUint32(i % 2) + value->toString().size() + output[i % output.size()];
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
    } else if (argc == 3 && (std::string_view(argv[1]) == "dump" || std::string_view(argv[1]) == "dump-model")) {
      dump_image(argv[2], std::string_view(argv[1]) == "dump-model");
    } else if (argc == 3 && std::string_view(argv[1]) == "tiff") {
      dump_tiff(argv[2]);
    } else if (argc == 5 && std::string_view(argv[1]) == "replace-tiff") {
      replace_tiff(argv[2], argv[3], argv[4], false);
    } else if (argc == 5 && std::string_view(argv[1]) == "rebuild-tiff") {
      replace_tiff(argv[2], argv[3], argv[4], true);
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
    } else if (argc == 2 && std::string_view(argv[1]) == "values") {
      value_trace();
    } else if (argc == 2 && std::string_view(argv[1]) == "metadata-tables") {
      metadata_tables();
    } else if (argc == 2 && std::string_view(argv[1]) == "time") {
      time_memory();
    } else if (argc == 2 && std::string_view(argv[1]) == "time-iptc") {
      time_iptc();
    } else if (argc == 2 && std::string_view(argv[1]) == "time-value") {
      time_value();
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
