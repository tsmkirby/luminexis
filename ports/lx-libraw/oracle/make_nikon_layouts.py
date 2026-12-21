"""Generate synthetic Nikon sensor layouts for the archive gate."""

import hashlib
import json
from pathlib import Path
import struct


def lsb_samples(samples, bits):
    return sum(value << (bits * index) for index, value in enumerate(samples)).to_bytes(
        len(samples) * bits // 8, "little"
    )


def packed_row(width, row, bits, group):
    samples = [(97 * row + 23 * col + 11) % (1 << bits) for col in range(width)]
    return b"".join(lsb_samples(samples[col:col + group], bits) for col in range(0, width, group))


def fixture(width, height, precision, model, strips, rows, channels=1, compression=34713,
            curve=None):
    # Place the RAW strips after the IFD, with a gap to exercise TIFF seeking.
    data = bytearray(512)
    data[:8] = struct.pack("<2sHI", b"II", 42, 8)
    if curve is not None:
        struct.pack_into("<HHHII", data, 256, 1, 37500, 7, 32, 288)
        struct.pack_into("<HHHII", data, 288, 1, 0x96, 7, len(curve), 512)
        data.extend(curve)
    offsets = []
    for strip in strips:
        offsets.append(len(data))
        data.extend(strip)
        data.extend(bytes(32))
    fields = [
        (256, 4, [width]), (257, 4, [height]), (258, 3, [precision] * channels),
        (259, 3, [compression]), (262, 3, [32803 if channels == 1 else 2]),
        (271, 2, b"NIKON CORPORATION\0"), (272, 2, model + b"\0"),
        (273, 4, offsets), (277, 3, [channels]), (278, 4, [rows]),
        (279, 4, [len(strip) for strip in strips]),
    ]
    if channels == 1:
        fields.extend([(33421, 3, [2, 2]), (33422, 1, bytes([0, 1, 1, 2]))])
    if curve is not None:
        fields.append((34665, 4, [256]))
    struct.pack_into("<H", data, 8, len(fields))
    extra = 10 + len(fields) * 12 + 4
    for index, (tag, kind, values) in enumerate(fields):
        values_bytes = values if isinstance(values, bytes) else struct.pack(
            "<" + {3: "H", 4: "I"}[kind] * len(values), *values
        )
        entry = 10 + index * 12
        struct.pack_into("<HHI", data, entry, tag, kind, len(values))
        if len(values_bytes) <= 4:
            data[entry + 8:entry + 8 + len(values_bytes)] = values_bytes
        else:
            struct.pack_into("<I", data, entry + 8, extra)
            data[extra:extra + len(values_bytes)] = values_bytes
            extra += len(values_bytes)
    return data


def split14(width, height):
    split = height // 2
    curve = bytearray(564)
    struct.pack_into("<BB5H", curve, 0, 0x44, 0x40, 512, 512, 512, 512, 257)
    struct.pack_into("<257H", curve, 12, *(63 * index for index in range(257)))
    struct.pack_into("<H", curve, 562, split)
    # The 14-bit lossy trees encode zero residuals before and after the split
    # with distinct codes. The second tree also carries shifted residuals.
    before = "111110"
    after = "1111111110"
    shifted = "101"
    bitstream = before * (width * split)
    bitstream += shifted + "0000000" + after + shifted + "1111111" + after * (width - 3)
    bitstream += after * (width * (height - split - 1))
    bitstream += "0" * (-len(bitstream) % 8)
    raw = int(bitstream, 2).to_bytes(len(bitstream) // 8, "big")
    return raw, curve


def main():
    folder = Path(__file__).resolve().parents[1] / "target/p491/synthetic/nikon-layouts"
    folder.mkdir(parents=True, exist_ok=True)
    height = 32
    width = 128
    manifest = []

    def save(name, data):
        path = folder / (name + ".nef")
        path.write_bytes(data)
        manifest.append({"file": path.name, "sha256": hashlib.sha256(data).hexdigest()})

    for channels in (1, 3):
        packed_width = width * channels
        stride = (packed_width * 7 // 4 + 15) // 16 * 16
        raw = b"".join(packed_row(packed_width, row, 14, 4).ljust(stride, b"\0") for row in range(height))
        save(f"packed14-{channels}", fixture(width, height, 14, b"NIKON Z 8", [raw], height, channels, compression=1))

    padded_width = 1348
    stride = (padded_width * 3 // 2 + 15) // 16 * 16
    raw = b"".join(packed_row(padded_width, row, 12, 2).ljust(stride, b"\0") for row in range(height))
    save("padded12", fixture(padded_width, height, 12, b"NIKON D800", [raw], height))

    def word_packed(start, stop, word_size, swap):
        rows = []
        for row in range(start, stop):
            samples = [(97 * row + 23 * col + 11) & 0xfff for col in range(width)]
            if swap:
                samples = [samples[col ^ 1] for col in range(width)]
            msb = bytes.fromhex("".join(f"{sample:03x}" for sample in samples))
            rows.append(b"".join(msb[i:i + word_size][::-1] for i in range(0, len(msb), word_size)))
        return b"".join(rows)

    raw = word_packed(0, height, 3, True)
    save("packed12-word-swapped", fixture(width, height, 12, b"NIKON D4S", [raw], height))
    control_width = 130
    raw = b"".join(
        packed_row(10, row + group, 12, 2) + b"\0"
        for row in range(height)
        for group in range(control_width // 10)
    )
    save("packed12-word-swapped-control", fixture(control_width, height, 12, b"NIKON D4S",
                                                 [raw], height, compression=1))
    strips = [word_packed(0, 16, 4, False), word_packed(16, 32, 4, False)]
    save("striped12", fixture(width, height, 12, b"NIKON D7000", strips, 16))

    raw = b"".join(struct.pack(">H", ((11 + index * 23) & 0xfff) << 4) for index in range(width * height))
    save("unpacked12-shifted", fixture(width, height, 12, b"NIKON D800", [raw], height))
    raw, curve = split14(width, height)
    save("lossy14-split", fixture(width, height, 14, b"NIKON Z fc", [raw], height, curve=curve))
    (folder / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")


if __name__ == "__main__":
    main()

