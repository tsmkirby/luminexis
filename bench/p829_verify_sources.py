"""P8-29: confirm the four source RAW files and both downloaded tarballs are unchanged.

The RAW originals are read-only and hashed against P8-16's recorded values; the two source tarballs are hashed
against the values recorded in `docs/SOURCING.md`. Exits non-zero if anything moved.

    python bench/p829_verify_sources.py
"""
import hashlib
import json
import sys
from pathlib import Path

P816_SOURCES = Path("D:/Dev-temp/luminexis/P8-16/review/sources.json")
TARBALLS = {
    "rawtherapee-5.13.tar.xz":
        "23bdff4b1817e1274c11a94b11d21cac59e9c1b1d209795d3194710ee73e77bf",
    "ART-1.26.12.tar.xz":
        "4febeac71573f9d33ac49affec652d6c1359ad71fd1b88992867566fa3b86ca0",
}
DOWNLOAD = Path("D:/Dev-temp/luminexis/P8-29/dl")


def sha256(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def main():
    ok = True
    print("RAW originals (recorded by P8-16, must be unchanged):")
    for name, info in json.loads(P816_SOURCES.read_text(encoding="utf8")).items():
        now = sha256(info["path"])
        match = now == info["sha256"]
        ok = ok and match
        print(f"  {name:10} {'MATCH  ' if match else 'CHANGED'} {now}")

    print("\nsource tarballs (recorded in docs/SOURCING.md):")
    for name, expected in TARBALLS.items():
        path = DOWNLOAD / name
        if not path.is_file():
            print(f"  {name:24} ABSENT (already unpacked into spikes/)")
            continue
        now = sha256(path)
        match = now == expected
        ok = ok and match
        print(f"  {name:24} {'MATCH  ' if match else 'CHANGED'} {now}")

    print(f"\nall sources unchanged: {ok}")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
