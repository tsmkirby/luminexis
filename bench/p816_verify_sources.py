"""P8-16: confirm the four source RAW files are byte-identical to their recorded hashes."""
import hashlib
import json
from pathlib import Path

sources = json.loads(Path("D:/Dev-temp/luminexis/P8-16/review/sources.json").read_text(encoding="utf8"))
ok = True
for name, info in sources.items():
    with open(info["path"], "rb") as stream:
        now = hashlib.file_digest(stream, "sha256").hexdigest()
    match = now == info["sha256"]
    ok = ok and match
    print(f"{name:10} {'MATCH  ' if match else 'CHANGED'} {now}")
print(f"\nall originals unchanged: {ok}")
