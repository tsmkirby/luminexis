#!/usr/bin/env python3
"""Compare GreyCard develop with darktable in linear Rec.2020."""
from __future__ import annotations

import argparse
import hashlib
import os
import shutil
import subprocess
import sys
from pathlib import Path

import numpy as np
import tifffile
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
ORACLE_DIR = ROOT / "spikes/s3_oracle"
GREYCARD = ROOT / "spikes/s5_greycard/target/release/greycard.exe"
SCRATCH = ROOT / "spikes/s5_greycard/work/p307d"
OUT = ROOT / "docs/tasks/p307d"
NIKON = Path(r"C:\Dev\LUMINEXIS_data\corpus\nikon")
SELECTED = ("D750", "D850", "Z_6_2", "Z_f")


def sha(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def y709(a):
    return a[..., 0] * .2126 + a[..., 1] * .7152 + a[..., 2] * .0722


def down(a, step=8):
    return a[::step, ::step]


def align(a, b):
    """Return crop pair and b-origin offset (dy, dx); search +/- 96 full pixels."""
    ya, yb = down(y709(a)), down(y709(b))
    best = (-np.inf, 0, 0)
    # Search at 8-pixel increments, with robust mean-centred normalized correlation.
    for dy in range(-12, 13):
        for dx in range(-12, 13):
            ay0, by0 = max(0, dy), max(0, -dy)
            ax0, bx0 = max(0, dx), max(0, -dx)
            hh = min(ya.shape[0] - ay0, yb.shape[0] - by0)
            ww = min(ya.shape[1] - ax0, yb.shape[1] - bx0)
            if hh < min(ya.shape[0], yb.shape[0]) * .55 or ww < min(ya.shape[1], yb.shape[1]) * .55:
                continue
            x = ya[ay0:ay0 + hh, ax0:ax0 + ww]
            z = yb[by0:by0 + hh, bx0:bx0 + ww]
            # Ignore differing exposure, and exclude saturated tails.
            mask = (x > .01) & (z > .01) & (x < np.percentile(x, 98)) & (z < np.percentile(z, 98))
            xv, zv = x[mask], z[mask]
            if xv.size < 1000:
                continue
            xv, zv = xv - xv.mean(), zv - zv.mean()
            score = float(np.dot(xv, zv) / (np.linalg.norm(xv) * np.linalg.norm(zv) + 1e-20))
            if score > best[0]:
                best = (score, dy, dx)
    _, ddy, ddx = best
    # Convert downsample coordinates to source pixels and crop to common overlap.
    dy, dx = ddy * 8, ddx * 8
    ay0, by0 = max(0, dy), max(0, -dy)
    ax0, bx0 = max(0, dx), max(0, -dx)
    hh = min(a.shape[0] - ay0, b.shape[0] - by0)
    ww = min(a.shape[1] - ax0, b.shape[1] - bx0)
    hh, ww = hh - hh % 8, ww - ww % 8
    return a[ay0:ay0 + hh, ax0:ax0 + ww], b[by0:by0 + hh, bx0:bx0 + ww], (dy, dx), best[0]


def oklab(rgb):
    # Linear Rec.2020 -> XYZ D65 -> LMS -> OKLab.
    xyz = rgb @ np.array([[.63695805, .14461690, .16888098],
                          [.26270021, .67799807, .05930172],
                          [0., .02807269, 1.06098506]], dtype=np.float32).T
    lms = xyz @ np.array([[.81902244, .36190626, -.12887378],
                          [.03298365, .92928686, .03614467],
                          [.04817719, .26423953, .63354783]], dtype=np.float32).T
    lms = np.cbrt(np.maximum(lms, 0))
    return lms @ np.array([[.21045426, .79361779, -.00407205],
                           [1.97799850, -2.42859221, .45059371],
                           [.02590404, .78277177, -.80867577]], dtype=np.float32).T


def sobel_mag(y):
    p = np.pad(y, 1, mode="edge")
    gx = (p[:-2, 2:] + 2*p[1:-1, 2:] + p[2:, 2:] - p[:-2, :-2] - 2*p[1:-1, :-2] - p[2:, :-2])
    gy = (p[2:, :-2] + 2*p[2:, 1:-1] + p[2:, 2:] - p[:-2, :-2] - 2*p[:-2, 1:-1] - p[:-2, 2:])
    return np.hypot(gx, gy)


def stats(v):
    v = v[np.isfinite(v)]
    if not v.size:
        return "n/a"
    return "/".join(f"{x:.3f}" for x in np.percentile(v, [50, 95, 99, 100]))


def pngs(name, ref, test, de):
    OUT.mkdir(parents=True, exist_ok=True)
    # Heatmap percentile scaling retains structure while keeping a stable legend range.
    scale = max(float(np.percentile(de, 99)), .1)
    heat = np.clip(de / scale, 0, 1)
    rgb = np.stack([np.clip(1.5*heat, 0, 1), np.clip(1.5-abs(2*heat-1)*1.5, 0, 1), np.clip(1-1.5*heat, 0, 1)], -1)
    Image.fromarray((rgb * 255).astype(np.uint8)).save(OUT / f"{name}-de.png")
    h, w = ref.shape[:2]
    y, x = h // 3, w // 3
    ch, cw = min(512, h-y), min(512, w-x)
    def view(a):
        a = np.maximum(a[y:y+ch, x:x+cw], 0)
        a = a / (1 + a)
        a = np.where(a <= .0031308, 12.92*a, 1.055*np.power(a, 1/2.4)-.055)
        return np.clip(a*255, 0, 255).astype(np.uint8)
    pair = np.concatenate([view(ref), view(test)], axis=1)
    Image.fromarray(pair).save(OUT / f"{name}-crop.png")


def xmp(path: Path, oracle, ev):
    # Explicitly disable sigmoid and install the requested exposure module; defaults remain otherwise.
    from importlib.util import spec_from_file_location, module_from_spec
    spec = spec_from_file_location("oracle", oracle)
    mod = module_from_spec(spec); spec.loader.exec_module(mod)
    ops = [("sigmoid", 1, ""), ("exposure", 7, mod.exposure_params(ev))]
    items = "".join(f'<rdf:li darktable:num="{i}" darktable:operation="{op}" darktable:enabled="{0 if op == "sigmoid" else 1}" darktable:modversion="{ver}" darktable:params="{p}" darktable:multi_name="" darktable:multi_name_hand_edited="0" darktable:multi_priority="0" darktable:blendop_version="14" darktable:blendop_params="gz11eJxjYGBgkGAAgRNODESDBnsIHll8ALZBGQQ="/>' for i,(op,ver,p) in enumerate(ops))
    path.write_text(f'''<?xml version="1.0" encoding="UTF-8"?><x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:darktable="http://darktable.sf.net/" darktable:xmp_version="5" darktable:raw_params="0" darktable:auto_presets_applied="0" darktable:history_end="2"><darktable:history><rdf:Seq>{items}</rdf:Seq></darktable:history></rdf:Description></rdf:RDF></x:xmpmeta>''', encoding="utf-8")


def files():
    found = []
    if NIKON.exists():
        for p in sorted(NIKON.glob("*.NEF")):
            if any(tag.lower() in p.name.lower() for tag in SELECTED): found.append(p)
    for p in (ORACLE_DIR / "fixtures/leica_m10.dng", ORACLE_DIR / "fixtures/canon_r6.cr3"):
        if p.exists(): found.append(p)
    return found


def main():
    ap = argparse.ArgumentParser()
    ap.parse_args()
    SCRATCH.mkdir(parents=True, exist_ok=True); OUT.mkdir(parents=True, exist_ok=True)
    envdirs = [SCRATCH / n for n in ("appdata", "localappdata", "xdg")]
    for p in envdirs: p.mkdir(parents=True, exist_ok=True)
    os.environ.update(APPDATA=str(envdirs[0]), LOCALAPPDATA=str(envdirs[1]), XDG_CONFIG_HOME=str(envdirs[2]))
    sys.path.insert(0, str(ORACLE_DIR))
    import oracle
    oracle.WORK = SCRATCH / "darktable"
    raw_files = files()
    if not raw_files: raise SystemExit(f"No corpus raws found; expected Nikon under {NIKON} and Phase 0 fixtures under {ORACLE_DIR / 'fixtures'}")
    before = {str(p): sha(p) for p in raw_files}
    rows = []
    for raw in raw_files:
        name = raw.stem.lower().replace("nikon_-_", "").replace(" ", "-")
        copy = SCRATCH / raw.name
        shutil.copy2(raw, copy)
        gc_tif = SCRATCH / f"{name}-greycard.tif"
        # This `develop` implementation is CPU-only and takes no sidecars; the
        # built binary's help confirms it has no --cpu/--no-sidecars switches.
        # Matched to darktable 5.6.2 defaults (RCD demosaic, inpaint-opposed highlights, no CA, no hot-pixel repair).
        # LX_GC_MODE=default uses GreyCard's own defaults instead (AMaZE+VNG4, CA and hot pixels on).
        extra = [] if os.environ.get("LX_GC_MODE") == "default" else ["--demosaic", "rcd", "--no-ca", "--no-hot-pixels", "--highlights", "opposed"]
        subprocess.run([str(GREYCARD), "develop", str(copy), "--output", str(gc_tif), "--on-exists", "overwrite", *extra], check=True, env=os.environ.copy())
        grey_raw = tifffile.imread(gc_tif)
        grey = grey_raw.astype(np.float32)
        if grey_raw.dtype == np.uint16: grey /= 65535.0
        row = {"name": name, "shape_grey": grey.shape}
        for ev,label in ((0.0,"0ev"),(.7,"p07ev")):
            xm = SCRATCH / f"{name}-{label}.xmp"; xmp(xm, ORACLE_DIR / "oracle.py", ev)
            dt = oracle.render(copy, xm, "rec2020_linear", use_opencl=False)
            a,b,offset,corr = align(dt, grey)
            ya,yb = y709(a),y709(b)
            ratio = float(np.mean(yb)/max(np.mean(ya),1e-20))
            # Least squares gain from DT to GreyCard, restricted to darktable mid-tones.
            mask=(ya>.05)&(ya<.5)&np.isfinite(ya)&np.isfinite(yb)
            gain=float(np.sum(ya[mask]*yb[mask])/max(np.sum(ya[mask]**2),1e-20))
            scaled=np.maximum(a*gain,0)
            delta=np.linalg.norm(oklab(np.maximum(b,0))-oklab(scaled),axis=-1)*100
            edge=sobel_mag((ya+yb)*.5)
            edge_cut=np.percentile(edge,95)
            mid=(ya>.05)&(ya<.5)&(yb>.05)&(yb<.5)
            hi=(ya>.8)|(yb>.8)
            channel=np.mean(b,axis=(0,1))/np.maximum(np.mean(a,axis=(0,1)),1e-20)
            key=label
            row[key]={"ratio":ratio,"gain":gain,"channels":channel.tolist(),"offset":offset,"corr":corr,
                      "de":stats(delta),"mid":stats(delta[mid]),"hi":stats(delta[hi]),"edge":stats(delta[edge>=edge_cut]),
                      "shape":a.shape}
            if label == "0ev": pngs(name,a*gain,b,delta)
        rows.append(row)
    after={str(p):sha(p) for p in raw_files}
    with (OUT / "measurements.json").open("w",encoding="utf-8") as f:
        import json; json.dump({"before":before,"after":after,"results":rows},f,indent=2)
    print(f"Measured {len(rows)} raws; outputs in {OUT}")
    for r in rows:
        m=r["0ev"]
        print(r["name"],"offset",m["offset"],"ratio",f"{m['ratio']:.5f}","gain",f"{m['gain']:.5f}","dE",m["de"],"mid",m["mid"],"high",m["hi"],"edge",m["edge"])
    if before != after: raise SystemExit("ERROR: original corpus hashes changed")


if __name__ == "__main__": main()
