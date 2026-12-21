"""Compare the native IIQ lifecycle trace against both shipped archives."""

import argparse
import difflib
import os
from pathlib import Path
import subprocess

from compare_corpus import UCRT, manifest_cases, sha256


def trace(executable, photo, workers, env):
    return subprocess.run(
        [str(executable.resolve()), str(photo.resolve()), str(workers)],
        env=env, capture_output=True, text=True, timeout=600, check=True,
    ).stdout.splitlines(keepends=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive_dir", type=Path)
    parser.add_argument("native", type=Path)
    parser.add_argument("fixtures", type=Path)
    args = parser.parse_args()
    env = os.environ | {"PATH": str(UCRT) + os.pathsep + os.environ["PATH"]}
    failed = False
    for _, photo, expected in manifest_cases(args.fixtures.parent, [args.fixtures.name]):
        if sha256(photo) != expected:
            raise ValueError(f"{photo}: manifest hash mismatch before decode")
        try:
            for workers in (1, 8):
                native = trace(args.native, photo, workers, env)
                for variant in ("raw", "raw_r"):
                    archive = trace(args.archive_dir / f"{variant}-lifecycle.exe", photo, workers, env)
                    if native != archive:
                        print("".join(difflib.unified_diff(archive, native, variant, "native")), end="")
                        failed = True
                    else:
                        print(f"{photo.name}: {variant}, {workers} workers, {len(native)} matching records")
        finally:
            if sha256(photo) != expected:
                raise ValueError(f"{photo}: manifest hash mismatch after decode")
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
