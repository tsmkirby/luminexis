"""Check the P5-04 app's sampled display pixels with the ChromaScope oracle."""
import argparse
from pathlib import Path
import sys

sys.dont_write_bytecode = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("captures", type=Path)
    parser.add_argument("--oracle-root", type=Path, default=Path(r"C:\Dev\ChromaScope"))
    args = parser.parse_args()
    sys.path.insert(0, str(args.oracle_root))
    import numpy as np
    from chromascope import color
    from chromascope.analysis.color import CHROMATIC_C
    from chromascope.color.wheel import ang_diff, oklab_to_wheel

    files = sorted(args.captures.glob("*.cloud"))
    if len(files) < 5:
        raise SystemExit("expected three corpus captures, the grey ramp and colour patches")
    passed = True
    for capture in files:
        rgb = np.fromfile(capture.with_suffix(".rgb"), dtype=np.uint8).reshape(-1, 3)
        xyz = color.srgb_decode(rgb.astype(np.float32) / 255) @ color.SRGB_TO_XYZ.T.astype(np.float32)
        _, chroma, hue = color.lab_to_lch(color.xyz_to_oklab(xyz))
        mask = chroma >= CHROMATIC_C
        want = np.flatnonzero(mask)
        got = (np.loadtxt(capture, delimiter=",", ndmin=2)
               if capture.stat().st_size else np.empty((0, 3)))
        indices = got[:, 0].astype(int)
        shared, i, j = np.intersect1d(indices, want, return_indices=True)
        angle = np.abs(ang_diff(got[i, 1], oklab_to_wheel(hue[want[j]])))
        radial = np.abs(got[i, 2] - chroma[shared])
        unmatched = len(indices) + len(want) - 2 * len(shared)
        errors = int((angle > 1e-5).sum())
        max_radial = radial.max(initial=0.0)
        print(f"{capture.stem}: {len(want)} chromatic, {unmatched} unmatched, "
              f"{errors} hue misses, max {angle.max(initial=0.0):.9g}°, "
              f"max chroma error {max_radial:.9g}")
        passed &= unmatched == 0 and errors == 0 and max_radial <= 1e-6
    return 0 if passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
