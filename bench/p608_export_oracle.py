"""Capture darktable 5.6.2 exports for the local RAW corpus and three metadata policies."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

from make_xmp import make_xmp, sharpen_params


FORMATS = {
    "jpeg": ("jpg", ["jpeg/quality=95", "jpeg/subsample=1"]),
    "tiff8": ("tif", ["tiff/bpp=8", "tiff/compress=0", "tiff/shortfile=FALSE"]),
    "tiff16": ("tif", ["tiff/bpp=16", "tiff/compress=0", "tiff/pixelformat=FALSE", "tiff/shortfile=FALSE"]),
    "tiff32": ("tif", ["tiff/bpp=32", "tiff/compress=0", "tiff/shortfile=FALSE"]),
    "png8": ("png", ["png/bpp=8"]),
    "png16": ("png", ["png/bpp=16"]),
}
MODES = {"all": "3003f", "some": "0", "none": "0"}
RAW = set("3fr arw cr2 cr3 crw dcr dng erf iiq kdc mos mrw nef nrw orf pef raf rw2 rwl srw sti".split())
CREATE_NO_WINDOW = 0x08000000


def digest(path):
    if path.is_file():
        with path.open("rb") as stream:
            return hashlib.file_digest(stream, "sha256").hexdigest()
    return None


def conf(entries):
    return [part for entry in entries for part in ("--conf", entry)]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("darktable_cli", type=Path)
    parser.add_argument("--opencl", action="store_true")
    parser.add_argument("--source", help="Capture just this corpus filename")
    parser.add_argument("--format", choices=FORMATS, help="Capture just this format")
    parser.add_argument("--mode", choices=MODES, help="Capture just this metadata mode")
    parser.add_argument("--custom-icc", type=Path, help="Use a custom RGB ICC profile")
    parser.add_argument("--label", help="Write a separate labeled capture")
    args = parser.parse_args()
    cli = args.darktable_cli.resolve()
    repo = Path(__file__).resolve().parent.parent
    root = repo / "bench/work/export-oracle-p608"
    capture = "opencl" if args.opencl else "cpu"
    if args.custom_icc:
        capture += "-custom"
    if args.label:
        if not args.label.isascii() or not args.label.isalnum():
            parser.error("--label must contain only ASCII letters or digits")
        capture += f"-{args.label}"
    scratch = repo / "target/p608/oracle-cli" / capture
    output_root = root / scratch.name
    corpus = repo / "bench/work/corpus"
    sources = sorted(p for p in corpus.rglob("*") if p.is_file() and p.suffix.lower()[1:] in RAW)
    if args.source:
        sources = [path for path in sources if path.name == args.source]
    if not sources:
        raise SystemExit(f"No RAW files in {corpus}")
    env = dict(os.environ, OMP_NUM_THREADS="8", GTK_CSD="0")
    env["PATH"] = f"{cli.parent};{env['PATH']}"
    for folder in [scratch / "config", scratch / "cache", root / "xmp", output_root / "logs"]:
        folder.mkdir(parents=True, exist_ok=True)
    profile = ["--icc-type", "LIN_REC2020"]
    if args.custom_icc:
        source_profile = args.custom_icc.resolve(strict=True)
        output_profiles = scratch / "config/color/out"
        output_profiles.mkdir(parents=True, exist_ok=True)
        custom = output_profiles / source_profile.name
        custom.write_bytes(source_profile.read_bytes())
        profile = ["--icc-type", "FILE", "--icc-file", custom.as_posix()]

    failures = 0
    with (output_root / "manifest.jsonl").open("a", encoding="utf-8") as manifest:
        for source in sources:
            name = source.name
            xmp = root / "xmp" / f"{name}.xmp"
            make_xmp(xmp, [("sharpen", 1, sharpen_params(1.0, 0.35, 0.5))])
            watched = [source, Path(f"{source}.xmp"), source.with_suffix(".xmp")]
            for mode, flags in MODES.items():
                if args.mode and args.mode != mode:
                    continue
                settings = [f"plugins/lighttable/export/metadata_flags={flags}"]
                if mode == "some":
                    settings.extend(
                        f"plugins/lighttable/export/metadata_formula{i}={tag};$({tag})"
                        for i, tag in enumerate(("Xmp.dc.creator", "Xmp.dc.publisher", "Xmp.dc.rights"))
                    )
                for label, (ext, options) in FORMATS.items():
                    if args.format and args.format != label:
                        continue
                    output = output_root / mode / label / f"{name}.{ext}"
                    output.parent.mkdir(parents=True, exist_ok=True)
                    if output.exists():
                        continue
                    command = [cli.as_posix(), source.as_posix(), xmp.as_posix(), output.as_posix(),
                               "--hq", "true", *profile, "--icc-intent", "RELATIVE_COLORIMETRIC",
                               "--apply-custom-presets", "true", "--core", "--configdir", (scratch / "config").as_posix(),
                               "--cachedir", (scratch / "cache").as_posix(), "--library", ":memory:", "-d", "perf",
                               *([] if args.opencl else ["--disable-opencl"]),
                               *conf(["write_sidecar_files=never", "metadata/resolution=300",
                                      f"opencl={'TRUE' if args.opencl else 'FALSE'}", *settings,
                                      *(f"plugins/imageio/format/{option}" for option in options)])]
                    before = [digest(path) for path in watched]
                    start = time.perf_counter()
                    log = output_root / "logs" / f"{name}-{mode}-{label}.txt"
                    try:
                        with log.open("wb") as stream:
                            result = subprocess.run(command, cwd=scratch, env=env, stdin=subprocess.DEVNULL,
                                                    stdout=stream, stderr=subprocess.STDOUT, timeout=600,
                                                    creationflags=CREATE_NO_WINDOW)
                        status = result.returncode
                    except subprocess.TimeoutExpired:
                        status = "killed after 600 seconds"
                    finally:
                        after = [digest(path) for path in watched]
                        if before != after:
                            raise RuntimeError(f"Source or adjacent sidecar changed: {source}")
                    seconds = time.perf_counter() - start
                    ok = status == 0 and output.is_file() and output.stat().st_size > 0
                    failures += not ok
                    if not ok and output.exists():
                        output.rename(log.with_suffix(".partial"))
                    row = dict(source=name, sha256=before[0], mode=mode, format=label,
                               output=output.relative_to(root).as_posix(), ok=ok, status=status, seconds=seconds)
                    manifest.write(json.dumps(row) + "\n")
                    manifest.flush()
                    print(f"{name} {mode} {label}: {status} ({seconds:.3f}s)", flush=True)
    if failures:
        raise SystemExit(f"{failures} darktable exports failed")


if __name__ == "__main__":
    main()
