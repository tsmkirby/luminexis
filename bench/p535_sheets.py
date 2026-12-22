"""Build full-frame sheets and unscaled crops from the P5-35 exports."""
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import tempfile

from p535_effects import LEVELS, REVIEW

GM = Path("C:/msys64/ucrt64/bin/gm.exe")
FONT = "C:/Windows/Fonts/arial.ttf"

def gm(*args, capture=False):
    return subprocess.run([GM, *args], stdout=subprocess.PIPE if capture else None,
                          check=True, timeout=120, creationflags=subprocess.CREATE_NO_WINDOW).stdout

def dimensions(path):
    with path.open("rb") as stream:
        header = stream.read(26)
    assert header[:8] == b"\x89PNG\r\n\x1a\n", path
    return struct.unpack(">IIB", header[16:25])

def infile(case, level, engine, suffix):
    return REVIEW / "frames" / f"{case}-{level}-{engine}{suffix}.png"

def image_for(case, level, engine, suffix):
    if case.startswith("glow-") and level == "base":
        return infile("glow", level, engine, suffix)
    return infile(case, level, engine, suffix)

def sheet(case, suffix, region, xy=None):
    label = {
        "full": "Fitted frame",
        "sky": "Sky / upper edge at 100%",
        "corner": "Corner at 100%",
        "skin": "Printed skin tones at 100%",
        "flat": "Gray wedge at 100%",
        "halo": "Sky / building edge at 100%",
    }[region]
    tile = (535, 365) if xy is None else (336, 202)
    width, height = tile
    suffix_text = " | 1500 px export" if suffix else ""
    with tempfile.TemporaryDirectory(dir=REVIEW) as tmpdir:
        tmp = Path(tmpdir)
        rows = []
        for level in ("base", *LEVELS):
            cells = []
            for engine, backend in (("dt", "darktable"), ("gc", "GreyCard")):
                src = image_for(case, level, engine, suffix)
                image = tmp / "body.png"
                status = f"{backend} | {level}{suffix_text}"
                if not src.exists() or (case == "glow-halation" and engine == "dt" and level != "base"):
                    gm("convert", "-size", f"{width}x{height}", "xc:#262626", image)
                    status += " | unavailable"
                else:
                    w, h, _ = dimensions(src)
                    if xy is None:
                        gm("convert", src, "-thumbnail", f"{width}x{height}",
                           "-background", "#262626", "-gravity", "center",
                           "-extent", f"{width}x{height}", image)
                    else:
                        x = min(w - width, max(0, round(xy[0]*w - width/2)))
                        y = min(h - height, max(0, round(xy[1]*h - height/2)))
                        gm("convert", src, "-crop", f"{width}x{height}+{x}+{y}", "+page", image)
                    status += f" | {w}x{h}"
                bar = tmp / "bar.png"
                gm("convert", "-size", f"{width}x29", "xc:#262626", "-font", FONT,
                   "-pointsize", "14", "-fill", "white", "-draw", f"text 9,19 '{status}'", bar)
                cell = tmp / f"{engine}-{level}.png"
                gm("convert", bar, image, "-append", cell)
                cells.append(cell)
            row = tmp / f"{level}.png"
            gm("convert", *cells, "+append", row)
            rows.append(row)
        title = tmp / "title.png"
        gm("convert", "-size", f"{2*width}x34", "xc:#262626", "-font", FONT,
           "-pointsize", "17", "-fill", "white", "-draw", f"text 9,23 '{case}{suffix_text} | {label}'", title)
        dest = REVIEW / "sheets" / f"{case}{suffix}-{region}.{('jpg' if xy is None else 'png')}"
        gm("convert", title, *rows, "-append", dest)

def delta(base, variant, pos):
    def decode(path):
        w, h, _ = dimensions(path)
        x = round(pos[0] * w - 32)
        y = round(pos[1] * h - 32)
        return gm("convert", path, "-crop", f"64x64+{x}+{y}", "+page",
                  "-depth", "8", "rgb:-", capture=True)
    a, b = decode(base), decode(variant)
    assert len(a) == len(b) == 64 * 64 * 3
    d = [(.2126*(b[i]-a[i]) + .7152*(b[i+1]-a[i+1]) + .0722*(b[i+2]-a[i+2]))
         for i in range(0, len(a), 3)]
    avg = sum(d)/len(d)
    rms = (sum(x*x for x in d)/len(d))**0.5
    return {"mean_luma_codes": round(avg, 3), "rms_luma_codes": round(rms, 3)}

def main():
    (REVIEW / "sheets").mkdir(exist_ok=True)
    cases = {
        "vignette-center": {"corner": (0.04, 0.08)},
        "vignette-landscape": {"sky": (0.06, 0.13)},
        "vignette-landscape-crop": {"sky": (0.06, 0.13)},
        "grain-chart": {"flat": (0.285, 0.66), "skin": (0.51, 0.79)},
        "grain-chart-crop": {"flat": (0.23, 0.70), "skin": (0.51, 0.83)},
        "glow-bloom": {"halo": (0.46, 0.135)},
        "glow-diffusion": {"halo": (0.46, 0.135)},
        "glow-halation": {"halo": (0.46, 0.135)},
    }
    rows = []
    for case, regions in cases.items():
        for suffix in ("", "-1500") if case == "grain-chart" else ("",):
            if not any(image_for(case, "low", side, suffix).exists() for side in ("dt", "gc")):
                continue
            sheet(case, suffix, "full")
            for region, pos in regions.items():
                sheet(case, suffix, region, pos)
                for side in ("dt", "gc"):
                    base = image_for(case, "base", side, suffix)
                    for level in LEVELS:
                        variant = image_for(case, level, side, suffix)
                        if base.exists() and variant.exists():
                            rows.append(dict(case=case+suffix, engine=side, level=level,
                                             region=region, **delta(base, variant, pos)))
    files = {}
    for p in sorted((REVIEW/"frames").glob("*.png")):
        with p.open("rb") as stream:
            files[p.name] = dict(dimensions=dimensions(p), file_sha256=hashlib.file_digest(stream,"sha256").hexdigest())
    (REVIEW / "pixel-checks.json").write_text(json.dumps(dict(patches=rows, files=files),indent=2))

if __name__ == "__main__":
    main()
