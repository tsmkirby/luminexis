"""Headless real-photo CA screening and render capture for P5-36."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import time

from make_xmp import make_xmp


ROOT = Path("D:/Dev-temp/luminexis/P5-36")
REVIEW = ROOT / "review"
SCRATCH = ROOT / "target"
TOOLS = Path("C:/msys64/ucrt64/bin")
SHARED = Path("C:/Dev/LUMINEXIS/spikes")
DT = SHARED / "s4_dt_build/install/bin/darktable-cli.exe"
GC = SHARED / "s5_greycard/target/release/greycard.exe"
CORPORA = [Path("C:/Dev/LUMINEXIS_data/corpus"), Path("bench/work/corpus").resolve()]
RAW_EXTENSIONS = set("3fr arw cr2 cr3 crw dcr dng erf iiq kdc mos mrw nef nrw orf pef raf rw2 rwl srf sr2 srw sti x3f".split())
ENV = dict(os.environ, PATH=f"{DT.parent};{TOOLS};{os.environ['PATH']}",
           OMP_NUM_THREADS="8", GTK_CSD="0")


def run(command, **kwargs):
    command = [arg.as_posix() if isinstance(arg, Path) else arg for arg in command]
    if "input" not in kwargs:
        kwargs.setdefault("stdin", subprocess.DEVNULL)
    return subprocess.run(command, cwd=ROOT, env=ENV,
                          timeout=600, creationflags=0x08000000, **kwargs)


def digest(path):
    if path.is_file():
        with path.open("rb") as stream:
            return hashlib.file_digest(stream, "sha256").hexdigest()
    return None


def capture(source, command, output, log, manifest):
    watched = [source, Path(f"{source}.xmp"), source.with_suffix(".xmp")]
    before = [digest(path) for path in watched]
    start = time.perf_counter()
    try:
        with log.open("wb") as stream:
            status = run(command, stdout=stream, stderr=subprocess.STDOUT).returncode
    except subprocess.TimeoutExpired:
        status = "killed after 600 seconds"
    finally:
        seconds = time.perf_counter() - start
        after = [digest(path) for path in watched]
    row = dict(source=str(source), output=str(output), log=str(log), status=status,
               seconds=round(seconds, 4), before=before, after=after,
               ok=status == 0 and output.is_file() and output.stat().st_size > 0,
               command=[arg.as_posix() if isinstance(arg, Path) else arg for arg in command])
    with manifest.open("a", encoding="utf-8") as stream:
        stream.write(json.dumps(row) + "\n")
    if before != after or before[0] is None:
        raise RuntimeError(f"Source or adjacent sidecar changed: {source}")
    print(f"{output.name}: {status} ({seconds:.3f} s), output={row['ok']}", flush=True)


def screen():
    folder = SCRATCH / "screen"
    folder.mkdir(parents=True, exist_ok=True)
    sources = sorted(path for corpus in CORPORA for path in corpus.rglob("*")
                     if path.is_file() and path.suffix.lower()[1:] in RAW_EXTENSIONS)
    manifest = REVIEW / "screen.jsonl"
    manifest.write_text("", encoding="utf-8")
    for index, source in enumerate(sources, 1):
        preview = folder / f"{index:03}.ppm"
        command = [TOOLS / "dcraw_emu.exe", "-h", "-w", "-Z", preview, source]
        capture(source, command, preview, folder / f"{index:03}.log", manifest)
        if preview.is_file():
            run([TOOLS / "gm.exe", "convert", preview, "-resize", "220x140",
                 folder / f"{index:03}.jpg"], check=True)
            preview.unlink()
    previews = sorted(folder.glob("*.jpg"))
    for first in range(0, len(previews), 36):
        run([TOOLS / "gm.exe", "montage", "-font", "Arial", "-pointsize", "14",
             "-label", "%f", *previews[first:first + 36], "-tile", "6x",
             "-geometry", "+3+3", REVIEW / f"screen-{first // 36 + 1}.jpg"], check=True)


def render(source, label, interactions, x100t_tca, x100t_greycard_lens, threads):
    folder = REVIEW / label
    folder.mkdir(exist_ok=True)
    xmp = ROOT / "xmp"
    xmp.mkdir(exist_ok=True)
    private = SCRATCH / label
    for name in ["config", "cache"]:
        (private / name).mkdir(parents=True, exist_ok=True)
    raw = ("cacorrect", 2, struct.pack("<2i", 0, 2).hex())
    raw_guarded = ("cacorrect", 2, struct.pack("<2i", 1, 2).hex())
    rgb = ("cacorrectrgb", 1, struct.pack("<iffii", 1, 5, 0.5, 0, 0).hex())
    rgb_max = ("cacorrectrgb", 1, struct.pack("<iffii", 1, 5, 4, 0, 0).hex())
    histories = {"baseline": [], "raw": [raw], "rgb": [rgb], "both": [raw, rgb]}
    if interactions:
        histories.update({"raw-guarded": [raw_guarded], "rgb-max": [rgb_max]})
    if x100t_tca:
        # lens.cc v10, Lensfun with only TCA and the fixed 23 mm profile.
        params = struct.pack("<iiifffffi128s128siff5fifi5f", 1, 1, 0, 1, 1.523, 23,
                             5.6, 1000, 1, b"X100T", b"fixed lens",
                             0, 1, 1, 1, 1, 1, 1, 1, 0, 1, 1, 0, 0.5, 0.5, 0, 0)
        assert len(params) == 356
        tca = ("lens", 10, params.hex())
        histories = {"lens-tca": [tca], "lens-tca-rgb": [tca, rgb]}
    if x100t_greycard_lens:
        histories = {}
    manifest = folder / "renders.jsonl"
    for mode, history in histories.items():
        sidecar = xmp / f"{label}-{mode}.xmp"
        make_xmp(sidecar, history)
        output = folder / f"dt-{mode}.png"
        if output.exists():
            raise FileExistsError(output)
        command = [DT, source, sidecar, output, "--hq", "true", "--icc-type", "SRGB",
                   "--apply-custom-presets", "false", "--core", "--disable-opencl",
                   "--configdir", private / "config", "--cachedir", private / "cache",
                   "--library", ":memory:", "--conf", "write_sidecar_files=never",
                   "--conf", "plugins/imageio/format/png/bpp=8",
                   "-d", "perf", "-d", "pipe", "--threads", str(threads)]
        capture(source, command, output, output.with_suffix(".log"), manifest)
    if x100t_tca or threads != 8:
        return
    modes = {"baseline": ["--no-ca"], "raw": []}
    if interactions:
        modes.update({"lens": ["--no-ca", "--lens"], "raw-lens": ["--lens"],
                      "defringe": ["--no-ca", "--defringe"], "raw-defringe": ["--defringe"]})
    if x100t_greycard_lens:
        cache = private / "gc-cache"
        lens_dir = cache / "greycard/lensfun/version_2"
        lens_dir.mkdir(parents=True, exist_ok=True)
        profile = DT.parent.parent / "share/lensfun/version_1/compact-fujifilm.xml"
        shutil.copyfile(profile, lens_dir / profile.name)
        ENV["XDG_CACHE_HOME"] = cache.as_posix()
        lens = ["--lens-pick", "X100 & compatibles (Standard)", "--lens-scale", "1"]
        modes = {"lens": ["--no-ca", *lens], "raw-lens": lens}
    for mode, options in modes.items():
        output = folder / f"gc-{mode}.png"
        if output.exists():
            raise FileExistsError(output)
        command = [GC, "develop", source, "--preview", output, "-vv", *options]
        capture(source, command, output, output.with_suffix(".log"), manifest)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--render", nargs=2, metavar=("SOURCE", "LABEL"))
    parser.add_argument("--interactions", action="store_true")
    parser.add_argument("--x100t-tca", action="store_true", help="Add Lensfun TCA-only variants to the X100T run")
    parser.add_argument("--x100t-greycard-lens", action="store_true",
                        help="Compare GreyCard raw CA with the shipped fixed-lens profile enabled")
    parser.add_argument("--threads", type=int, choices=(1, 8), default=8)
    args = parser.parse_args()
    REVIEW.mkdir(parents=True, exist_ok=True)
    if args.render:
        source, label = args.render
        render(Path(source).resolve(strict=True), label, args.interactions, args.x100t_tca,
               args.x100t_greycard_lens, args.threads)
    else:
        screen()


if __name__ == "__main__":
    main()
