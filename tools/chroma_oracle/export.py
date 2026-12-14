"""Export the P3-09 differential cases from read-only inputs."""

import argparse
import colorsys
import hashlib
import json
from pathlib import Path
import sys

# Applies even when the exporter is invoked without python -B.
sys.dont_write_bytecode = True
REPO = Path(__file__).resolve().parents[2]
CRATE = REPO / "luminexis" / "crates" / "lx-chroma"
FIXTURES = CRATE / "tests" / "fixtures"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--oracle-root", type=Path, default=Path(r"C:\Dev\ChromaScope"))
    parser.add_argument(
        "--corpus-root", type=Path, default=Path(r"C:\Dev\LUMINEXIS_data\corpus")
    )
    args = parser.parse_args()
    sys.path.insert(0, str(args.oracle_root.resolve()))

    import numpy as np

    from chromascope import color
    from chromascope.advisor import rules
    from chromascope.analysis import color as metrics, hues, scopes
    from chromascope.color import wheel
    from chromascope.harmony import probe
    from chromascope.ingest.loader import load_image

    rec2020_to_xyz = color.rgb_to_xyz_matrix(
        np.array([[0.708, 0.292], [0.170, 0.797], [0.131, 0.046]]), color.D65
    )
    xyz_to_rec2020 = np.linalg.inv(rec2020_to_xyz)

    def write_json(name, value):
        (FIXTURES / name).write_text(
            json.dumps(value, separators=(",", ":"), allow_nan=False) + "\n", encoding="utf-8"
        )

    def finite_hue(h):
        return float(h) if np.isfinite(h) else None

    def image_case(name, rgb, source=None):
        xyz = np.ascontiguousarray(rgb @ rec2020_to_xyz.T.astype(np.float32))
        height, width, _ = xyz.shape
        lab = color.xyz_to_oklab(xyz)
        lstar = color.y_to_lstar(xyz[..., 1])
        flat_lab = lab.reshape(-1, 3)
        flat_xyz = xyz.reshape(-1, 3)
        m = metrics.compute(flat_lab, lstar.ravel(), flat_xyz)
        # The encoded input feeds RGB scopes only. Slice 1 compares the hue/chroma scopes.
        s = scopes.compute(color.xyz_to_display_srgb(xyz), lstar, lab)
        h = np.degrees(np.arctan2(flat_lab[:, 2], flat_lab[:, 1])) % 360.0
        c = np.hypot(flat_lab[:, 1], flat_lab[:, 2])
        selected = np.flatnonzero(c >= metrics.CHROMATIC_C)
        wh = wheel.oklab_to_wheel(h[selected])
        weights, _, _, _ = probe._lab_histogram(xyz, height * width)
        bands = ("shadows", "midtones", "highlights")
        data = {
            "name": name,
            "source": source,
            "width": width,
            "height": height,
            "rgb": rgb.reshape(-1, 3).tolist(),
            "xyz": flat_xyz.tolist(),
            "analysis": {
                "hue_hist": s["hue_hist"].tolist(),
                "chroma_hist": s["chroma_hist"].astype(int).tolist(),
                "wheel_hist": s["wheel_hist"].tolist(),
                "wheel_hist_count": s["wheel_hist_count"].astype(int).tolist(),
                "probe_weights": weights.tolist(),
                "cloud": [
                    {
                        "pixel_index": int(i), "wheel_hue": float(w),
                        "chroma": float(c[i]), "lightness": float(flat_lab[i, 0]),
                        "weight": float(c[i]),
                    }
                    for i, w in zip(selected, wh)
                ],
                "chroma_mean": m["chroma_mean"],
                "chroma_p50": m["chroma_p50"],
                "chroma_p90": m["chroma_p90"],
                "chromatic_fraction": m["chromatic_fraction"],
                "hue_mean_deg": finite_hue(m["hue_mean_deg"]),
                "hue_concentration": m["hue_concentration"],
                "hue_channels": [m["hue_channels"][ch] for ch in hues.CHANNELS],
                "tint": [
                    {key: m[f"tint_{band}_{key if key != 'fraction' else 'n'}"]
                     for key in ("a", "b", "chroma", "hue", "fraction")}
                    for band in bands
                ],
                "cast": {
                    "a": m["cast_a"], "b": m["cast_b"], "chroma": m["cast_strength"],
                    "hue": m["cast_hue_deg"], "fraction": m["neutral_fraction"],
                },
                "cast_by_band": [m["cast_by_band"][band] for band in bands],
                "out_of_srgb_fraction": m["out_of_srgb_fraction"],
            },
            "cast_direction": m["cast_direction"],
        }
        write_json(name + ".json", data)
        return name + ".json"

    def digest(path):
        with path.open("rb") as file:
            return hashlib.file_digest(file, "sha256").hexdigest()

    source_paths = [
        args.oracle_root / "tests" / "data" / "astronaut.png",
        args.corpus_root / "nikon" / "Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
        args.corpus_root / "nikon" / "Nikon_-_Z_6_2_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
    ]
    FIXTURES.mkdir(parents=True, exist_ok=True)

    # Offset grids plus all exact quarter-degree knots, seam and blue-envelope probes.
    w = np.r_[wheel._W, np.arange(-360.0, 721.0, 0.37), 359.875, 359.999, 360, 360.001]
    h = np.r_[np.arange(-360.0, 721.0, 0.19), wheel._OK,
              wheel.BLUE_ENVELOPE_OKLAB + np.arange(-0.03, 0.03001, 0.0002)]
    pairs = [[0.0, 180.0], [180.0, 0.0], [-45.0, 45.0], [720.01, -0.01], [359.0, 1.0]]
    name_hues = [-1.0, 0.0, 14.999, 15.0, 39.999, 40.0, 52.0, 70.0, 95.0,
                  145.0, 165.0, 195.0, 215.0, 255.0, 280.0, 320.0, 345.0, 360.0]
    wheel_lab = wheel.wheel_to_oklab(w)
    write_json("wheel.json", {
        "wheel_to_oklab": np.column_stack((w, wheel_lab)).tolist(),
        "oklab_to_wheel": np.column_stack((h, wheel.oklab_to_wheel(h))).tolist(),
        "roundtrip": np.column_stack((w, wheel.oklab_to_wheel(wheel_lab))).tolist(),
        "angular_diff": [[a, b, float(wheel.ang_diff(a, b))] for a, b in pairs],
        "names": [(v, wheel.wheel_name(v)) for v in name_hues],
        "channels": [(v, hues.hue_channel(v)) for v in np.r_[
            np.arange(-10., 380., 1.7),
            (hues.BOUNDARIES[:, None] + np.array([-1e-4, 0, 1e-4])).ravel(),
        ]],
    })

    def transfer_cases(fn, knee):
        v = np.r_[np.linspace(-1.4, 1.4, 129), -0.0, 0.0, knee + np.array([-1e-6, 0, 1e-6])]
        return np.column_stack((v, fn(v))).tolist()

    vectors = np.array([
        [0, 0, 0], [1, 1, 1], [-0.1, 0.15, 0.6], [1.4, 0.7, 0.03],
        [1, 0, 0], [0, 1, 0], [0, 0, 1], [0.44, 0.17, 0.35], [0.001, 0.002, 0.004],
    ], np.float32)
    xyz = vectors @ rec2020_to_xyz.T.astype(np.float32)
    lab = color.xyz_to_oklab(xyz)
    reverse = color.oklab_to_xyz(lab.astype(np.float64))
    lch = np.stack(color.lab_to_lch(lab), axis=-1)
    linear_srgb = color.srgb_decode(vectors)
    srgb_xyz = linear_srgb @ color.SRGB_TO_XYZ.T.astype(np.float32)
    hsv_inputs = [(h, 0.65, 0.06) for h in range(0, 360, 30)]
    hsv_inputs += [(120., 0.6, 0.45), (240., 0.5, 0.25), (0., 0., 0.)]
    write_json("core.json", {
        "decode": transfer_cases(color.srgb_decode, 0.04045),
        "encode": transfer_cases(color.srgb_encode, 0.0031308),
        "vectors": [
            {
                "rgb": rgb.tolist(), "xyz": x.tolist(), "lab": o.tolist(),
                "inverse_xyz": r.tolist(),
                "inverse_rgb": (r @ xyz_to_rec2020.T.astype(np.float32)).tolist(),
                "cielab": color.xyz_to_cielab(x).tolist(),
                "cielab_d50": color.xyz_to_cielab(x, color.D50_ICC).tolist(),
                "lstar": float(color.y_to_lstar(x[1])),
                "lch": lch[i].tolist(),
                "linear_srgb": linear_srgb[i].tolist(),
                "srgb_xyz": srgb_xyz[i].tolist(),
                "inverse_srgb": (srgb_xyz[i] @ color.XYZ_TO_SRGB.T.astype(np.float32)).tolist(),
            }
            for i, (rgb, x, o, r) in enumerate(zip(vectors, xyz, lab, reverse))
        ],
        "srgb_matrix": color.SRGB_TO_XYZ.tolist(),
        "rec2020_matrix": rec2020_to_xyz.tolist(),
        "lstar_to_y": [(v, rules.lstar_to_y(v)) for v in [-1., 0., 7.99999, 8., 8.00001, 50., 100., 120.]],
        "ev_between": [(a, b, rules.ev_between(a, b)) for a, b in [(0., 0.), (0., 30.), (70., 12.), (99., 100.)]],
        "oklab_hue_to_hsv": [(*v, rules.oklab_hue_to_editor_hue(*v)) for v in hsv_inputs],
        "circular": [([270., 0.], [1., 2.], *color.circular_mean_deg([270., 0.], [1., 2.]))],
    })

    rng = np.random.default_rng(20261213)
    patches = [[0, 0, 0], [1, 1, 1], [0.18, 0.18, 0.18], [-0.07, 0.2, 1.3], [0.3, 0.2, 0.1]]
    patches += [colorsys.hsv_to_rgb(w / 360, 0.8, 0.8) for w in range(0, 360, 15)]
    patch_img = np.asarray(patches, np.float32)[None, ...].repeat(4, axis=0)
    x, y = np.meshgrid(np.linspace(0., 1.15, 96), np.linspace(0., 1., 32))
    ramps = np.stack((x, y, 0.075 + (1. - x) * 0.8), axis=-1).astype(np.float32)
    gray = np.linspace(0, 1, 97, dtype=np.float32)[None, :, None].repeat(3, axis=-1)
    # Explicit blue-fold approach from each side, rendered into the preview format.
    hue = np.radians(wheel.BLUE_ENVELOPE_OKLAB + np.linspace(-0.04, 0.04, 81))
    fold_lab = np.column_stack((np.full(hue.size, 0.6), 0.15 * np.cos(hue), 0.15 * np.sin(hue)))
    fold = color.oklab_to_xyz(fold_lab) @ xyz_to_rec2020.T.astype(np.float32)
    images = [
        image_case("patches", patch_img),
        image_case("ramps", ramps),
        image_case("gray", gray),
        image_case("blue_fold", fold[None, ...]),
        image_case("random", rng.random((44, 64, 3), dtype=np.float32)),
    ]
    for name, path in zip(("astronaut", "nikon_d750", "nikon_z6ii"), source_paths):
        before = digest(path)
        try:
            decoded = load_image(str(path), max_edge=80)
        finally:
            if digest(path) != before:
                raise RuntimeError(f"Source changed during ingest: {path}")
        preview = np.ascontiguousarray(decoded.xyz @ xyz_to_rec2020.T.astype(np.float32))
        images.append(image_case(name, preview, {"name": path.name, "sha256": before}))

    write_json("manifest.json", {
        "numpy": np.__version__,
        "images": images,
    })
    print(f"Exported wheel, core and {len(images)} preview fixtures to {FIXTURES}")


if __name__ == "__main__":
    main()
