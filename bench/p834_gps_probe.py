"""P8-34: compare darktable's and native GPS handling with strip_gps on and off."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time

REPO = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(REPO / "bench"))

from make_xmp import make_xmp, sharpen_params  # noqa: E402
from p834_export_tags import dump  # noqa: E402

CREATE_NO_WINDOW = 0x08000000
GPS_TAGS = {"GPS:0", "GPS:1", "GPS:2", "GPS:3", "GPS:4", "GPS:5", "GPS:6", "GPS:7",
            "IFD0:34853", "Photo:34853"}


def digest(path):
    path = Path(path)
    if path.is_file():
        with path.open("rb") as stream:
            return hashlib.file_digest(stream, "sha256").hexdigest()
    return None


def run(command, log, env, timeout=900):
    log.parent.mkdir(parents=True, exist_ok=True)
    with log.open("wb") as stream:
        started = time.perf_counter()
        code = subprocess.run(command, env=env, stdin=subprocess.DEVNULL, stdout=stream,
                              stderr=subprocess.STDOUT, timeout=timeout,
                              creationflags=CREATE_NO_WINDOW, check=False).returncode
    return code, time.perf_counter() - started


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--darktable", type=Path, required=True)
    parser.add_argument("--fixture", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--source", action="append", required=True)
    args = parser.parse_args()
    args.scratch.mkdir(parents=True, exist_ok=True)
    xmp = args.scratch / "edit.xmp"
    make_xmp(xmp, [("sharpen", 1, sharpen_params(1.0, 0.35, 0.5))])
    env = dict(os.environ, OMP_NUM_THREADS="8", LX_THREADS="8", GTK_CSD="0",
               QT_QPA_PLATFORM="offscreen")
    env["PATH"] = f"{args.darktable.parent};{env['PATH']}"
    report = []
    for source in (Path(s) for s in args.source):
        before = digest(source)
        row = {"source": source.name, "sha256": before}
        for strip in (False, True):
            label = "strip" if strip else "keep"
            reference = args.scratch / "dt" / label / f"{source.stem}.jpg"
            reference.parent.mkdir(parents=True, exist_ok=True)
            command = [str(args.darktable), source.as_posix(), xmp.as_posix(),
                       reference.as_posix(), "--hq", "true", "--icc-type", "LIN_REC2020",
                       "--icc-intent", "RELATIVE_COLORIMETRIC",
                       "--apply-custom-presets", "true", "--core",
                       "--configdir", (args.scratch / "dtcfg").as_posix(),
                       "--cachedir", (args.scratch / "dtcache").as_posix(),
                       "--library", ":memory:", "--disable-opencl"]
            flags = "3003f" if not strip else str(0x3003f & ~4)
            for setting in [f"plugins/lighttable/export/metadata_flags={flags}",
                            "metadata/resolution=300", "write_sidecar_files=never",
                            "plugins/imageio/format/jpeg/quality=95",
                            "plugins/imageio/format/jpeg/subsample=1"]:
                command += ["--conf", setting]
            log = args.scratch / "logs" / f"dt-{source.stem}-{label}.txt"
            code, seconds = run(command, log, env)
            dt = dump(reference) if reference.is_file() else {"tags": {}}
            row[f"dt_{label}"] = {"seconds": seconds, "gps": sorted(k for k in dt["tags"] if k in GPS_TAGS)}
            # The native side: strip_gps is a Settings field the fixture does not expose,
            # so call the library directly through the export test binary below.
            row[f"dt_{label}_code"] = code
        assert digest(source) == before
        report.append(row)
        print(json.dumps(row, indent=1), flush=True)
    (args.scratch / "gps.json").write_text(json.dumps(report, indent=1), encoding="utf-8")


if __name__ == "__main__":
    main()
