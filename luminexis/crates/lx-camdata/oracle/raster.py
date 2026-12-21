"""Generate small raster profile fixtures under the ignored target directory."""
import struct
import sys
import zlib
from pathlib import Path

out = Path(sys.argv[1])
icc = Path(sys.argv[2]).read_bytes()
out.mkdir(parents=True, exist_ok=True)

def chunk(kind, payload):
    record = kind + payload
    return struct.pack(">I", len(payload)) + record + struct.pack(">I", zlib.crc32(record))

head = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 4, 4, 8, 2, 0, 0, 0))
pixels = chunk(b"IDAT", zlib.compress((b"\x00" + b"\x30\x50\x70" * 4) * 4))
tail = pixels + chunk(b"IEND", b"")
embedded = chunk(b"iCCP", b"test\x00\x00" + zlib.compress(icc))
display_p3 = chunk(b"cICP", bytes([12, 13, 0, 1]))
unsupported = chunk(b"cICP", bytes([2, 2, 2, 1]))
for name, metadata in [
    ("untagged", b""),
    ("icc", embedded),
    ("display-p3", display_p3),
    ("cicp-and-icc", display_p3 + embedded),
    ("unspecified-cicp-and-icc", unsupported + embedded),
]:
    (out / f"{name}.png").write_bytes(head + metadata + tail)
(out / "linear.pfm").write_bytes(b"PF\n4 4\n-1.0\n" + struct.pack("<48f", *([0.25, 0.5, 0.75] * 16)))
