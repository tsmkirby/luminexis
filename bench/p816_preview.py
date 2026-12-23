"""P8-16 scout (part 3): larger previews of the shortlisted frames, for choosing the four scenes.

Reads each source once (embedded preview only), hashes it, and writes an 800 px JPEG into
D:/Dev-temp/luminexis/P8-16/scout/big/. Nothing is written beside the originals.
"""
import hashlib
import subprocess
import sys
from pathlib import Path

ROOT = Path("D:/Dev-temp/luminexis/P8-16/scout/big")
TOOLS = Path("C:/msys64/ucrt64/bin")


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


CORPUS = [Path("C:/Dev/LUMINEXIS_data/corpus"), Path("C:/Dev/LUMINEXIS-vibrance/bench/work/fullcorpus")]


def resolve(rel):
    for base in CORPUS:
        candidate = base / rel
        if candidate.is_file():
            return candidate
    raise FileNotFoundError(rel)


def preview(source, label):
    source = resolve(source)
    ROOT.mkdir(parents=True, exist_ok=True)
    before = digest(source)
    ppm = ROOT / f"{label}.ppm"
    jpg = ROOT / f"{label}.jpg"
    subprocess.run([TOOLS / "dcraw_emu.exe", "-h", "-w", "-Z", str(ppm), str(source)],
                   capture_output=True, timeout=300, creationflags=0x08000000)
    if not ppm.is_file():
        print(f"{label}: no preview")
        return
    subprocess.run([TOOLS / "gm.exe", "convert", str(ppm), "-resize", "800x800", str(jpg)],
                   check=True, timeout=180, creationflags=0x08000000)
    ppm.unlink()
    after = digest(source)
    assert before == after, source
    print(f"{label}: {jpg.name} ({jpg.stat().st_size} bytes)")


if __name__ == "__main__":
    for pair in sys.argv[1:]:
        label, source = pair.split("=", 1)
        preview(source, label)
