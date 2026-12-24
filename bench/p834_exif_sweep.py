"""P8-34: find corpus RAWs whose export EXIF packet would exceed a JPEG APP1 segment."""

import json
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

PROBE = Path(r"D:\Dev-temp\luminexis\P8-34\target\release\examples\exif_probe.exe")
LIMIT = 65_533
RAW = set("3fr arw cr2 cr3 crw dcr dng erf iiq kdc mos mrw nef nrw orf pef raf rw2 rwl srw sti".split())


def probe(path):
    try:
        result = subprocess.run([str(PROBE), str(path)], capture_output=True, text=True,
                                timeout=120)
    except subprocess.TimeoutExpired:
        return path, None
    text = result.stdout.strip().splitlines()
    if not text:
        return path, None
    if text[-1].startswith("packet"):
        return path, int(text[-1].split()[1])
    return path, None


def main():
    root = Path(sys.argv[1])
    files = [p for p in sorted(root.rglob("*")) if p.is_file() and p.suffix.lower()[1:] in RAW]
    over = []
    with ThreadPoolExecutor(max_workers=8) as pool:
        for path, size in pool.map(probe, files):
            if size is None:
                print(f"NOPACKET {path.relative_to(root)}")
            elif size > LIMIT:
                over.append((path, size))
                print(f"OVER {size:>7} {path.relative_to(root)}")
    print(f"{len(over)} of {len(files)} files exceed {LIMIT} bytes")
    Path(r"D:\Dev-temp\luminexis\P8-34\evidence\exif-overflow.json").write_text(
        json.dumps([{"path": str(p), "bytes": s} for p, s in over], indent=1), encoding="utf-8")


if __name__ == "__main__":
    main()
