"""P8-34: what darktable writes for sources whose EXIF would overflow a JPEG APP1."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

REPO = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(REPO / "bench"))

from make_xmp import make_xmp, sharpen_params  # noqa: E402
from p834_export_tags import dump  # noqa: E402

CREATE_NO_WINDOW = 0x08000000


def digest(path):
    path = Path(path)
    if path.is_file():
        with path.open("rb") as stream:
            return hashlib.file_digest(stream, "sha256").hexdigest()
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--darktable", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--source", action="append", required=True)
    args = parser.parse_args()
    args.scratch.mkdir(parents=True, exist_ok=True)
    xmp = args.scratch / "edit.xmp"
    make_xmp(xmp, [("sharpen", 1, sharpen_params(1.0, 0.35, 0.5))])
    env = dict(os.environ, OMP_NUM_THREADS="8", GTK_CSD="0", QT_QPA_PLATFORM="offscreen")
    env["PATH"] = f"{args.darktable.parent};{env['PATH']}"
    report = {}
    for source in (Path(s) for s in args.source):
        before = digest(source)
        output = args.scratch / "dt" / f"{source.stem}.jpg"
        output.parent.mkdir(parents=True, exist_ok=True)
        command = [str(args.darktable), source.as_posix(), xmp.as_posix(), output.as_posix(),
                   "--hq", "true", "--icc-type", "LIN_REC2020",
                   "--icc-intent", "RELATIVE_COLORIMETRIC", "--apply-custom-presets", "true",
                   "--core", "--configdir", (args.scratch / "dtcfg").as_posix(),
                   "--cachedir", (args.scratch / "dtcache").as_posix(),
                   "--library", ":memory:", "--disable-opencl"]
        for setting in ["plugins/lighttable/export/metadata_flags=3003f",
                        "metadata/resolution=300",
                        "write_sidecar_files=never",
                        "plugins/imageio/format/jpeg/quality=95",
                        "plugins/imageio/format/jpeg/subsample=1"]:
            command += ["--conf", setting]
        log = args.scratch / "logs" / f"{source.stem}.txt"
        log.parent.mkdir(parents=True, exist_ok=True)
        with log.open("wb") as stream:
            code = subprocess.run(command, env=env, stdin=subprocess.DEVNULL, stdout=stream,
                                  stderr=subprocess.STDOUT, creationflags=CREATE_NO_WINDOW,
                                  check=False).returncode
        row = {"code": code, "output": None}
        if output.is_file():
            tags = dump(output)["tags"]
            note = tags.get("Photo:37500")
            row.update({"bytes": output.stat().st_size,
                        "maker_note": note[1] if note else None,
                        "tag_count": len(tags),
                        "app1_markers": sum(1 for m in dump(output)["markers"] if m == "E1:Exif")})
        report[source.name] = row
        print(source.name, row, flush=True)
        assert digest(source) == before
    (args.scratch / "overflow.json").write_text(json.dumps(report, indent=1), encoding="utf-8")


if __name__ == "__main__":
    main()
