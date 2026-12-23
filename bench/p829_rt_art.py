"""P8-29 render driver: RawTherapee 5.13 and ART 1.26.12, four scenes, both signs.

Everything is offscreen: `rawtherapee-cli` and `ART-cli`, no windows, no GUI. Both are the official
portable Windows builds, unpacked under this task's folder (never installed). Settings and caches
are redirected with RT_SETTINGS/RT_CACHE and ART_SETTINGS/ART_CACHE so nothing is written to the
owner's profile.

The inputs are the four P8-16 darktable baseline TIFFs, the same files GreyCard's colour maths and
the two OKLCh designs were applied to. Both engines pass a 16-bit TIFF through almost unchanged
(RawTherapee: max abs 3.05e-4, mean dE2000 0.006; ART: max abs 3.2e-4), so this isolates the
vibrance/saturation operator from the rest of each pipeline and keeps all candidates starting from
one identical picture.

    python bench/p829_rt_art.py identity     # the pass-through check for both engines
    python bench/p829_rt_art.py render       # every candidate, both signs
"""
import hashlib
import json
import os
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path("D:/Dev-temp/luminexis/P8-29")
P816 = Path("D:/Dev-temp/luminexis/P8-16")
FRAMES = ROOT / "review" / "frames"
PROFILES = ROOT / "profiles"
LOGS = ROOT / "review" / "logs"
REVIEW = ROOT / "review"

RT = ROOT / "rt/RawTherapee_5.13_win64_x86_64_release/rawtherapee-cli.exe"
ART = ROOT / "art/ART_1.26.12_Win64_portable/ART-cli.exe"
RT_VERSION = "5.13"
ART_VERSION = "1.26.12"

ENV = dict(os.environ,
           RT_SETTINGS=str(ROOT / "cfg/rt"), RT_CACHE=str(ROOT / "cache/rt"),
           ART_SETTINGS=str(ROOT / "cfg/art"), ART_CACHE=str(ROOT / "cache/art"),
           OMP_NUM_THREADS="8", GTK_CSD="0")

# --------------------------------------------------------------------------------------------- candidates
#
# `plus` / `minus` are the nominal +60 and -60 on LUMINEXIS's -100..100 scale, expressed in each
# engine's own units. RawTherapee's Vibrance tool and Exposure saturation and ART's
# Saturation/Vibrance tool all use -100..100 directly, so 60 is 60.
CANDIDATES = [
    dict(id="rt-vibrance", engine="rt", control="vibrance",
         label="RawTherapee Vibrance (pastel=saturated=+60, protect skin tones on)",
         plus=60, minus=-60, symmetric=True,
         cite="ipvibrance.cc:97-131 (thresholds), :228-231 (SkinSat), :482-556 (chroma law), "
              ":600-652 (gamut + Munsell)"),
    dict(id="rt-vibrance-noskin", engine="rt", control="vibrance",
         label="RawTherapee Vibrance, protect skin tones off",
         plus=60, minus=-60, symmetric=True,
         cite="ipvibrance.cc:228-231 (the protectskins branch this disables)"),
    dict(id="rt-vibrance-pastel", engine="rt", control="vibrance",
         label="RawTherapee Vibrance, pastels +60 only (saturated 0, sliders unlinked)",
         plus=60, minus=-60, symmetric=True,
         cite="ipvibrance.cc:97-131 (two-slider threshold), rtgui/tools/vibrance.cc:133-141 "
              "(PastSatTog off)"),
    dict(id="rt-saturation", engine="rt", control="saturation",
         label="RawTherapee Exposure-tab Saturation",
         plus=60, minus=-60, symmetric=True,
         cite="improcfun.cc:2729-2742 (HSV s curve), rtgui/tools/tonecurve.cc:157 (range -100..100)"),
    dict(id="rt-labchroma", engine="rt", control="saturation",
         label="RawTherapee Lab Chromaticity (Luminance Curve tab)",
         plus=60, minus=-60, symmetric=True,
         cite="improcfun.cc:4357-4358 (chromapro), :4660-4694 (skinned chroma scale)"),
    dict(id="art-vibrance", engine="art", control="vibrance",
         label="ART Saturation/Vibrance, Vibrance +60",
         plus=60, minus=-60, symmetric=True,
         cite="ipsaturation.cc:30-39 (apply_vibrance), :51 (the 1 - v/1000 exponent), :67-80"),
    dict(id="art-saturation", engine="art", control="saturation",
         label="ART Saturation/Vibrance, Saturation +60",
         plus=60, minus=-60, symmetric=True,
         cite="ipsaturation.cc:50 (1 + s/100), :77-79 (luminance-preserving scale)"),
    dict(id="art-cc-saturation", engine="art", control="saturation",
         label="ART Colour Correction, Saturation +60 (YUV mode)",
         plus=60, minus=-60, symmetric=True,
         cite="ipcolorcorrection.cc:334 (rs = 1 + inSaturation/100), :581-585 (u,v scale)"),
]

SCENES = ("portrait", "landscape", "muted", "saturated")


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def run(command, log, timeout=900):
    started = time.perf_counter()
    with log.open("wb") as stream:
        try:
            code = subprocess.run([str(a) for a in command], stdout=stream, stderr=subprocess.STDOUT,
                                  stdin=subprocess.DEVNULL, env=ENV, timeout=timeout,
                                  creationflags=0x08000000).returncode
        except subprocess.TimeoutExpired:
            code = "timeout"
    return code, round(time.perf_counter() - started, 3)


def record(row):
    with (REVIEW / "renders.jsonl").open("a", encoding="utf8") as stream:
        stream.write(json.dumps(row) + "\n")


# ----------------------------------------------------------------------------------------------- profiles
def rt_profile(candidate, sign):
    amount = candidate["plus"] if sign > 0 else candidate["minus"]
    if candidate["id"].startswith("rt-vibrance"):
        skins = "false" if candidate["id"].endswith("noskin") else "true"
        if candidate["id"].endswith("pastel"):
            # Sliders unlinked: the pastel half of the threshold carries the whole amount and the
            # saturated half stays at zero, which is the control's own "pastel tones" intent.
            return ("[Version]\nAppVersion=%s\nVersion=353\n\n[Vibrance]\nEnabled=true\n"
                    "Pastels=%d\nSaturated=0\nPSThreshold=0;75;\nProtectSkins=%s\n"
                    "AvoidColorShift=true\nPastSatTog=false\nSkinTonesCurve=0;\n"
                    % (RT_VERSION, amount, skins))
        return ("[Version]\nAppVersion=%s\nVersion=353\n\n[Vibrance]\nEnabled=true\n"
                "Pastels=%d\nSaturated=%d\nPSThreshold=0;75;\nProtectSkins=%s\n"
                "AvoidColorShift=true\nPastSatTog=true\nSkinTonesCurve=0;\n"
                % (RT_VERSION, amount, amount, skins))
    if candidate["id"] == "rt-saturation":
        return ("[Version]\nAppVersion=%s\nVersion=353\n\n[Exposure]\nSaturation=%d\n"
                % (RT_VERSION, amount))
    if candidate["id"] == "rt-labchroma":
        # Lab chroma lives in the Luminance Curve tab; `Enabled` must be true for the tool to run.
        return ("[Version]\nAppVersion=%s\nVersion=353\n\n[Luminance Curve]\nEnabled=true\n"
                "Chromaticity=%d\n" % (RT_VERSION, amount))
    raise ValueError(candidate["id"])


def art_profile(candidate, sign):
    amount = candidate["plus"] if sign > 0 else candidate["minus"]
    head = "[Version]\nAppVersion=%s\nVersion=1047\n\n" % ART_VERSION
    if candidate["id"] == "art-vibrance":
        return head + "[Saturation]\nEnabled=true\nSaturation=0\nVibrance=%d\n" % amount
    if candidate["id"] == "art-saturation":
        return head + "[Saturation]\nEnabled=true\nSaturation=%d\nVibrance=0\n" % amount
    if candidate["id"] == "art-cc-saturation":
        return head + "[ColorCorrection]\nEnabled=true\nMode_1=YUV\nInSaturation_1=%d\n" % amount
    raise ValueError(candidate["id"])


def profile_path(candidate, sign):
    return PROFILES / f"{candidate['id']}-{'plus' if sign > 0 else 'minus'}." \
                      f"{'pp3' if candidate['engine'] == 'rt' else 'arp'}"


# ---------------------------------------------------------------------------------------------- rendering
def render(stem, source, candidate, sign):
    output = FRAMES / f"{stem}.tif"
    if output.exists():
        return output
    path = profile_path(candidate, sign)
    path.write_text(rt_profile(candidate, sign) if candidate["engine"] == "rt"
                    else art_profile(candidate, sign), encoding="ascii")
    binary = RT if candidate["engine"] == "rt" else ART
    code, seconds = run([binary, "-o", output, "-p", path, "-t", "-b16", "-Y", "-c", source],
                        LOGS / f"{stem}.log")
    record(dict(stem=stem, engine=candidate["engine"], candidate=candidate["id"],
                sign=sign, code=code, seconds=seconds, exists=output.is_file()))
    if not output.is_file():
        raise RuntimeError(f"{stem}: {candidate['engine']} wrote nothing (rc={code})")
    return output


def baseline(scene):
    return P816 / "review" / "frames" / f"{scene}-baseline.tif"


def do_render():
    for folder in (FRAMES, PROFILES, LOGS):
        folder.mkdir(parents=True, exist_ok=True)
    for scene in SCENES:
        source = baseline(scene)
        for candidate in CANDIDATES:
            for sign, tag in ((1, "plus"), (-1, "minus")):
                stem = f"{scene}-{candidate['id']}-{tag}"
                started = time.perf_counter()
                render(stem, source, candidate, sign)
                print(f"{stem:40} {time.perf_counter() - started:6.2f}s", flush=True)


def do_identity():
    """The pass-through check: what each engine does to the baseline with no operator enabled."""
    empty = {"rt": "[Version]\nAppVersion=%s\nVersion=353\n" % RT_VERSION,
             "art": "[Version]\nAppVersion=%s\nVersion=1047\n" % ART_VERSION}
    for folder in (FRAMES, PROFILES, LOGS):
        folder.mkdir(parents=True, exist_ok=True)
    for engine, binary in (("rt", RT), ("art", ART)):
        path = PROFILES / f"identity.{'pp3' if engine == 'rt' else 'arp'}"
        path.write_text(empty[engine], encoding="ascii")
        for scene in SCENES:
            source = baseline(scene)
            stem = f"{scene}-{engine}-identity"
            code, seconds = run([binary, "-o", FRAMES / f"{stem}.tif", "-p", path,
                                 "-t", "-b16", "-Y", "-c", source], LOGS / f"{stem}.log")
            record(dict(stem=stem, engine=engine, candidate="identity", sign=0,
                        code=code, seconds=seconds, exists=(FRAMES / f"{stem}.tif").is_file()))
            print(f"{stem:40} {seconds:6.2f}s rc={code}", flush=True)


def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else "render"
    {"render": do_render, "identity": do_identity}[mode]()


if __name__ == "__main__":
    main()
