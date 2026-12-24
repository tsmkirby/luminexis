"""P8-16: check the four candidate scene RAWs decode in darktable 5.6.2, and report size.

Renders at a small width so this stays cheap; the source files are hashed before and after.
"""
import hashlib
import json
import os
import subprocess
import time
from pathlib import Path

ROOT = Path("D:/Dev-temp/luminexis/P8-16")
DT = Path("C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/bin/darktable-cli.exe")
CORPUS = Path("C:/Dev/LUMINEXIS_data/corpus")
FILES = {
    "portrait": CORPUS / "rawspeed/samsung-phaseone/Phase_One_-_P40+_-_IIQ_S_(4_3).IIQ",
    "landscape": CORPUS / "rawspeed/samsung-phaseone/Samsung_-_NX1_-_14bit_(3_2).srw",
    "muted": CORPUS / "rawspeed/dng/Ricoh_-_GR_-_12bit_(4_3).DNG",
    "saturated": CORPUS / "rawspeed/sony/Sony_-_ZV-E10M2_-_12bit_(4_3).ARW",
}


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def main():
    out = ROOT / "probe"
    out.mkdir(parents=True, exist_ok=True)
    for name, source in FILES.items():
        before = digest(source)
        started = time.perf_counter()
        result = subprocess.run(
            [str(DT), str(source), str(out / f"{name}.tif"), "--icc-type", "LIN_REC2020",
             "--width", "400", "--height", "400", "--hq", "true", "--core",
             "--disable-opencl", "--configdir", str(out / "cfg"), "--cachedir", str(out / "cache"),
             "--library", ":memory:", "--conf", "write_sidecar_files=never",
             "--conf", "plugins/imageio/format/tiff/bpp=32",
             "--conf", "plugins/imageio/format/tiff/compress=0"],
            capture_output=True, timeout=600, creationflags=0x08000000)
        seconds = time.perf_counter() - started
        after = digest(source)
        assert before == after, source
        ok = result.returncode == 0 and (out / f"{name}.tif").is_file()
        print(f"{name:10} rc={result.returncode} {seconds:6.2f}s ok={ok} {source.name}")
        if not ok:
            print("   ", result.stderr.decode("utf8", "ignore")[-400:].replace("\n", " | "))


if __name__ == "__main__":
    main()
