"""P8-16 shared colour code: OKLab/OKLCh, sRGB, CIEDE2000, and the sRGB gamut boundary.

Matrices are Bjorn Ottosson's (OKLab, 2020), the same constants GreyCard uses
(`greycard-core/src/color.rs:404-420`) and ChromaScope uses (`chromascope/color/__init__.py`).
CIEDE2000 follows Sharma, Wu & Dalal (2005), the reference formulation.
"""
import numpy as np

# Ottosson's linear-sRGB -> LMS and LMS' -> Lab.
SRGB_TO_LMS = np.array([[0.4122214708, 0.5363325363, 0.0514459929],
                        [0.2119034982, 0.6806995451, 0.1073969566],
                        [0.0883024619, 0.2817188376, 0.6299787005]])
LMS_TO_LAB = np.array([[0.2104542553, 0.7936177850, -0.0040720468],
                       [1.9779984951, -2.4285922050, 0.4505937099],
                       [0.0259040371, 0.7827717662, -0.8086757660]])
LAB_TO_LMS = np.linalg.inv(LMS_TO_LAB)
LMS_FROM_SRGB = np.linalg.inv(SRGB_TO_LMS)

# sRGB primaries, D65, and the linear-sRGB -> XYZ matrix they give.
D65 = np.array([0.3127, 0.3290])
SRGB_PRIMARIES = np.array([[0.64, 0.33], [0.30, 0.60], [0.15, 0.06]])


def _rgb_to_xyz(primaries, white):
    def xyz(xy):
        x, y = xy
        return np.array([x / y, 1.0, (1.0 - x - y) / y])
    m = np.stack([xyz(p) for p in primaries], axis=1)
    w = xyz(white)
    s = np.linalg.solve(m, w)
    return m * s


SRGB_TO_XYZ = _rgb_to_xyz(SRGB_PRIMARIES, D65)
XYZ_TO_SRGB = np.linalg.inv(SRGB_TO_XYZ)
XYZ_TO_LMS = np.array([[0.8190224379967030, 0.3619062600528904, -0.1288737815209879],
                       [0.0329836539323885, 0.9292868615863434, 0.0361446663506424],
                       [0.0481771893596242, 0.2642395317527308, 0.6335478284694309]])
LMS_TO_XYZ = np.linalg.inv(XYZ_TO_LMS)
LMS_TO_OKLAB = np.array([[0.2104542553, 0.7936177850, -0.0040720468],
                         [1.9779984951, -2.4285922050, 0.4505937099],
                         [0.0259040371, 0.7827717662, -0.8086757660]])
OKLAB_TO_LMS = np.linalg.inv(LMS_TO_OKLAB)


def srgb_decode(c):
    c = np.asarray(c, np.float64)
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


def srgb_encode(c):
    c = np.clip(np.asarray(c, np.float64), 0.0, 1.0)
    return np.where(c <= 0.0031308, c * 12.92, 1.055 * np.power(c, 1 / 2.4) - 0.055)


def linear_to_oklab(rgb):
    lms = rgb @ SRGB_TO_LMS.T
    return np.cbrt(lms) @ LMS_TO_LAB.T


def oklab_to_linear(lab):
    lms = lab @ LAB_TO_LMS.T
    return (lms ** 3) @ LMS_FROM_SRGB.T


def linear_to_oklch(rgb):
    lab = linear_to_oklab(rgb)
    return lab[..., 0], np.hypot(lab[..., 1], lab[..., 2]), np.arctan2(lab[..., 2], lab[..., 1])


def oklch_to_linear(lightness, chroma, hue):
    lab = np.stack([lightness, chroma * np.cos(hue), chroma * np.sin(hue)], axis=-1)
    return oklab_to_linear(lab)


def to_xyz(rgb):
    return rgb @ SRGB_TO_XYZ.T


def xyz_to_lab(xyz):
    """CIE Lab, D65 white. For CIEDE2000."""
    white = SRGB_TO_XYZ @ np.ones(3)
    t = xyz / white
    eps = 216 / 24389
    kappa = 24389 / 27
    f = np.where(t > eps, np.cbrt(t), (kappa * t + 16) / 116)
    return np.stack([116 * f[..., 1] - 16,
                     500 * (f[..., 0] - f[..., 1]),
                     200 * (f[..., 1] - f[..., 2])], axis=-1)


def linear_to_lab(rgb):
    return xyz_to_lab(to_xyz(rgb))


def delta_e_2000(lab1, lab2):
    """Sharma, Wu & Dalal (2005), vectorised. Inputs are (..., 3) CIE Lab."""
    L1, a1, b1 = lab1[..., 0], lab1[..., 1], lab1[..., 2]
    L2, a2, b2 = lab2[..., 0], lab2[..., 1], lab2[..., 2]
    C1 = np.hypot(a1, b1)
    C2 = np.hypot(a2, b2)
    Cbar = 0.5 * (C1 + C2)
    G = 0.5 * (1 - np.sqrt(Cbar ** 7 / (Cbar ** 7 + 25.0 ** 7)))
    a1p, a2p = (1 + G) * a1, (1 + G) * a2
    C1p, C2p = np.hypot(a1p, b1), np.hypot(a2p, b2)
    h1p = np.degrees(np.arctan2(b1, a1p)) % 360.0
    h2p = np.degrees(np.arctan2(b2, a2p)) % 360.0
    dLp = L2 - L1
    dCp = C2p - C1p
    dhp = h2p - h1p
    dhp = np.where(dhp > 180, dhp - 360, np.where(dhp < -180, dhp + 360, dhp))
    dhp = np.where(C1p * C2p == 0, 0.0, dhp)
    dHp = 2 * np.sqrt(C1p * C2p) * np.sin(np.radians(dhp) / 2)
    Lbar = 0.5 * (L1 + L2)
    Cbarp = 0.5 * (C1p + C2p)
    hsum = h1p + h2p
    hbar = np.where(np.abs(h1p - h2p) <= 180, 0.5 * hsum,
                    np.where(hsum < 360, 0.5 * (hsum + 360), 0.5 * (hsum - 360)))
    hbar = np.where(C1p * C2p == 0, hsum, hbar)
    T = (1 - 0.17 * np.cos(np.radians(hbar - 30)) + 0.24 * np.cos(np.radians(2 * hbar))
         + 0.32 * np.cos(np.radians(3 * hbar + 6)) - 0.20 * np.cos(np.radians(4 * hbar - 63)))
    dtheta = 30 * np.exp(-(((hbar - 275) / 25) ** 2))
    Rc = 2 * np.sqrt(Cbarp ** 7 / (Cbarp ** 7 + 25.0 ** 7))
    Sl = 1 + (0.015 * (Lbar - 50) ** 2) / np.sqrt(20 + (Lbar - 50) ** 2)
    Sc = 1 + 0.045 * Cbarp
    Sh = 1 + 0.015 * Cbarp * T
    Rt = -np.sin(np.radians(2 * dtheta)) * Rc
    return np.sqrt((dLp / Sl) ** 2 + (dCp / Sc) ** 2 + (dHp / Sh) ** 2
                   + Rt * (dCp / Sc) * (dHp / Sh))


# ------------------------------------------------------------------------------- gamut boundary
_GAMUT_L = np.linspace(0.0, 1.0, 65)
_GAMUT_H = np.linspace(0.0, 2 * np.pi, 361)


def gamut_table():
    """Max OKLCh chroma inside linear sRGB, on a (L, h) grid.

    For every lightness and hue, the largest chroma whose linear sRGB stays within [0, 1] on all
    three channels, found by bisection. Each grid value is the last chroma *proven* inside the
    gamut, and the lookup takes the minimum of the surrounding cells rather than a blend, so a
    lookup between grid points can only under-estimate the ceiling. A conservative ceiling is what
    a roll-off wants: an under-estimate costs a little saturation, an over-estimate clips a channel.
    """
    cached = getattr(gamut_table, "_cache", None)
    if cached is not None:
        return cached
    L, H = np.meshgrid(_GAMUT_L, _GAMUT_H, indexing="ij")
    lo = np.zeros_like(L)
    hi = np.full_like(L, 0.5)
    for _ in range(30):
        mid = 0.5 * (lo + hi)
        rgb = oklch_to_linear(L, mid, H)
        inside = np.all((rgb >= -1e-9) & (rgb <= 1 + 1e-9), axis=-1)
        lo = np.where(inside, mid, lo)
        hi = np.where(inside, hi, mid)
    gamut_table._cache = lo
    return gamut_table._cache


def max_chroma(lightness, hue):
    """sRGB gamut ceiling in OKLCh chroma, for arrays of L and h.

    The minimum of the four surrounding grid values, not a bilinear blend: the ceiling is not
    monotone in hue (it turns sharply at the primaries), so a blend can land above the true
    boundary. The minimum cannot.
    """
    table = gamut_table()
    L = np.clip(np.asarray(lightness, np.float64), 0.0, 1.0)
    H = np.mod(np.asarray(hue, np.float64), 2 * np.pi)
    l0 = np.clip((L * (_GAMUT_L.size - 1)).astype(int), 0, _GAMUT_L.size - 2)
    h0 = np.clip((H / (2 * np.pi) * (_GAMUT_H.size - 1)).astype(int), 0, _GAMUT_H.size - 2)
    return np.minimum(np.minimum(table[l0, h0], table[l0 + 1, h0]),
                      np.minimum(table[l0, h0 + 1], table[l0 + 1, h0 + 1]))
