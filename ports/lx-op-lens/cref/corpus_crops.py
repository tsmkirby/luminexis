"""Generate small linear RGB crops via LibRaw for the shipped-object lens gate."""
import hashlib
from pathlib import Path
import struct
import subprocess

crate = Path(__file__).resolve().parents[1]
corpus = Path("C:/Dev/LUMINEXIS_data/corpus")
raw_decoder = Path("C:/msys64/ucrt64/bin/dcraw_emu.exe")
out = crate / "target/cref"
out.mkdir(parents=True, exist_ok=True)
crops = [
    ("sony50", "sony", "*7RM5*.ARW"),
    ("nikon70", "nikon", "*Z_6_2*.NEF"),
    ("fuji18", "fujifilm", "*X-T5*.RAF"),
]


def sha256(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


for key, directory, glob in crops:
    raw, = (corpus / directory).glob(glob)
    before = sha256(raw)
    try:
        ppm = subprocess.run(
            [str(raw_decoder), "-4", "-q", "0", "-o", "0", "-t", "0",
             "-B", "1200", "1200", "79", "59", "-Z", "-", str(raw)],
            cwd=out, check=True, capture_output=True, timeout=590,
        ).stdout
        magic, dimensions, max_value, pixels = ppm.split(b"\n", 3)
        width, height = map(int, dimensions.split())
        if magic != b"P6" or max_value != b"65535" or len(pixels) != width * height * 6:
            raise ValueError(f"{raw.name}: unexpected PPM format")
        if (width, height) != (79, 59):
            raise ValueError(f"{raw.name}: unexpected crop dimensions {width}x{height}")
        pixel_words = (value / 65535 for (value,) in struct.iter_unpack(">H", pixels))
        (out / f"{key}.f32").write_bytes(struct.pack(f"<{width * height * 3}f", *pixel_words))
        print(f"{raw.name} {before} {width}x{height}")
    finally:
        if sha256(raw) != before:
            raise RuntimeError(f"original RAW changed: {raw}")
