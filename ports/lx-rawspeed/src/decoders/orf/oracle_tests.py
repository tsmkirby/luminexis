#!/usr/bin/env python3
"""Generate ORFs and compare their decoded images or typed failures with RawSpeed."""

import hashlib
import os
from pathlib import Path
import struct
import subprocess


CORPORATION = "OLYMPUS CORPORATION", "C5060WZ"
OPTICAL = "OLYMPUS OPTICAL CO.,LTD", "E-10"
IMAGING = "OLYMPUS IMAGING CORP.", "STYLUS1,1s"
OM = "OM Digital Solutions", "TG-7"
OLD = b"OLYMP\0\x01\0"
NEW = b"OLYMPUS\0II\x03\0"
SYSTEM = b"OM SYSTEM\0\0\0II\x04\0"
RAW = "decode_raw"
METADATA = "decode_metadata"
WHITE, BLACK, DEPTH = 0x0100, 0x0600, 0x0611


def values(kind, fmt, *items):
    return kind, len(items), fmt, items


def shorts(*items):
    return values(3, "H", *items)


def longs(*items):
    return values(4, "I", *items)


def blob(kind, data):
    return kind, len(data), "", data


def directory(buffer, offset, tags, external, endian, next_ifd=0, base=0):
    struct.pack_into(endian + "H", buffer, offset, len(tags))
    at = offset + 2
    for tag, (kind, count, fmt, items) in sorted(tags.items()):
        payload = struct.pack(endian + fmt * len(items), *items) if fmt else items
        if len(payload) > 4:
            end = external + len(payload)
            buffer[external:end] = payload
            payload = struct.pack(endian + "I", external - base)
            external = end
        struct.pack_into(endian + "HHI4s", buffer, at, tag, kind, count, payload)
        at += 12
    struct.pack_into(endian + "I", buffer, at, next_ifd)


def orf(payload, width=12, height=4, *, camera=CORPORATION, endian="<", magic=0x4F52,
        maker=None, old_wb=None, processing=None, processing_offset=72, tags=None,
        offsets=None, counts=None, cfa=(0, 1, 1, 2), iso=200, next_raw=False):
    start = 4096
    note = 1024
    image = bytearray(start)
    image[:2] = b"II" if endian == "<" else b"MM"
    struct.pack_into(endian + "HI", image, 2, magic, 8)
    main = {
        0x100: longs(width), 0x101: longs(height), 0x103: shorts(1),
        0x10F: blob(2, camera[0].encode() + b"\0"),
        0x110: blob(2, camera[1].encode() + b"\0"),
        0x111: longs(*(start + offset for offset in ([0] if offsets is None else offsets))),
        0x117: longs(*(counts if counts is not None else [len(payload)])),
        0x8769: longs(512),
    }
    for tag, value in (tags or {}).items():
        if value is None:
            del main[tag]
        else:
            main[tag] = value
    directory(image, 8, main, 256, endian, 1536 if next_raw else 0)
    if next_raw:
        directory(image, 1536, {0x100: longs(3200), 0x103: shorts(7), 0x111: longs(start)}, 1664, endian)
    exif = {} if iso is None else {0x8827: shorts(iso)}
    if cfa is not None:
        exif[0xA302] = (blob(7, struct.pack(endian + "HH4B", 2, 2, *cfa))
                        if all(isinstance(value, int) for value in cfa) else cfa)
    if maker:
        entries = {0x1017 + i: shorts(wb) for i, wb in enumerate(old_wb or ())}
        if processing is not None:
            entries[0x2040] = longs(processing_offset)
        image[note:note + len(maker)] = maker
        directory(image, note + len(maker), entries, note + 192, endian, base=note)
        if processing is not None and processing_offset == 72:
            directory(image, note + processing_offset, processing, note + 256, endian, base=note)
        # MakerNote count describes the data, while its value field holds an offset.
        exif[0x927C] = 7, 320, "I", (note,)
    directory(image, 512, exif, 640, endian)
    return image + payload


def packed_msb(samples):
    return int("".join(f"{sample:012b}" for sample in samples), 2).to_bytes(3 * len(samples) // 2, "big")


def packed_msb32(samples):
    msb = packed_msb(samples)
    padded = msb + bytes(-len(msb) % 4)
    return b"".join(padded[i:i + 4][::-1] for i in range(0, len(padded), 4))[:len(msb)]


def controlled(width, height):
    data = bytearray()
    for row in range(height):
        for col in range(0, width, 2):
            a, b = 511 + row + col, 1030 + col - row
            data.extend((a & 255, (a >> 8) | ((b & 15) << 4), b >> 4))
            if col % 10 == 8:
                data.append(0xEF)
        if width % 10 == 8:
            data.append(0xCD)
    return bytes(data)


def entropy(width, height, depth):
    bits = []
    for row in range(height):
        carry = [0, 0]
        consecutive_small = [0, 0]
        for col in range(width):
            lane = col % 2
            bias = 2 if consecutive_small[lane] < 3 else 0
            width_low = max(2 + bias, (carry[lane] & 0xFFFF).bit_length() - bias)
            group = col // 2
            # Exercise signed symbols, both carry regimes, and a long escape
            # in each lane. The remaining groups keep the stream compact.
            magnitude = (80 + lane) if group == 0 and row < 2 else ((group + row + lane) % 4)
            escape = group == 5 and row == 2
            if escape:
                magnitude = (13 << width_low) + 1
            sign = int((row + group + lane) % 7 == 4)
            bits.append(f"{sign:b}{(col + row) % 4:02b}")
            if escape:
                bits.append("0" * 12 + f"{magnitude >> width_low:0{15 - width_low}b}" + str(lane))
            else:
                bits.append("0" * (magnitude >> width_low) + "1")
            bits.append(f"{magnitude & ((1 << width_low) - 1):0{width_low}b}")
            carry[lane] = magnitude
            consecutive_small[lane] = 0 if magnitude > 16 else consecutive_small[lane] + 1
    stream = "".join(bits)
    stream += "0" * (-len(stream) % 8)
    return bytes(range(7 if depth == 12 else 8)) + int(stream, 2).to_bytes(len(stream) // 8, "big")


def fixtures():
    control = controlled(12, 4)
    gap_control = controlled(18, 4)
    msb32 = packed_msb32(range(899, 899 + 64))
    new = {WHITE: shorts(422, 385), BLACK: shorts(16, 17, 18, 19)}
    compressed = entropy(32, 6, 12)
    yield "control-legacy", orf(control, maker=OLD, old_wb=(420, 350)), None
    yield "control-missing-iso", orf(control, iso=None), None
    yield "control-om-system", orf(controlled(32, 4), 32, camera=OM, maker=SYSTEM, processing=new), None
    yield "control-big-endian-container", orf(control, endian=">", magic=0x5352), None
    yield "control-gapped-strips", orf(gap_control, 18, offsets=[0, 33, 58], counts=[28, 25, len(gap_control) - 58]), None
    yield "control-first-strip-ifd", orf(control, next_raw=True), None
    yield "control-wb-precedence", orf(control, maker=NEW, old_wb=(303, 605), processing=new), None
    yield "control-wb-precedence-invalid-offset", orf(control, maker=OLD, old_wb=(303, 605),
                                                    processing={}, processing_offset=0xFFFFFFFE), None
    yield "control-single-legacy-wb-fallback", orf(control, maker=OLD, old_wb=(303,), processing=new), None
    yield "control-black-bggr", orf(control, maker=NEW, processing={**new, DEPTH: shorts(14)},
                                   cfa=(2, 1, 1, 0)), None
    yield "control-wb-four", orf(control, maker=NEW, processing={WHITE: shorts(520, 501, 17, 29)}), None
    yield "control-wb-rational", orf(control, maker=NEW, processing={WHITE: (5, 2, "I", (853, 2, 250, 0))}), None
    yield "control-wb-float", orf(control, maker=NEW, processing={WHITE: values(11, "f", 420.5, 304.5)}), None
    yield "control-wb-ignore-count", orf(control, maker=NEW, processing={WHITE: shorts(420, 421, 422), BLACK: shorts(2)}), None
    yield "control-offset-sentinel", orf(control, maker=NEW, processing={}, processing_offset=0xFFFFFFFF), None
    yield "control-supported-no-samples", orf(control, camera=(IMAGING[0], "SP320")), None
    yield "control-decoder-version-3", orf(control, camera=(IMAGING[0], "E-300")), None
    yield "msb32", orf(msb32, 16, camera=IMAGING, magic=42), None
    yield "msb32-big-endian-container", orf(msb32, 16, camera=IMAGING, endian=">"), None
    yield "msb32-partial-final-word", orf(packed_msb32(range(899, 929)), 10, 3), None
    for endian, name in [("<", "little"), (">", "big")]:
        unpacked = struct.pack(endian + "48H", *(0x1230 + 17 * i for i in range(48)))
        yield f"unpacked-{name}", orf(unpacked, camera=OPTICAL, endian=endian), None
    for height in (4, 5):
        rows = [packed_msb(range(201 + y * 33, 213 + y * 33)) for y in range(height)]
        even = b"".join(rows[0::2])
        odd = b"".join(rows[1::2])
        yield f"split-fields-{height}", orf(even.ljust(2048, b"\xDE") + odd, height=height), None
    aligned = packed_msb([177] * 4096) + packed_msb([332] * 4096)
    yield "split-fields-aligned", orf(aligned + b"\xEE", 4096, 2), None
    yield "entropy-12-default", orf(compressed, 32, 6), None
    yield "entropy-12-explicit", orf(compressed, 32, 6, maker=NEW, processing={**new, DEPTH: shorts(12)}), None
    yield "entropy-14-om-system", orf(entropy(32, 6, 14), 32, 6, camera=OM, maker=SYSTEM,
                                    processing={**new, DEPTH: shorts(14)}), None
    yield "entropy-14-big-endian", orf(entropy(32, 6, 14), 32, 6, maker=NEW, endian=">",
                                     processing={**new, DEPTH: shorts(14)}), None

    yield "unknown-make", orf(control, camera=("OM SYSTEM", "TG-7")), "dispatch"
    yield "unknown-camera", orf(control, camera=(OM[0], "unknown")), "check_support"
    yield "unknown-no-samples-camera", orf(control, camera=(IMAGING[0], "SP560UZ")), "check_support"
    yield "unsupported-compression", orf(control, tags={0x103: shorts(7)}), RAW
    for width, height in [(0, 4), (12, 0), (9, 4), (10402, 4), (12, 7797)]:
        yield f"bad-dimensions-{width}-{height}", orf(control, width, height), RAW
    yield "missing-strip-counts", orf(control, tags={0x117: None}), RAW
    yield "unequal-strip-tables", orf(control, offsets=[0, 10]), RAW
    yield "empty-strip-tables", orf(control, offsets=[], counts=[]), RAW
    yield "empty-strip", orf(control, offsets=[0, 10], counts=[10, 0]), RAW
    yield "overlapping-strips", orf(control, offsets=[0, 10], counts=[20, 20]), RAW
    yield "descending-strips", orf(control, offsets=[20, 0], counts=[10, 10]), RAW
    yield "strip-outside-file", orf(control, counts=[len(control) + 1]), RAW
    yield "truncated-interleaved", orf(bytes(2048 + 18), height=4), RAW
    yield "entropy-multiple-strips", orf(compressed, 32, 6, offsets=[0, 10], counts=[10, len(compressed) - 10]), RAW
    yield "entropy-truncated-header", orf(bytes(6), 32, 6), RAW
    yield "entropy-truncated-pump", orf(bytes(10), 32, 6), RAW
    yield "entropy-truncated-symbols", orf(compressed[:15], 32, 6), RAW
    yield "entropy-odd-height", orf(compressed, 32, 7), RAW
    yield "entropy-height-limit", orf(compressed, 32, 7794), RAW
    yield "entropy-unsupported-depth", orf(compressed, 32, 6, maker=NEW, processing={DEPTH: shorts(16)}), RAW
    yield "entropy-invalid-depth-type", orf(compressed, 32, 6, maker=NEW, processing={DEPTH: longs(12)}), RAW
    yield "entropy-invalid-processing-offset", orf(compressed, 32, 6, maker=NEW, processing={}, processing_offset=0xFFFFFFFE), RAW
    yield "missing-cfa", orf(control, cfa=None), METADATA
    yield "invalid-cfa-color", orf(control, cfa=(0, 1, 1, 3)), METADATA
    yield "invalid-cfa-type", orf(control, cfa=blob(1, b"\x02\0\x02\0\0\x01\x01\x02")), METADATA
    yield "invalid-cfa-size", orf(control, cfa=blob(7, b"\x03\0\x02\0\0\x01\x01\x02")), METADATA
    yield "invalid-cfa-count", orf(control, cfa=blob(7, b"\x02\0\x02\0")), METADATA
    yield "invalid-wb-type", orf(control, maker=NEW, processing={WHITE: blob(7, b"\x08\x08")}), METADATA
    yield "invalid-black-type", orf(control, maker=NEW, processing={BLACK: longs(16, 17, 18, 19)}), METADATA
    yield "invalid-processing-offset", orf(control, maker=NEW, processing={}, processing_offset=0xFFFFFFFE), METADATA
    yield "invalid-processing-entry-type", orf(control, maker=NEW, processing={0x7777: blob(14, b"\0")}), METADATA


def verify(raw, stage, output, archive, compare, cameras):
    digests = {}
    for workers in (1, 8):
        env = dict(os.environ, OMP_NUM_THREADS=str(workers), LX_THREADS=str(workers))
        expected = output / f"{raw.stem}.w{workers}.archive.lxrs"
        actual = output / f"{raw.stem}.w{workers}.rust.lxrs"
        subprocess.run([archive, cameras, raw, expected], env=env, check=True, timeout=600)
        subprocess.run([compare, raw, expected, actual], env=env, check=True, timeout=600)
        for name, path in (("archive", expected), ("rust", actual)):
            dump = path.read_bytes()
            prefix = (b"LXRAWSPEED 1\nstatus=ok\n" if stage is None else
                      f"LXRAWSPEED 1\nstatus=error\nstage={stage}\nkind=RawDecoder\n".encode())
            if not dump.startswith(prefix):
                raise RuntimeError(f"{path}: expected {prefix!r}, got {dump[:120]!r}")
            digest = hashlib.sha256(dump).hexdigest()
            if workers == 1:
                digests[name] = digest
            elif digests[name] != digest:
                raise RuntimeError(f"{path}: dump changed across worker counts")
        if stage is None and digests["archive"] != digests["rust"]:
            raise RuntimeError(f"{raw}: successful dumps differ")
    print(f"{raw.stem}: {stage or 'exact'} at 1 and 8 workers", flush=True)


def main():
    crate = Path(__file__).resolve().parents[3]
    oracle_dir = crate / "target/p485"
    output = oracle_dir / "olympus-synthetics"
    output.mkdir(parents=True, exist_ok=True)
    os.environ["PATH"] = f"C:/msys64/ucrt64/bin{os.pathsep}{os.environ['PATH']}"
    for name, data, stage in fixtures():
        raw = output / f"{name}.orf"
        raw.write_bytes(data)
        verify(raw, stage, output, oracle_dir / "archive_dump.exe",
               crate / "target/release/examples/compare_image.exe", crate / "data/cameras.xml")


if __name__ == "__main__":
    main()
