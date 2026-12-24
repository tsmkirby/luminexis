"""P8-16: the two OKLCh designs, as operators on an encoded sRGB frame.

Both take the encoded sRGB render the photographer would see, decode it, work in OKLCh, and
encode back. That is the same place in the pipeline the darktable and GreyCard candidates sit
(after the tone curve, before display), so the comparison is like for like.

Both give vibrance the same job - boost in inverse proportion to the colour's existing chroma,
so a pale colour moves far and a rich one barely moves - and differ in the two things a real
product has to get right:

  Design A, "ChromaScope skin gate": skin is recognised by ChromaScope's own skin-candidate gate
  (HSV hue in [0,50] U [345,360), S in [0.10,0.75], V in [0.20,0.98]), the rule that module
  already uses to find skin in the photo. Chroma is clamped to the sRGB gamut ceiling.

  Design B, "gamut-aware roll-off": skin is recognised in OKLCh hue, and chroma is rolled off
  against the sRGB gamut ceiling at the pixel's own lightness and hue, so a strong boost cannot
  clip a channel - it compresses instead.

Both use `CHROMA_REF` as the chroma at which vibrance stops acting. It is calibrated on the
post-curve values the operator actually sees: in these four frames the OKLCh chroma of the
display-encoded picture runs to about 0.14, so 0.15 is "as saturated as this picture gets".
"""
import numpy as np

from p816_color import linear_to_oklch, max_chroma, oklch_to_linear, srgb_decode, srgb_encode

# ChromaScope's skin gate, chromascope/analysis/skin.py:55-56.
SKIN_SAT = (0.10, 0.75)
SKIN_VAL = (0.20, 0.98)

# Design B's skin window, in OKLCh degrees. Skin sits near 40-70 deg; the window is widest over
# the skin line and falls to nothing 62 deg away, so foliage and sky are untouched.
SKIN_CENTRE = 55.0
SKIN_INNER = 18.0
SKIN_OUTER = 62.0
SKIN_FLOOR = 0.25          # what vibrance keeps on the skin line (1.0 = no protection)

CHROMA_REF = 0.15          # chroma at which vibrance stops acting
KNEE = 0.85                # design B: where the roll-off starts, as a share of the gamut ceiling


def hsv_hue(rgb):
    r, g, b = rgb[..., 0], rgb[..., 1], rgb[..., 2]
    mx = np.maximum(np.maximum(r, g), b)
    mn = np.minimum(np.minimum(r, g), b)
    d = mx - mn
    safe = np.where(d > 1e-12, d, 1.0)
    h = np.where(mx == r, (g - b) / safe,
                 np.where(mx == g, (b - r) / safe + 2.0, (r - g) / safe + 4.0))
    h = np.where(d > 1e-12, (h * 60.0) % 360.0, 0.0)
    s = np.divide(d, mx, out=np.zeros_like(mx), where=mx > 1e-12)
    return h, s, mx


def smoothstep(edge0, edge1, x):
    t = np.clip((x - edge0) / (edge1 - edge0), 0.0, 1.0)
    return t * t * (3 - 2 * t)


def skin_weight_a(rgb_encoded):
    """1 away from skin, SKIN_FLOOR on it: ChromaScope's own candidate gate, softened at the edges.

    ChromaScope's gate is one arc, hue in [345, 360) U [0, 50), so `inside` rises to 1 as hue
    approaches 50 from above and as it approaches 345 from below.
    """
    h, s, v = hsv_hue(rgb_encoded)
    hue = np.clip(1.0 - smoothstep(50.0, 62.0, h) + smoothstep(333.0, 345.0, h), 0.0, 1.0)
    sat = smoothstep(0.04, SKIN_SAT[0], s) * (1.0 - smoothstep(SKIN_SAT[1], 0.86, s))
    val = smoothstep(0.12, SKIN_VAL[0], v) * (1.0 - smoothstep(SKIN_VAL[1], 1.0, v))
    return 1.0 - (1.0 - SKIN_FLOOR) * hue * sat * val


def skin_weight_b(hue_rad):
    d = np.abs((np.degrees(hue_rad) - SKIN_CENTRE + 180.0) % 360.0 - 180.0)
    return 1.0 - (1.0 - SKIN_FLOOR) * (1.0 - smoothstep(SKIN_INNER, SKIN_OUTER, d))


def roll_off(chroma, ceiling):
    """Soft-limit chroma below `ceiling`: linear to the knee, then asymptotic to the ceiling."""
    soft = KNEE * ceiling
    room = np.maximum(ceiling - soft, 1e-6)
    over = np.maximum(chroma - soft, 0.0)
    return np.where(chroma <= soft, chroma, soft + room * (1.0 - np.exp(-over / room)))


def _operate(rgb_encoded, control, amount, design):
    rgb = srgb_decode(rgb_encoded)
    lightness, chroma, hue = linear_to_oklch(rgb)
    ceiling = max_chroma(lightness, hue)
    if control == "saturation":
        # A flat perceptual scale: the same proportional change wherever a colour sits. That is
        # what "uniform, perceptual saturation change" has to mean.
        target = chroma * max(1.0 + amount, 0.0)
    else:
        # Vibrance: full effect on a neutral colour, nothing at CHROMA_REF, halved on skin.
        weight = skin_weight_a(rgb_encoded) if design == "A" else skin_weight_b(hue)
        room = np.clip(1.0 - chroma / CHROMA_REF, 0.0, 1.0)
        if design == "B":
            # design B additionally refuses headroom the gamut does not have, which keeps a dark
            # saturated colour from being pushed into a clipped channel
            room = np.minimum(room, np.clip(1.0 - chroma / np.maximum(ceiling, 1e-6), 0.0, 1.0))
        target = chroma * np.maximum(1.0 + amount * room * weight, 0.0)
    target = roll_off(target, ceiling) if design == "B" else np.minimum(target, ceiling)
    return srgb_encode(oklch_to_linear(lightness, target, hue))


def apply_a(rgb_encoded, control, amount):
    return _operate(rgb_encoded, control, amount, "A")


def apply_b(rgb_encoded, control, amount):
    return _operate(rgb_encoded, control, amount, "B")
