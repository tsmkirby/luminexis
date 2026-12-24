"""P8-16 scout: rank the corpus for the four scene types the vibrance comparison needs.

Reuses the 220x140 thumbnails another bench job already extracted (read-only), so nothing
large is decoded again. Statistics are in encoded sRGB, which is all a thumbnail offers.

Run with a Python that has numpy:
    PYTHONPATH=C:\\Dev\\ChromaScope\\.venv\\Lib\\site-packages python bench/p816_scout.py
"""
import json
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path("D:/Dev-temp/luminexis/P8-16")
SCOUT = ROOT / "scout"
THUMBS = Path("D:/Dev-temp/luminexis/P5-35/review/scout")
CORPUS = [Path("C:/Dev/LUMINEXIS_data/corpus"), Path("C:/Dev/LUMINEXIS-vibrance/bench/work/fullcorpus")]

M1 = np.array([[0.4122214708, 0.5363325363, 0.0514459929],
               [0.2119034982, 0.6806995451, 0.1073969566],
               [0.0883024619, 0.2817188376, 0.6299787005]])
M2 = np.array([[0.2104542553, 0.7936177850, -0.0040720468],
               [1.9779984951, -2.4285922050, 0.4505937099],
               [0.0259040371, 0.7827717662, -0.8086757660]])


def srgb_decode(c):
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


def oklab(rgb):
    return np.cbrt(srgb_decode(rgb) @ M1.T) @ M2.T


def hsv(rgb):
    mx = rgb.max(-1)
    mn = rgb.min(-1)
    d = mx - mn
    s = np.divide(d, mx, out=np.zeros_like(mx), where=mx > 1e-12)
    return s, mx


def stats(rgb):
    lab = oklab(rgb)
    chroma = np.hypot(lab[..., 1], lab[..., 2])
    s, v = hsv(rgb)
    hue = np.degrees(np.arctan2(lab[..., 2], lab[..., 1])) % 360.0
    # ChromaScope's skin-candidate gate, chromascope/analysis/skin.py:55-56 (HSV hue, S, V).
    skin = ((hue <= 50.0) | (hue >= 345.0)) & (s >= 0.10) & (s <= 0.75) & (v >= 0.20) & (v <= 0.98)
    sky = (v > 0.45) & (s > 0.15) & (hue > 200.0) & (hue < 300.0)
    foliage = (hue > 90.0) & (hue < 165.0) & (s > 0.20)
    return {
        "chroma_mean": float(chroma.mean()),
        "chroma_p95": float(np.percentile(chroma, 95)),
        "sat_frac": float((chroma > 0.15).mean()),
        "muted_frac": float((chroma < 0.05).mean()),
        "skin_share": float(skin.mean()),
        "sky_share": float(sky.mean()),
        "foliage_share": float(foliage.mean()),
        "s_mean": float(s.mean()),
        "v_mean": float(v.mean()),
    }


def resolve(rel):
    for base in CORPUS:
        p = base / rel
        if p.is_file():
            return p
    return None


def main():
    SCOUT.mkdir(parents=True, exist_ok=True)
    index = json.loads((THUMBS / "index.json").read_text(encoding="utf8"))
    rows = []
    for entry in index:
        thumb = THUMBS / f"{entry['id']:02}.jpg"
        if not thumb.is_file():
            continue
        source = resolve(Path(entry["path"]).relative_to("bench/work/fullcorpus"))
        if source is None:
            continue
        rgb = np.asarray(Image.open(thumb).convert("RGB"), np.float64) / 255.0
        row = {"id": entry["id"], "path": source.as_posix(), "name": source.name}
        row.update(stats(rgb))
        rows.append(row)
    (SCOUT / "stats.json").write_text(json.dumps(rows, indent=1), encoding="utf8")

    def top(key, n=6, reverse=True):
        ordered = sorted(rows, key=lambda r: r[key], reverse=reverse)[:n]
        return [(r["id"], r["name"], round(r[key], 4)) for r in ordered]

    picks = {
        "skin": top("skin_share"),
        "saturated": top("sat_frac"),
        "muted": top("muted_frac"),
        "landscape": sorted(rows, key=lambda r: r["sky_share"] * r["foliage_share"], reverse=True)[:6],
    }
    for key, value in picks.items():
        print(key)
        for item in value:
            print("  ", item)
    print(f"{len(rows)} frames ranked; stats in {SCOUT / 'stats.json'}")


if __name__ == "__main__":
    main()
