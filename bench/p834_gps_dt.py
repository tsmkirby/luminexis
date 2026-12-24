"""P8-34: export a geotagged photo with darktable in three metadata modes."""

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
    out = {}
    for source in (Path(s) for s in args.source):
        before = digest(source)
        for label, flags in [("all", "3003f"), ("no-geotag", str(0x3003f & ~4)),
                             ("none", "0")]:
            reference = args.scratch / "dt" / label / f"{source.stem}.jpg"
            reference.parent.mkdir(parents=True, exist_ok=True)
            command = [str(args.darktable), source.as_posix(), xmp.as_posix(),
                       reference.as_posix(), "--hq", "true", "--icc-type", "LIN_REC2020",
                       "--icc-intent", "RELATIVE_COLORIMETRIC",
                       "--apply-custom-presets", "true", "--core",
                       "--configdir", (args.scratch / "dtcfg").as_posix(),
                       "--cachedir", (args.scratch / "dtcache").as_posix(),
                       "--library", ":memory:", "--disable-opencl"]
            for setting in [f"plugins/lighttable/export/metadata_flags={flags}",
                            "metadata/resolution=300", "write_sidecar_files=never",
                            "plugins/imageio/format/jpeg/quality=95",
                            "plugins/imageio/format/jpeg/subsample=1"]:
                command += ["--conf", setting]
            log = args.scratch / "logs" / f"{source.stem}-{label}.txt"
            log.parent.mkdir(parents=True, exist_ok=True)
            with log.open("wb") as stream:
                subprocess.run(command, env=env, stdin=subprocess.DEVNULL, stdout=stream,
                               stderr=subprocess.STDOUT, creationflags=CREATE_NO_WINDOW,
                               check=False)
            tags = dump(reference)["tags"] if reference.is_file() else {}
            out[f"{source.stem}/{label}"] = {
                key: value for key, value in tags.items()
                if key.startswith("GPS") or key in ("IFD0:34853", "IFD0:270")
            }
        assert digest(source) == before
    (args.scratch / "gps-dt.json").write_text(json.dumps(out, indent=1), encoding="utf-8")
    print(json.dumps(out, indent=1))


if __name__ == "__main__":
    main()
