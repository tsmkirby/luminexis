"""P8-34: build a folder with JPEG+RAW pairs, duplicates and a copy of the same
photo under a second name, so the import counts can be compared with darktable.
"""
import hashlib
import shutil
import sys
from pathlib import Path

CORPUS = Path(r"C:\Dev\LUMINEXIS_data\corpus")
OUT = Path(r"D:\Dev-temp\luminexis\P8-34\work\pairfolder")


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def main():
    if OUT.exists():
        shutil.rmtree(OUT)
    (OUT / "day1").mkdir(parents=True)
    (OUT / "day2").mkdir(parents=True)
    raws = [
        CORPUS / "nikon" / "Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
        CORPUS / "nikon" / "Nikon_-_D780_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
        CORPUS / "fujifilm" / "Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF",
    ]
    jpeg = Path(r"D:\Dev-temp\luminexis\P8-34\work\export\dt\all\jpeg"
                r"\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).jpg")
    copied = []
    # Two RAWs in day1, one in day2.
    for index, raw in enumerate(raws):
        folder = OUT / ("day1" if index < 2 else "day2")
        shutil.copy2(raw, folder / raw.name)
        copied.append(folder / raw.name)
    # A JPEG companion with the same stem beside the first RAW, so the importer
    # must group them into one tile.
    if jpeg.is_file():
        shutil.copy2(jpeg, OUT / "day1" / (raws[0].stem + ".jpg"))
        copied.append(OUT / "day1" / (raws[0].stem + ".jpg"))
    # A byte-identical copy under a different name: same content, new path.
    shutil.copy2(raws[1], OUT / "day2" / "renamed-copy.nef")
    copied.append(OUT / "day2" / "renamed-copy.nef")
    for path in copied:
        print(f"{digest(path)[:16]} {path.relative_to(OUT)}")
    print(f"{len(copied)} files in {OUT}")


if __name__ == "__main__":
    main()
