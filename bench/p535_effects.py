"""P5-35 offscreen corpus render sweep. Run from the worktree root."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import time

from make_xmp import BLEND, make_xmp

ROOT = Path("D:/Dev-temp/luminexis/P5-35")
REVIEW = ROOT / "review"
MAIN = Path("C:/Dev/LUMINEXIS")
LOCAL = Path.cwd()
LEVELS = ("low", "medium", "high")
CROP = (0.10, 0.1, 0.9, 0.9)

def staged(rel):
    return next(base / rel for base in (LOCAL, MAIN) if (base / rel).is_file())

DT = staged("spikes/s4_dt_build/install/bin/darktable-cli.exe")
GC = Path(os.environ.get("P535_GREYCARD", ROOT / "target" / "release" / "greycard.exe"))
if not GC.is_file():
    GC = staged("spikes/s5_greycard/target/release/greycard.exe")

def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()

def packed(fmt, *values):
    return struct.pack("<" + fmt, *values).hex()

def blend_hex(opacity):
    # darktable v14, develop/blend.h and blend.c: uniform Normal in Lab.
    # Missing blend data is intentional for modules using stock settings.
    body = struct.pack("<IiIffIIIfI4f3I", 1, 2, 0x18, 0, opacity,
                       0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0)
    body += struct.pack("<80f", *([0, 0, 1, 1]*16), *([0]*16))
    body += struct.pack("<20siii", b"", 0, -1, 0)
    assert len(body) == 420
    return body.hex()

def run(command, stem, output):
    elapsed = time.perf_counter()
    env = os.environ | {"RAYON_NUM_THREADS": "8"}
    if str(command[0]).endswith("darktable-cli.exe"):
        env |= {"OMP_STACKSIZE": "64M", "GOMP_STACKSIZE": "64M"}
        if stem.startswith("glow") or os.environ.get("P535_DT_TIFF") == "1":
            env["OMP_NUM_THREADS"] = "1"
    with (REVIEW / "logs" / (stem + ".log")).open("wb") as log:
        try:
            with subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT,
                                  env=env, creationflags=subprocess.CREATE_NO_WINDOW) as child:
                try:
                    code = child.wait(timeout=590)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()
                    code = "timeout (590 s, killed)"
        except OSError as exc:
            code = str(exc)
    row = dict(name=stem, command=[str(arg) for arg in command],
               threads_env={k: env[k] for k in ("OMP_NUM_THREADS", "OMP_STACKSIZE", "GOMP_STACKSIZE", "RAYON_NUM_THREADS") if k in env},
               seconds=round(time.perf_counter() - elapsed, 3),
               exit=code, bytes=output.stat().st_size if output.exists() else 0)
    with (REVIEW / "timings.jsonl").open("a", encoding="utf8") as log:
        log.write(json.dumps(row) + "\n")
    print(stem, row["seconds"], code, row["bytes"], flush=True)

def develop(engine, case, level, src, *, ops=(), edit=None, section=None, scaled=False, cropped=False, opacity=None):
    if os.environ.get("P535_ENGINE", engine) != engine:
        return
    suffix = "-1500" if scaled else ""
    stem = f"{case}-{level}-{engine}{suffix}"
    if os.environ.get("P535_ONLY", stem) != stem:
        return
    output = REVIEW / "frames" / (stem + ".png")
    if output.exists():
        return
    render = output
    if engine == "dt":
        if case.startswith("glow") or os.environ.get("P535_DT_TIFF") == "1":
            render = output.with_suffix(".tif")
        args = [DT, src]
        if cropped:
            ops = [("crop", 3, packed("4fii", *CROP, -1, -1)), *ops]
        if ops:
            xmp = ROOT / "xmp" / (stem + ".xmp")
            make_xmp(xmp, ops)
            history = xmp.read_text(encoding="utf8")
            field = f' darktable:blendop_params="{BLEND}"'
            replacement = "" if opacity is None else f' darktable:blendop_params="{blend_hex(opacity)}"'
            xmp.write_text(history.replace(field, replacement), encoding="utf8")
            args.append(xmp)
        args += [render, "--icc-type", "srgb"]
        if scaled:
            args += ["--width", "1500", "--height", "1500"]
        args += ["--core", "--configdir", ROOT / "dt-config", "--cachedir",
                 ROOT / "dt-cache", "--disable-opencl", "-t", "1" if render != output else os.environ.get("P535_DT_THREADS", "8"), "-d", "pipe",
                 "--conf", "plugins/imageio/format/png/bpp=16", "--conf", "plugins/imageio/format/tiff/bpp=16"]
    else:
        args = [GC, "export", "--cpu", "--on-exists", "overwrite"]
        if not cropped:
            args.append("--no-sidecars")
        if edit:
            preset = REVIEW / "presets" / (stem + ".gcp")
            preset.write_text(json.dumps(dict(name=stem, sections=[section], edit=edit)),
                              encoding="utf8")
            args += ["--preset", preset]
        if scaled:
            args += ["--long-edge", "1500"]
        args += [src, output]
    # darktable's export storage parses backslashes as escapes.
    if engine == "dt":
        args = [arg.as_posix() if isinstance(arg, Path) else arg for arg in args]
    run(args, stem, render)
    if render != output and render.exists():
        subprocess.run(["C:/msys64/ucrt64/bin/gm.exe", "convert", render, output],
                       check=True, timeout=120, creationflags=subprocess.CREATE_NO_WINDOW)

def vignette(photo, src, cropped=False):
    # Equal corner gain at full weight; DT's linear and GC's smoothstep ramps differ.
    # DT auto ratio's diagonal is sqrt(2); GreyCard uses radius 1 at the corner.
    for level, amount in zip(LEVELS, (0.45, 1.0, 1.8)):
        ops = [("vignette", 4, packed("6fiffii", 70.71068, 70.71068,
                                      2**(-amount) - 1, 0, 0, 0, 1, 1, 1, 0, 1))]
        vg = dict(amount=-amount, midpoint=0.5, feather=0.5, roundness=0, place="display")
        develop("dt", photo, level, src, ops=ops, cropped=cropped)
        develop("gc", photo, level, src, edit=dict(vignette=vg), section="vignette", cropped=cropped)

def grain(photo, src, cropped=False):
    for scaled in ((False,) if cropped else (False, True)):
        for engine in ("dt", "gc"):
            develop(engine, photo, "base", src, scaled=scaled, cropped=cropped)
        for level, dt, gc in zip(LEVELS, (7, 16, 26), (0.25, 0.55, 0.90)):
            ops = [("grain", 2, packed("ifff", 2, 1600 / 213.2, dt, 100))]
            g = dict(amount=gc, size=0.5, roughness=0.5)
            develop("dt", photo, level, src, ops=ops, scaled=scaled, cropped=cropped)
            develop("gc", photo, level, src, edit=dict(grain=g), section="grain", scaled=scaled, cropped=cropped)

def glow(src):
    for engine in ("dt", "gc"):
        develop(engine, "glow", "base", src)
    for index, level in enumerate(LEVELS):
        for style, dt_op, params, gc in (
            ("bloom", "bloom", (20, 90, 40),
             dict(amount=(0.2, 0.45, 0.8)[index], radius=0.008, threshold=-1.5)),
            ("diffusion", "soften", (75, 100, 0.33, (6, 14, 25)[index]),
             dict(amount=(0.12, 0.25, 0.45)[index], radius=0.015)),
            ("halation", None, (),
             dict(amount=(0.2, 0.45, 0.8)[index], radius=0.005, threshold=-1.5, hue=39)),
        ):
            case = f"glow-{style}"
            if dt_op:
                opacity = (12, 25, 42)[index] if style == "bloom" else None
                develop("dt", case, level, src,
                        ops=[(dt_op, 1, packed("f"*len(params), *params))], opacity=opacity)
            develop("gc", case, level, src, edit=dict(effects={style: gc}), section=style)

def main():
    for folder in ("frames", "logs", "presets", "input"):
        (REVIEW / folder).mkdir(exist_ok=True)
    entries = json.loads((REVIEW / "scout" / "index.json").read_text())
    inputs = {"center": 70, "landscape": 83, "grain-chart": 76, "glow": 51}
    hashes = {}
    copies = {}
    for case, index in inputs.items():
        source = Path(entries[index]["path"])
        copy = REVIEW / "input" / source.name
        hashes[case] = {"path": str(source), "before": sha(source)}
        if not copy.exists():
            shutil.copyfile(source, copy)
        assert sha(copy) == hashes[case]["before"]
        copies[case] = copy
    try:
        mode = os.environ.get("P535_MODE", "all")
        if mode == "crop":
            for photo in ("landscape", "grain-chart"):
                copy = copies[photo]
                crop_dir = REVIEW / "input" / "crop"
                crop_dir.mkdir(exist_ok=True)
                src = crop_dir / copy.name
                if not src.exists():
                    shutil.copyfile(copy, src)
                x, y, right, bottom = CROP
                crop = dict(x=x, y=y, w=right-x, h=bottom-y)
                sidecar = src.with_name(src.name + ".gcd")
                sidecar.write_text(json.dumps(dict(current=dict(geometry=dict(crop=crop)))),
                                   encoding="utf8")
                if photo == "landscape":
                    case = "vignette-landscape-crop"
                    for engine in ("dt", "gc"):
                        develop(engine, case, "base", src, cropped=True)
                    vignette(case, src, cropped=True)
                else:
                    grain("grain-chart-crop", src, cropped=True)
        elif mode == "glow":
            glow(copies["glow"])
        elif mode == "grain":
            grain("grain-chart", copies["grain-chart"])
        elif mode == "all":
            for photo in ("center", "landscape"):
                for engine in ("dt", "gc"):
                    develop(engine, "vignette-" + photo, "base", copies[photo])
                vignette("vignette-" + photo, copies[photo])
            glow(copies["glow"])
            grain("grain-chart", copies["grain-chart"])
        else:
            raise ValueError(mode)
    finally:
        for row in hashes.values():
            row["after"] = sha(Path(row["path"]))
        (REVIEW / "original-sha256.json").write_text(json.dumps(hashes, indent=2), encoding="utf8")
        assert all(row["before"] == row["after"] for row in hashes.values())

if __name__ == "__main__":
    main()
