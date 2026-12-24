"""P8-30: fetch and verify the public measurement artefacts the Lightroom reference model uses.

Two files, both public and both recorded in `docs/design/overlap/vibrance-saturation.md`:

  raw_vibrance.bin  an independent, MIT-licensed measurement of Camera Raw 18.7's Vibrance as a
                    36 x 12 x 11 grid of linear [s'/s, v'/v] factors in linear ProPhoto HSV,
                    from the rawmakase project (`docs/color-mixer.md` there describes the method:
                    a 16-bit lossless linear-profile DNG chart, 10 deg hue steps, the eight slider
                    knots -100/-75/-50/-25/+25/+50/+75/+100). 152,064 bytes of u16 at 1/8000.
  LICENSE           that project's MIT licence, kept beside the table.

Nothing Adobe is downloaded: the table is a third party's measurements of a commercial product's
output, not Adobe code, assets or profiles.

    python bench/p830_fetch.py            # download (or verify) into bench/work/p830/
    python bench/p830_fetch.py --check    # verify only, non-zero exit if missing or changed
"""
import hashlib
import sys
import urllib.request
from pathlib import Path

WORK = Path(__file__).resolve().parent / "work" / "p830"
BASE = "https://raw.githubusercontent.com/pch/rawmakase/main/"

FILES = {
    "raw_vibrance.bin": dict(
        url=BASE + "crates/rawmakase-engine/src/develop/raw_vibrance.bin",
        sha256="c5cbe0b72fd5b30c4eadce273ccd741f02b18e226de1d7327e76c7a8ad168804",
        size=152064,
        what="Camera Raw 18.7 Vibrance, measured (rawmakase, MIT)"),
    "rawmakase-LICENSE": dict(
        url=BASE + "LICENSE",
        sha256=None,
        size=None,
        what="rawmakase's MIT licence"),
}


def sha256(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def main():
    check_only = "--check" in sys.argv
    WORK.mkdir(parents=True, exist_ok=True)
    ok = True
    for name, info in FILES.items():
        path = WORK / name
        if not path.is_file():
            if check_only:
                print(f"  {name:20} ABSENT")
                ok = False
                continue
            print(f"  {name:20} downloading ...", flush=True)
            with urllib.request.urlopen(info["url"], timeout=120) as response:
                path.write_bytes(response.read())
        digest = sha256(path)
        good = info["sha256"] is None or digest == info["sha256"]
        sized = info["size"] is None or path.stat().st_size == info["size"]
        ok = ok and good and sized
        print(f"  {name:20} {'MATCH' if good and sized else 'CHANGED'} {digest[:16]}... "
              f"{path.stat().st_size} bytes  {info['what']}")
    print(f"\nartefacts verified: {ok}")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
