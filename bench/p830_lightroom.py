"""P8-30: the Lightroom (Camera Raw) reference model for Vibrance and Saturation.

This module turns public knowledge of how Adobe's two controls behave into something measurable, so
that every candidate in `docs/design/overlap/vibrance-saturation.md` can be scored against
Lightroom instead of against metrics invented for the report.

## Where the model comes from

Three tiers, each labelled in the report:

**Saturation - measured analytic form (high confidence).** The rawmakase project probed Camera Raw
18.7 with synthetic linear/filmic/ACR3/ProfileLookTable DNGs and found the operator runs in
*linear ProPhoto RGB* before `ProfileToneCurve`, as a chroma scale about ProPhoto luminance with a
per-channel clamp (`docs/color-mixer.md`, "Saturation"):

    out[c] = max(0, Y + clamp((1 + s) * (p[c] - Y), -lim_c, +lim_c))
    p      = max(pro, 0)
    Y      = p . PRO_LUMA            PRO_LUMA = [0.2880402, 0.7118741, 0.0000857]
    lim_c  = max(1, max(p)) * (1 - PRO_LUMA[c])

They report this matches Camera Raw 18.7 on a 384-patch linear ProPhoto DNG to 0.000014-0.000018
MAE across -50, +50 and +100. It also reproduces the two documented endpoints exactly: -100 is
ProPhoto luminance grey (monochrome) and +100 doubles the chroma about that grey, which is what
Adobe's own help page says the slider does ("-100 (monochrome) to +100 (double the saturation)").

**Vibrance - measured lookup table (high confidence, with a stated caveat).** The same project
measured Camera Raw 18.7's Vibrance directly: a 36 x 12 x 11 grid of linear `[s'/s, v'/v]` factors
in *linear ProPhoto HSV*, at the eight slider knots -100/-75/-50/-25/+25/+50/+75/+100, from a
16-bit lossless linear-profile DNG chart at 10 deg hue steps. The measured table is
`raw_vibrance.bin` (MIT, fetched by `bench/p830_fetch.py`); `apply_vibrance` below reproduces
rawmakase's validated application of it (linear interpolation of the factors for negative slider
positions, log interpolation for positive, trilinear in hue/saturation/value with hue wrapping).
They report 0.044-0.161 mean dE00 against Camera Raw 18.7 on an independent 384-patch probe, and
0.0003 agreement in linear ProPhoto log2(S) between RAW and rendered-file paths.

The caveat: Camera Raw runs Vibrance *between* `ProfileLookTable` and `ProfileToneCurve`, i.e.
before the tone curve, in scene-referred linear ProPhoto. Every candidate in this report, and the
four baselines they are rendered on, sit *after* the tone curve on a display-encoded picture. So
the model here is applied to the same encoded baseline every candidate sees (decode to linear
sRGB, Bradford to D50, linear ProPhoto, the measured operator, back). That keeps the comparison
like for like but does not reproduce Lightroom's own pipeline position; `apply_vibrance_oklch`
gives the same law transplanted into the designs' OKLCh-on-encoded space as a sensitivity check,
so the report can show the ranking does not hinge on the space.

**Everything else - documented prose (medium confidence).** The skin band, the direction of the
negative slider, "no hue shift" and the process-version history come from Adobe's help pages,
Julieanne Kost's and Eric Chan's public statements, and third-party measurements; see the report's
"Lightroom reference" section for the citations. Where the measured table can answer a question
numerically (the hue window, how strongly skin is protected, how negative vibrance behaves) it is
used instead of the prose, and the prose is quoted as corroboration.

## Colour space

ProPhoto RGB, D50, linear. The matrix below is the published ProPhoto to XYZ(D50) matrix; its
second row is PRO_LUMA, which is how rawmakase's formula and this module agree on luminance.
sRGB and ProPhoto are joined with a Bradford D65<->D50 adaptation, the same convention rawmakase
uses to compare Camera Raw's ProPhoto exports against sRGB renders.
"""
import numpy as np

from pathlib import Path

from p816_color import delta_e_2000, linear_to_lab, linear_to_oklch, srgb_decode, srgb_encode

# ---------------------------------------------------------------------------------- colour spaces
# linear sRGB (D65) <-> XYZ (D65): derived from the sRGB primaries in p816_color.
from p816_color import SRGB_TO_XYZ, XYZ_TO_SRGB

# Bradford cone response, and the D65/D50 white points in XYZ.
BRADFORD = np.array([[0.8951, 0.2664, -0.1614],
                     [-0.7502, 1.7135, 0.0367],
                     [0.0389, -0.0685, 1.0296]])
D65_XYZ = np.array([0.95047, 1.00000, 1.08883])
D50_XYZ = np.array([0.96422, 1.00000, 0.82521])


def _adapt(src, dst):
    m = np.linalg.inv(BRADFORD) @ np.diag((BRADFORD @ dst) / (BRADFORD @ src)) @ BRADFORD
    return m


D65_TO_D50 = _adapt(D65_XYZ, D50_XYZ)
D50_TO_D65 = _adapt(D50_XYZ, D65_XYZ)

# ProPhoto RGB primaries with a D50 white, linear.
PROPHOTO_TO_XYZ_D50 = np.array([[0.7976749, 0.1351917, 0.0313534],
                                [0.2880402, 0.7118741, 0.0000857],
                                [0.0000000, 0.0000000, 0.8252100]])
XYZ_D50_TO_PROPHOTO = np.linalg.inv(PROPHOTO_TO_XYZ_D50)
PRO_LUMA = PROPHOTO_TO_XYZ_D50[1]        # the Y row: [0.2880402, 0.7118741, 0.0000857]

SRGB_TO_PROPHOTO = XYZ_D50_TO_PROPHOTO @ D65_TO_D50 @ SRGB_TO_XYZ
PROPHOTO_TO_SRGB = XYZ_TO_SRGB @ D50_TO_D65 @ PROPHOTO_TO_XYZ_D50


def encoded_to_prophoto(encoded):
    """Display-encoded sRGB in [0, 1] -> linear ProPhoto RGB (D50)."""
    return srgb_decode(encoded) @ SRGB_TO_PROPHOTO.T


def prophoto_to_encoded(pro):
    """Linear ProPhoto RGB -> display-encoded sRGB, clipped to the sRGB gamut."""
    return srgb_encode(pro @ PROPHOTO_TO_SRGB.T)


# -------------------------------------------------------------------------------------- saturation
def apply_saturation(encoded, amount):
    """Camera Raw 18.7 Saturation, applied to a display-encoded sRGB frame.

    `amount` is the slider in -1..+1 (LUMINEXIS's -100..+100 divided by 100). The operator is
    Adobe's own measured form in linear ProPhoto: a chroma scale about ProPhoto luminance with a
    per-channel clamp, floored at zero. At -1 every channel becomes Y (ProPhoto luminance grey);
    at +1 every channel's distance from Y doubles, until the clamp stops it.
    """
    pro = np.maximum(encoded_to_prophoto(encoded), 0.0)
    scale = np.maximum(1.0, pro.max(axis=-1, keepdims=True))
    luma = (pro * PRO_LUMA).sum(axis=-1, keepdims=True)
    limit = scale * (1.0 - PRO_LUMA)
    chroma = np.clip((1.0 + amount) * (pro - luma), -limit, limit)
    return prophoto_to_encoded(np.maximum(luma + chroma, 0.0))


# ---------------------------------------------------------------------------------------- vibrance
HUES, SATS, VALS = 36, 12, 11
KNOTS = np.array([-1.0, -0.75, -0.5, -0.25, 0.25, 0.5, 0.75, 1.0])
SAT_AXIS = np.array([0.0, 0.02, 0.06, 0.12, 0.20, 0.32, 0.45, 0.58, 0.70, 0.82, 0.91, 1.0])
VAL_AXIS = np.array([0.0, 0.004, 0.015, 0.04, 0.08, 0.16, 0.30, 0.50, 0.75, 0.95, 1.0])
SCALE = 1.0 / 8000.0
TABLE_PATH = Path(__file__).resolve().parent / "work" / "p830" / "raw_vibrance.bin"


def load_table(path=TABLE_PATH):
    """The measured Camera Raw 18.7 Vibrance grid: [knot][factor][hue][sat][value]."""
    raw = np.fromfile(path, dtype="<u2").astype(np.float64) * SCALE
    if raw.size != KNOTS.size * 2 * HUES * SATS * VALS:
        raise ValueError(f"{path}: {raw.size} values, expected {KNOTS.size * 2 * HUES * SATS * VALS}")
    return raw.reshape(KNOTS.size, 2, HUES, SATS, VALS)


def factors_for(table, amount):
    """The `[s'/s, v'/v]` grid at `amount`, interpolated between knots exactly as rawmakase does.

    Negative positions interpolate the linear factors (and toward 1 between 0 and -25); positive
    positions interpolate in log space. Both are needed: Camera Raw's positive response is
    multiplicative in the factor, its negative response additive.
    """
    v = float(np.clip(amount, -1.0, 1.0))
    if v == 0.0:
        return np.ones((HUES, SATS, VALS, 2))
    i = int(np.searchsorted(KNOTS, v, side="left"))
    below = (i - 1, KNOTS[i - 1]) if i - 1 >= 0 else None
    above = (i, KNOTS[i]) if i < KNOTS.size else None
    positive = v > 0.0
    if below is not None and above is not None and below[1] < 0.0 < above[1]:
        knot, weight = (above[0], v / above[1]) if positive else (below[0], v / below[1])
        f = table[knot].transpose(1, 2, 3, 0)
        return f ** weight if positive else 1.0 + weight * (f - 1.0)
    if below is not None and above is not None:
        t = (v - below[1]) / (above[1] - below[1])
        f0 = table[below[0]].transpose(1, 2, 3, 0)
        f1 = table[above[0]].transpose(1, 2, 3, 0)
        if positive:
            return np.maximum(f0, 1e-4) ** (1.0 - t) * np.maximum(f1, 1e-4) ** t
        return (1.0 - t) * f0 + t * f1
    knot = (below or above)[0]
    return table[knot].transpose(1, 2, 3, 0)


def _bracket(value, axis):
    """The two axis cells around `value` and the weight of the upper one (rawmakase's form)."""
    v = np.clip(value, axis[0], axis[-1])
    hi = np.clip(np.searchsorted(axis, v, side="left"), 1, axis.size - 1)
    lo = hi - 1
    span = np.maximum(axis[hi] - axis[lo], 1e-12)
    return lo, hi, np.clip((v - axis[lo]) / span, 0.0, 1.0)


def prophoto_hsv(pro):
    """HSV of linear ProPhoto RGB: hue in turns [0,1), saturation, value (rawmakase's `hsv`)."""
    p = np.maximum(pro, 0.0)
    mx = p.max(axis=-1)
    mn = p.min(axis=-1)
    d = mx - mn
    safe_d = np.where(d < 1e-9, 1.0, d)
    r, g, b = p[..., 0], p[..., 1], p[..., 2]
    hue = np.where(mx == r, np.mod((g - b) / safe_d, 6.0) / 6.0,
                   np.where(mx == g, ((b - r) / safe_d + 2.0) / 6.0,
                            ((r - g) / safe_d + 4.0) / 6.0))
    hue = np.where(d < 1e-9, 0.0, np.mod(hue, 1.0))
    sat = np.divide(d, mx, out=np.zeros_like(mx), where=mx > 1e-6)
    return hue, sat, mx


def hsv_to_prophoto(hue, sat, value):
    h6 = np.mod(hue, 1.0) * 6.0
    c = value * sat
    x = c * (1.0 - np.abs(np.mod(h6, 2.0) - 1.0))
    sector = h6.astype(int) % 6
    r = np.select([sector == 0, sector == 1, sector == 2, sector == 3, sector == 4],
                  [c, x, 0.0, 0.0, x], default=c)
    g = np.select([sector == 0, sector == 1, sector == 2, sector == 3, sector == 4],
                  [x, c, c, x, 0.0], default=0.0)
    b = np.select([sector == 0, sector == 1, sector == 2, sector == 3, sector == 4],
                  [0.0, 0.0, x, c, c], default=x)
    m = value - c
    return np.stack([r + m, g + m, b + m], axis=-1)


def vibrance_factors_at(hue, sat, value, factors):
    """Trilinear lookup of `[s'/s, v'/v]` with hue wrapping, as rawmakase's `apply` does."""
    fh = np.mod(hue, 1.0) * HUES
    h0 = np.floor(fh).astype(int) % HUES
    h1 = (h0 + 1) % HUES
    wh = fh - np.floor(fh)
    s0, s1, ws = _bracket(sat, SAT_AXIS)
    v0, v1, wv = _bracket(value, VAL_AXIS)
    out = np.zeros(hue.shape + (2,))
    for hi, a in ((h0, 1.0 - wh), (h1, wh)):
        for si, b in ((s0, 1.0 - ws), (s1, ws)):
            for vi, c in ((v0, 1.0 - wv), (v1, wv)):
                w = (a * b * c)[..., None]
                out += w * factors[hi, si, vi]
    return out


def apply_vibrance(encoded, amount, table=None):
    """Camera Raw 18.7 Vibrance, applied to a display-encoded sRGB frame.

    `amount` is the slider in -1..+1. Works in linear ProPhoto HSV: the measured grid gives a
    saturation factor and a small value factor per (hue, saturation, value) cell. Hue is preserved
    by construction (the operator only rescales S and V), which is why the model expects no hue
    shift - the property the report scores the candidates on.
    """
    if amount == 0.0:
        return np.array(encoded, copy=True)
    table = load_table() if table is None else table
    factors = factors_for(table, amount)
    pro = encoded_to_prophoto(encoded)
    hue, sat, value = prophoto_hsv(pro)
    factor = vibrance_factors_at(hue, sat, value, factors)
    sat_out = np.clip(sat * factor[..., 0], 0.0, 1.0)
    value_out = np.maximum(value * factor[..., 1], 0.0)
    out = hsv_to_prophoto(hue, sat_out, value_out)
    out = np.where((value <= 1e-6)[..., None], np.maximum(pro, 0.0), out)
    return prophoto_to_encoded(out)


def apply_vibrance_oklch(encoded, amount, table=None):
    """Sensitivity check: the same measured law expressed in OKLCh on the encoded picture.

    The measured grid is keyed on HSV of linear ProPhoto. Here the pixel's own HSV of the encoded
    sRGB picture picks the cell (a proxy for "how saturated is this colour" in the space the
    designs work in) and the resulting saturation factor is applied to OKLCh chroma. This is not
    Lightroom - it is the model's *law* moved into the designs' space, so the report can show that
    the ranking of candidates does not depend on which space the reference is expressed in.
    """
    if amount == 0.0:
        return np.array(encoded, copy=True)
    from p816_color import linear_to_oklch, oklch_to_linear, max_chroma
    table = load_table() if table is None else table
    factors = factors_for(table, amount)
    rgb = np.maximum(srgb_decode(encoded), 0.0)
    mx = rgb.max(axis=-1)
    mn = rgb.min(axis=-1)
    d = mx - mn
    safe_d = np.where(d < 1e-9, 1.0, d)
    r, g, b = rgb[..., 0], rgb[..., 1], rgb[..., 2]
    hue = np.where(mx == r, np.mod((g - b) / safe_d, 6.0) / 6.0,
                   np.where(mx == g, ((b - r) / safe_d + 2.0) / 6.0,
                            ((r - g) / safe_d + 4.0) / 6.0))
    hue = np.where(d < 1e-9, 0.0, np.mod(hue, 1.0))
    sat = np.divide(d, mx, out=np.zeros_like(mx), where=mx > 1e-6)
    factor = vibrance_factors_at(hue, sat, mx, factors)
    lightness, chroma, oklch_hue = linear_to_oklch(rgb)
    ceiling = max_chroma(lightness, oklch_hue)
    target = np.minimum(chroma * factor[..., 0], ceiling)
    return srgb_encode(oklch_to_linear(lightness, target, oklch_hue))


# ------------------------------------------------------------------------------------- the model
def apply(encoded, control, amount):
    """The reference: `control` in {"vibrance", "saturation"}, `amount` in -1..+1."""
    if control == "vibrance":
        return apply_vibrance(encoded, amount)
    if control == "saturation":
        return apply_saturation(encoded, amount)
    raise ValueError(control)


# ------------------------------------------------------------------------- the measured curves
def measured_curve(amount, hue_degrees=60.0, saturations=(0.06, 0.12, 0.20, 0.32, 0.45, 0.58, 0.70, 0.82),
                   values=(0.08, 0.16, 0.30, 0.50)):
    """The saturation factor `s'/s` the measured grid gives, for the report's tables."""
    factors = factors_for(load_table(), amount)
    hue = np.full(len(saturations), hue_degrees / 360.0)
    rows = []
    for value in values:
        sat = np.array(saturations)
        val = np.full(len(saturations), value)
        rows.append(dict(value=value,
                         factors=vibrance_factors_at(hue, sat, val, factors).tolist()))
    return dict(saturations=list(saturations), rows=rows)


def hue_profile(amount, saturation=0.12, value=0.16):
    """The saturation factor across the hue circle: this is where the skin window shows up."""
    factors = factors_for(load_table(), amount)
    hue = np.arange(360) / 360.0
    sat = np.full(360, saturation)
    val = np.full(360, value)
    return dict(saturation=saturation, value=value,
                factor=vibrance_factors_at(hue, sat, val, factors)[:, 0].tolist())


def synthetic_gain(control, amount, lightnesses, chromas, hue_degrees):
    """OKLCh chroma gain of the model on synthetic sRGB patches - the space-free reference."""
    from p816_color import oklch_to_linear
    rows = []
    for lightness in lightnesses:
        for hue in hue_degrees:
            patch = oklch_to_linear(np.full(len(chromas), lightness),
                                    np.array(chromas, float),
                                    np.full(len(chromas), np.radians(hue)))
            encoded = srgb_encode(patch)
            after = apply(encoded, control, amount)
            _, chroma_after, _ = linear_to_oklch(srgb_decode(after))
            gain = np.divide(chroma_after, chromas,
                             out=np.ones_like(chroma_after), where=np.array(chromas) > 1e-4)
            rows.append(dict(lightness=lightness, hue=hue, chroma=list(chromas),
                             gain=gain.tolist()))
    return rows


if __name__ == "__main__":
    # A quick self-check: the model's two documented endpoints and its hue invariance.
    from p816_color import oklch_to_linear
    test = srgb_encode(oklch_to_linear(np.full(7, 0.55),
                                       np.array([0.0, 0.02, 0.05, 0.08, 0.11, 0.14, 0.20]),
                                       np.full(7, np.radians(60.0))))
    for control in ("vibrance", "saturation"):
        for amount in (0.6, -0.6, -1.0, 1.0):
            after = apply(test, control, amount)
            _, c0, h0 = linear_to_oklch(srgb_decode(test))
            _, c1, h1 = linear_to_oklch(srgb_decode(after))
            gain = np.divide(c1, c0, out=np.ones_like(c1), where=c0 > 1e-4)
            drift = np.abs((np.degrees(h1 - h0) + 180.0) % 360.0 - 180.0)
            # hue is undefined on a neutral patch, so the drift is quoted where chroma exists
            drift = np.where(c1 > 0.005, drift, 0.0)
            print(f"{control:10} {amount:+.2f}  gain " + " ".join(f"{g:5.3f}" for g in gain)
                  + f"   hue drift {drift.max():.3f} deg")
    # Saturation -100 must be exactly ProPhoto luminance grey: zero chroma everywhere.
    after = apply(test, "saturation", -1.0)
    _, c1, _ = linear_to_oklch(srgb_decode(after))
    print(f"saturation -100 leaves max OKLCh chroma {c1.max():.2e} (must be ~0)")
