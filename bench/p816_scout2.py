"""P8-16 scout (part 2): 220x140 thumbnails for the corpus folders the P5-35 index missed.

dcraw_emu reads the embedded JPEG preview, so this is cheap; nothing is written beside the
originals (the source is only read, and hashed before and after).
"""
import concurrent.futures
import hashlib
import json
import subprocess
from pathlib import Path

ROOT = Path("D:/Dev-temp/luminexis/P8-16/scout")
OUT = ROOT / "thumbs"
TOOLS = Path("C:/msys64/ucrt64/bin")
CORPUS = Path("C:/Dev/LUMINEXIS_data/corpus")
FOLDERS = ["hasselblad", "libraw/x3f", "libraw-extra/kodak", "libraw-extra/phaseone",
           "libraw-extra/sigma", "libraw-extra/sony-legacy", "rawspeed/olympus",
           "rawspeed/other", "rawspeed/panasonic", "rawspeed/pentax", "rawspeed/samsung-phaseone"]
EXTS = set("3fr arw cr2 cr3 crw dcr dng erf iiq kdc mos mrw nef nrw orf pef raf rw2 rwl srf sr2 srw sti x3f".split())


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def one(job):
    index, source = job
    before = digest(source)
    ppm = OUT / f"{index:03}.ppm"
    jpg = OUT / f"{index:03}.jpg"
    try:
        subprocess.run([TOOLS / "dcraw_emu.exe", "-h", "-w", "-Z", str(ppm), str(source)],
                       capture_output=True, timeout=180, creationflags=0x08000000)
    except subprocess.TimeoutExpired:
        return {"id": index, "path": source.as_posix(), "ok": False, "why": "timeout"}
    after = digest(source)
    if before != after:
        raise RuntimeError(f"source changed: {source}")
    if not ppm.is_file():
        return {"id": index, "path": source.as_posix(), "ok": False, "why": "no preview"}
    subprocess.run([TOOLS / "gm.exe", "convert", str(ppm), "-resize", "220x140", str(jpg)],
                   check=True, timeout=120, creationflags=0x08000000)
    ppm.unlink()
    return {"id": index, "path": source.as_posix(), "ok": True, "sha256": before}


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    sources = sorted(p for folder in FOLDERS for p in (CORPUS / folder).rglob("*")
                     if p.is_file() and p.suffix.lower()[1:] in EXTS)
    with concurrent.futures.ThreadPoolExecutor(4) as group:
        rows = list(group.map(one, enumerate(sources)))
    (OUT / "index.json").write_text(json.dumps(rows, indent=1), encoding="utf8")
    thumbs = [str(OUT / f"{row['id']:03}.jpg") for row in rows if row["ok"]]
    for first in range(0, len(thumbs), 30):
        subprocess.run([TOOLS / "gm.exe", "montage", "-font", "Arial", "-label", "%f",
                        *thumbs[first:first + 30], "-tile", "6x", "-geometry", "220x160+3+3",
                        str(OUT / f"sheet-{first // 30}.jpg")], check=True,
                       creationflags=0x08000000)
    print(f"{len(thumbs)}/{len(rows)} thumbnails in {OUT}")


if __name__ == "__main__":
    main()
