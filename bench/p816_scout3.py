"""P8-16 scout (part 4): rank the second thumbnail batch (the folders P5-35's index missed)."""
import json
from pathlib import Path

import numpy as np
from PIL import Image

from p816_scout import stats

OUT = Path("D:/Dev-temp/luminexis/P8-16/scout/thumbs")


def main():
    index = json.loads((OUT / "index.json").read_text(encoding="utf8"))
    rows = []
    for entry in index:
        thumb = OUT / f"{entry['id']:03}.jpg"
        if not entry["ok"] or not thumb.is_file():
            continue
        rgb = np.asarray(Image.open(thumb).convert("RGB"), np.float64) / 255.0
        row = {"id": entry["id"], "path": entry["path"], "name": Path(entry["path"]).name}
        row.update(stats(rgb))
        rows.append(row)
    (OUT / "stats.json").write_text(json.dumps(rows, indent=1), encoding="utf8")
    for key, reverse in (("skin_share", True), ("sat_frac", True), ("muted_frac", True),
                         ("sky_share", True), ("foliage_share", True)):
        print(key)
        for r in sorted(rows, key=lambda r: r[key], reverse=reverse)[:6]:
            print(f"   {r['id']:3} {r[key]:.4f} {r['name'][:70]}")


if __name__ == "__main__":
    main()
