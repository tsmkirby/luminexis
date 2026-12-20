//! Color Mixer: 24 semantic controls over darktable `colorequal` (P4-08).
//!
//! [`band_weights`] is `colorequal`'s periodic radial-basis interpolant, kept as
//! a diagnostic (`iop/colorequal.c` `_periodic_RBF_interpolate` 1654-1707, nodes
//! at `_get_hue_node` 1642-1646, `ANGLE_SHIFT` 437-441). Saturation and brightness
//! LUTs, and the hue LUT at the default `smoothing_hue` of 1, all use smoothing
//! `M_PI` (`commit_params` 1805-1822). Hue is darktable UCS 22 `atan2` of UV
//! (`colorspaces_inline_conversions.h` `dt_UCS_LUV_to_JCH` 1314-1321), the same
//! angle the LUT is built for (`colorequal.c` 1685-1692).
//!
//! A gesture does not apply that basis. [`edit_weights`] keeps the positive
//! lobes at or above [`KEEP_MIN`] (at most three) and scales them so the curve
//! at the sampled hue moves by the gesture. See [`edit_weights`].

use std::sync::OnceLock;

pub const COUNT: usize = 24;

/// Dust floor for the diagnostic basis and for skipping a weight that is
/// already zero. A gesture does not use this as its keep rule; see [`KEEP_MIN`].
pub const WEIGHT_FLOOR: f64 = 1.0e-4;

/// Positive basis lobes at or above this are the bands a gesture may move.
/// The π-smoothed basis puts about 0.60 on each neighbour of a midpoint and
/// about 0.04 on the next positive lobe, so 0.10 keeps the one or two bands
/// the colour sits between. A third band this strong is the cap, not the
/// usual case.
pub const KEEP_MIN: f64 = 0.10;

/// OKLab chroma below which a pixel has no colour to edit. Calibrated on the
/// Nikon D750 fit render (see `docs/tasks/P4-08-result.md`, P4-08b): silver and
/// grey sit under it, saturated fabric sits over it. This is not the
/// inspector's UCS neutral cut.
pub const OKLAB_CHROMA_MIN: f32 = 0.05;

/// The neutral gate, in OKLab chroma of linear Rec.2020.
pub fn chroma_threshold() -> f32 {
    OKLAB_CHROMA_MIN
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Band {
    Red = 0,
    Orange = 1,
    Yellow = 2,
    Green = 3,
    Cyan = 4,
    Blue = 5,
    Lavender = 6,
    Magenta = 7,
}

impl Band {
    pub const ALL: [Band; 8] = [
        Band::Red,
        Band::Orange,
        Band::Yellow,
        Band::Green,
        Band::Cyan,
        Band::Blue,
        Band::Lavender,
        Band::Magenta,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Band::Red => "Red",
            Band::Orange => "Orange",
            Band::Yellow => "Yellow",
            Band::Green => "Green",
            Band::Cyan => "Cyan",
            Band::Blue => "Blue",
            Band::Lavender => "Lavender",
            Band::Magenta => "Magenta",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MixerChannel {
    Hue = 0,
    Sat = 1,
    Lum = 2,
}

impl MixerChannel {
    pub const ALL: [MixerChannel; 3] = [MixerChannel::Hue, MixerChannel::Sat, MixerChannel::Lum];

    pub fn label(self) -> &'static str {
        match self {
            MixerChannel::Hue => "Hue",
            MixerChannel::Sat => "Saturation",
            MixerChannel::Lum => "Luminance",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            MixerChannel::Hue => "hue",
            MixerChannel::Sat => "sat",
            MixerChannel::Lum => "lum",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MixerId {
    pub band: Band,
    pub channel: MixerChannel,
}

impl MixerId {
    pub const fn new(band: Band, channel: MixerChannel) -> Self {
        Self { band, channel }
    }
}

/// Channel-major order: Hue's eight bands, then Saturation, then Luminance.
/// A tab is one contiguous run of eight.
pub const IDS: [MixerId; COUNT] = {
    let mut ids = [MixerId::new(Band::Red, MixerChannel::Hue); COUNT];
    let mut i = 0;
    while i < COUNT {
        let channel = MixerChannel::ALL[i / 8];
        let band = Band::ALL[i % 8];
        ids[i] = MixerId::new(band, channel);
        i += 1;
    }
    ids
};

pub fn index(id: MixerId) -> usize {
    id.channel as usize * 8 + id.band as usize
}

pub(super) fn key(id: MixerId) -> &'static str {
    KEYS[index(id)]
}

#[derive(Clone, Copy, Debug)]
pub struct MixerSpec {
    pub id: MixerId,
    pub key: &'static str,
    pub min: f64,
    pub max: f64,
    pub neutral: f64,
    pub step: f64,
    pub fine_step: f64,
    pub strip_step: f64,
    pub units: &'static str,
    pub field: &'static str,
    /// native = clamp(loaded + gain × semantic, native min, native max).
    pub gain: f64,
    pub native_min: f64,
    pub native_max: f64,
    pub native_default: f64,
}

const KEYS: [&str; COUNT] = [
    "mixer.red.hue",
    "mixer.orange.hue",
    "mixer.yellow.hue",
    "mixer.green.hue",
    "mixer.cyan.hue",
    "mixer.blue.hue",
    "mixer.lavender.hue",
    "mixer.magenta.hue",
    "mixer.red.sat",
    "mixer.orange.sat",
    "mixer.yellow.sat",
    "mixer.green.sat",
    "mixer.cyan.sat",
    "mixer.blue.sat",
    "mixer.lavender.sat",
    "mixer.magenta.sat",
    "mixer.red.lum",
    "mixer.orange.lum",
    "mixer.yellow.lum",
    "mixer.green.lum",
    "mixer.cyan.lum",
    "mixer.blue.lum",
    "mixer.lavender.lum",
    "mixer.magenta.lum",
];

fn native_field(id: MixerId) -> &'static str {
    match (id.channel, id.band) {
        (MixerChannel::Hue, Band::Red) => "hue_red",
        (MixerChannel::Hue, Band::Orange) => "hue_orange",
        (MixerChannel::Hue, Band::Yellow) => "hue_yellow",
        (MixerChannel::Hue, Band::Green) => "hue_green",
        (MixerChannel::Hue, Band::Cyan) => "hue_cyan",
        (MixerChannel::Hue, Band::Blue) => "hue_blue",
        (MixerChannel::Hue, Band::Lavender) => "hue_lavender",
        (MixerChannel::Hue, Band::Magenta) => "hue_magenta",
        (MixerChannel::Sat, Band::Red) => "sat_red",
        (MixerChannel::Sat, Band::Orange) => "sat_orange",
        (MixerChannel::Sat, Band::Yellow) => "sat_yellow",
        (MixerChannel::Sat, Band::Green) => "sat_green",
        (MixerChannel::Sat, Band::Cyan) => "sat_cyan",
        (MixerChannel::Sat, Band::Blue) => "sat_blue",
        (MixerChannel::Sat, Band::Lavender) => "sat_lavender",
        (MixerChannel::Sat, Band::Magenta) => "sat_magenta",
        (MixerChannel::Lum, Band::Red) => "bright_red",
        (MixerChannel::Lum, Band::Orange) => "bright_orange",
        (MixerChannel::Lum, Band::Yellow) => "bright_yellow",
        (MixerChannel::Lum, Band::Green) => "bright_green",
        (MixerChannel::Lum, Band::Cyan) => "bright_cyan",
        (MixerChannel::Lum, Band::Blue) => "bright_blue",
        (MixerChannel::Lum, Band::Lavender) => "bright_lavender",
        (MixerChannel::Lum, Band::Magenta) => "bright_magenta",
    }
}

pub fn spec(id: MixerId) -> MixerSpec {
    let (min, max, step, fine, strip, units, gain, nmin, nmax, ndef) = match id.channel {
        // Hue is a fraction of the angular distance to the neighbouring node: +100 moves the band
        // all the way to the next node, -100 all the way to the previous one (see `node_spacing_deg`).
        MixerChannel::Hue => (-100.0, 100.0, 1.0, 0.1, 10.0, "", NODE_SPACING_DEG / 100.0, -180.0, 180.0, 0.0),
        MixerChannel::Sat | MixerChannel::Lum => (-100.0, 100.0, 1.0, 0.1, 25.0, "slider", 0.01, 0.0, 2.0, 1.0),
    };
    MixerSpec {
        id,
        key: KEYS[index(id)],
        min,
        max,
        neutral: 0.0,
        step,
        fine_step: fine,
        strip_step: strip,
        units,
        field: native_field(id),
        gain,
        native_min: nmin,
        native_max: nmax,
        native_default: ndef,
    }
}

/// Angular distance between neighbouring colorequal nodes, degrees. The nodes sit at
/// `k * 360/8 + hue_shift + ANGLE_SHIFT` (`_get_hue_node`), so the spacing is 45 and does not depend on
/// `hue_shift`. Hue +100 shifts a band's node by this much toward the next node, -100 toward the previous.
/// Not yet calibrated end to end against the Live wheel.
pub const NODE_SPACING_DEG: f64 = 360.0 / 8.0;

/// Native `colorequal` hue shift (degrees) for a band's semantic hue value (-100..100).
/// Positive moves toward the next node, negative toward the previous; equal to `gain * semantic`.
pub fn hue_shift_degrees(semantic: f64) -> f64 {
    semantic.clamp(-100.0, 100.0) / 100.0 * NODE_SPACING_DEG
}

/// Project a ChromaScope wheel hue into the Mixer's UCS angle (degrees).
/// Fix lightness and chroma so the two circular hue axes share a reference.
fn wheel_to_ucs(wheel: f64) -> f64 {
    let (sin, cos) = lx_chroma::wheel_to_oklab(wheel).to_radians().sin_cos();
    let rgb = lx_chroma::colour::oklab_to_linear_rec2020([0.65, 0.12 * cos, 0.12 * sin]);
    f64::from(sample_ucs(&rgb).hue).to_degrees()
}

/// Mixer bands whose half-node-width sections intersect the advice's clockwise
/// wheel range. Comparing in UCS keeps the selection on the colour strip axis.
pub fn bands_covering_wheel_range(range: [f64; 2], hue_shift: f32) -> impl Iterator<Item = Band> {
    let start = wheel_to_ucs(range[0]);
    let width = (wheel_to_ucs(range[1]) - start).rem_euclid(360.0);
    let middle = start + width / 2.0;
    Band::ALL.into_iter().filter(move |&band| {
        let centre = f64::from(node_hue(band as usize, hue_shift)).to_degrees();
        lx_chroma::ang_diff(centre, middle).abs() <= (width + NODE_SPACING_DEG) / 2.0
    })
}

/// Native hue delta that moves the current band centre by the requested
/// ChromaScope wheel angle. Solve on the same reference used for band selection.
pub fn wheel_hue_delta(band: Band, hue_shift: f32, current: f64, delta: f64) -> f64 {
    let centre = f64::from(node_hue(band as usize, hue_shift)).to_degrees() + current;
    let wheel = ucs_to_wheel(centre);
    lx_chroma::ang_diff(wheel_to_ucs(wheel + delta), centre)
}

fn ucs_to_wheel(hue: f64) -> f64 {
    let start = wheel_to_ucs(0.0);
    let goal = (hue - start).rem_euclid(360.0);
    let mut lo = 0.0;
    let mut hi = 360.0;
    for _ in 0..26 {
        let mid = (lo + hi) / 2.0;
        if (wheel_to_ucs(mid) - start).rem_euclid(360.0) < goal {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

/// Native saturation-node delta for a relative change in saturation at the
/// centre, before darktable's gamut mapping and chroma-dependent filtering.
pub fn relative_saturation_delta(current: f64, relative: f64) -> f64 {
    // colorequal.c:95,1113 applies 1 + SAT_EFFECT * (node - 1) with SAT_EFFECT = 2.
    relative * (current - 0.5).max(0.0)
}

pub fn native_value(loaded: f64, semantic: f64, spec: &MixerSpec) -> f64 {
    (loaded + spec.gain * semantic).clamp(spec.native_min, spec.native_max)
}

/// `(module, field, default)` for the baseline, including `hue_shift` (read, never written).
pub fn baseline_keys() -> Vec<(&'static str, &'static str, f64)> {
    let mut keys: Vec<_> = IDS.iter().map(|id| {
        let s = spec(*id);
        ("colorequal", s.field, s.native_default)
    }).collect();
    keys.push(("colorequal", "hue_shift", 0.0));
    keys
}

/// Equal weights on cyan and blue. Used when `sky` has no coloured probe.
pub fn sky_fallback_weights() -> [f64; 8] {
    let mut w = [0.0; 8];
    w[Band::Cyan as usize] = 0.5;
    w[Band::Blue as usize] = 0.5;
    w
}

/// Gesture weights for one sampled hue.
///
/// `full` is [`band_weights`] at that hue: the diagnostic basis, negative lobes
/// included. The colorequal curve there is `c(h) = Σ b_i(h) · v_i` with
/// `b(h) = full`. A gesture of size `d` must move that curve by `d`, i.e.
/// `Σ b_i · Δv_i = d`, while only the bands the colour actually sits in should
/// move, and only in the drag direction.
///
/// Keep `b_i` when `b_i ≥ KEEP_MIN` (positive, and at least a tenth of a pure
/// node). If more than three qualify, keep the three strongest. Set
/// `Δv_i = w_i · d` with `w_i = α · b_i` on those bands and `0` elsewhere, and
/// choose `α = 1 / Σ_{kept} b_i²`. Then `Σ b_i · w_i = 1`, so the curve moves
/// by `d`. Dropped lobes, including the negative ones, contribute nothing
/// because those nodes are left unchanged, and that is already in `α`.
///
/// This is not "make the kept weights sum to 1". At a cyan/blue midpoint the
/// two kept basis weights sum to about 1.20 and `α` is about 1.40, so each
/// gesture weight is about 0.84. Dividing by the sum instead would move the
/// curve by only about `0.60 · d`.
pub fn edit_weights(full: [f64; 8]) -> [f64; 8] {
    let mut order: Vec<usize> = (0..8).filter(|&i| full[i] >= KEEP_MIN).collect();
    order.sort_by(|&a, &b| full[b].partial_cmp(&full[a]).unwrap_or(std::cmp::Ordering::Equal));
    order.truncate(3);
    let mut kept = [0.0; 8];
    let mut denom = 0.0;
    for i in order {
        kept[i] = full[i];
        denom += full[i] * full[i];
    }
    if denom < 1.0e-18 {
        return [0.0; 8];
    }
    let alpha = 1.0 / denom;
    kept.map(|w| w * alpha)
}

/// Change in the colorequal curve at `hue` when node `i` moves by `weights[i] * d`.
/// For [`edit_weights`] of the basis at this hue, the result is `d`.
pub fn curve_delta(hue: f32, hue_shift_deg: f32, weights: &[f64; 8], d: f64) -> f64 {
    let basis = band_weights(hue, hue_shift_deg);
    d * basis.iter().zip(weights).map(|(b, w)| b * w).sum::<f64>()
}

#[derive(Clone, Copy, Debug)]
pub struct UcsSample {
    /// UCS hue in radians, `atan2(V, U)`, in (−π, π].
    pub hue: f32,
    /// UCS JCH chroma (`JCH[1]`).
    pub chroma: f32,
}

/// Linear Rec.2020 (the preview frame) → the hue `colorequal` interpolates.
///
/// `input_matrix = XYZ_D50_to_D65_CAT16 × work matrix_in` (`colorequal.c:1005`,
/// CAT16 at `chromatic_adaptation.h:375-378`, Rec.2020 `matrix_in` from the
/// s4 work-profile dump). White is the module default: `exp2(white_level)` with
/// `white_level` 1 → Y = 2 (`colorequal.c:1789, 922`).
pub fn sample_ucs(rgb: &[f32]) -> UcsSample {
    let m = work_to_xyz();
    let (r, g, b) = (rgb[0], rgb[1], rgb[2]);
    let mut xyz = [0.0_f32; 3];
    for i in 0..3 {
        xyz[i] = m[i][0] * r + m[i][1] * g + m[i][2] * b;
    }
    let (hue, chroma) = jch_hue_chroma(xyz);
    UcsSample { hue, chroma }
}

/// OKLab chroma `hypot(a, b)` of a linear Rec.2020 preview pixel.
/// `lx-chroma` supplies the conversion; this crate does not modify it.
pub fn oklab_chroma(rgb: &[f32]) -> f32 {
    let lab = lx_chroma::colour::linear_rec2020_to_oklab([rgb[0], rgb[1], rgb[2]]);
    let (a, b) = (f64::from(lab[1]), f64::from(lab[2]));
    (a * a + b * b).sqrt() as f32
}

/// True when the pixel's OKLab chroma is at least [`chroma_threshold`].
pub fn has_colour(rgb: &[f32]) -> bool {
    oklab_chroma(rgb) >= chroma_threshold()
}

/// Full eight-node basis at `hue` (radians, atan2 range). Diagnostic: a gesture
/// applies [`edit_weights`] of this, not the vector itself. `hue_shift_deg` is
/// `colorequal.hue_shift` (degrees); 0 is the module default.
pub fn band_weights(hue: f32, hue_shift_deg: f32) -> [f64; 8] {
    let phi = phi(hue, hue_shift_deg);
    let inv = inverse(hue_shift_deg);
    let mut w = [0.0; 8];
    for i in 0..8 {
        let mut sum = 0.0;
        for k in 0..8 {
            sum += inv[i][k] * phi[k];
        }
        w[i] = sum;
    }
    w
}

/// How far a pixel at `hue` moves, relative to the gesture, under locked gesture
/// weights. This is `Σ b_i(hue) · w_i` on the 512-step basis LUT (`LUT_ELEM`),
/// clamped to 0..=1. For [`edit_weights`] it is 1 at the locked hue, because
/// those weights were scaled so the dot with the basis there is 1. It is not
/// divided by `‖w‖²`: that normalisation belonged to the unscaled basis.
pub fn range_response(hue: f32, locked: &[f64; 8]) -> f64 {
    if locked.iter().all(|w| *w == 0.0) {
        return 0.0;
    }
    let row = basis_lut_row(hue);
    let dot: f64 = row.iter().zip(locked).map(|(b, w)| b * w).sum();
    dot.clamp(0.0, 1.0)
}

/// UCS hue of node `k` wrapped into the atan2 range, at the given shift.
pub fn node_hue(k: usize, hue_shift_deg: f32) -> f32 {
    wrap_pi(node_rad(k, hue_shift_deg))
}

/// Short-arc midpoint between node `k` and the next node (wraps magenta → red).
pub fn midpoint_hue(k: usize, hue_shift_deg: f32) -> f32 {
    let a = node_rad(k, hue_shift_deg);
    let b = node_rad((k + 1) % 8, hue_shift_deg);
    wrap_pi((a.sin() + b.sin()).atan2(a.cos() + b.cos()))
}

fn wrap_pi(rad: f32) -> f32 {
    rad.sin().atan2(rad.cos())
}

fn node_rad(k: usize, hue_shift_deg: f32) -> f32 {
    // _get_hue_node: deg2rad(k * 360/8 + hue_shift + ANGLE_SHIFT).
    ((k as f32) * 360.0 / 8.0 + hue_shift_deg + 20.0).to_radians()
}

fn smoothing() -> f32 {
    std::f32::consts::PI
}

fn terms() -> i32 {
    (3.0 * smoothing().sqrt()).ceil() as i32
}

fn cosine_coeff(l: f32, c: f32) -> f32 {
    (-l * l / c).exp()
}

fn kernel(hue: f32, node: f32) -> f32 {
    let c = smoothing();
    let m = terms();
    let mut acc = 0.0_f32;
    for l in 0..m {
        let lf = l as f32;
        acc += cosine_coeff(lf, c) * (lf * (hue - node).abs()).cos();
    }
    acc.exp()
}

fn phi(hue: f32, shift: f32) -> [f64; 8] {
    let mut p = [0.0; 8];
    for k in 0..8 {
        p[k] = f64::from(kernel(hue, node_rad(k, shift)));
    }
    p
}

fn system(shift: f32) -> [[f64; 8]; 8] {
    let nodes: [f32; 8] = std::array::from_fn(|k| node_rad(k, shift));
    let mut a = [[0.0; 8]; 8];
    for i in 0..8 {
        for j in 0..8 {
            a[i][j] = f64::from(kernel(nodes[i], nodes[j]));
        }
    }
    a
}

fn solve(mut a: [[f64; 8]; 8], mut b: [f64; 8]) -> [f64; 8] {
    for col in 0..8 {
        let mut pivot = col;
        for row in (col + 1)..8 {
            if a[row][col].abs() > a[pivot][col].abs() {
                pivot = row;
            }
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        let div = a[col][col];
        for row in (col + 1)..8 {
            let factor = a[row][col] / div;
            for k in col..8 {
                a[row][k] -= factor * a[col][k];
            }
            b[row] -= factor * b[col];
        }
    }
    let mut x = [0.0; 8];
    for col in (0..8).rev() {
        let mut sum = b[col];
        for k in (col + 1)..8 {
            sum -= a[col][k] * x[k];
        }
        x[col] = sum / a[col][col];
    }
    x
}

fn inverse(shift: f32) -> [[f64; 8]; 8] {
    if shift == 0.0 {
        static CACHED: OnceLock<[[f64; 8]; 8]> = OnceLock::new();
        return *CACHED.get_or_init(|| inverse_of(0.0));
    }
    inverse_of(shift)
}

fn inverse_of(shift: f32) -> [[f64; 8]; 8] {
    let a = system(shift);
    let mut inv = [[0.0; 8]; 8];
    for col in 0..8 {
        let mut e = [0.0; 8];
        e[col] = 1.0;
        let x = solve(a, e);
        for row in 0..8 {
            inv[row][col] = x[row];
        }
    }
    inv
}

fn basis_lut_row(hue: f32) -> [f64; 8] {
    const N: usize = 512;
    static LUT: OnceLock<Box<[[f64; 8]; N]>> = OnceLock::new();
    let lut = LUT.get_or_init(|| {
        let mut table = Box::new([[0.0; 8]; N]);
        let pi = f64::from(std::f32::consts::PI);
        for (i, row) in table.iter_mut().enumerate() {
            // Same sample angles as the LUT (`colorequal.c:1692`): i * 360/512 − 180 degrees.
            let h = (i as f64) * (2.0 * pi) / (N as f64) - pi;
            *row = band_weights(h as f32, 0.0);
        }
        table
    });
    let pi = f64::from(std::f32::consts::PI);
    let x = (N as f64) * (f64::from(hue) + pi) / (2.0 * pi);
    let i = x.round().rem_euclid(N as f64) as usize % N;
    lut[i]
}

fn work_to_xyz() -> &'static [[f32; 3]; 3] {
    static M: OnceLock<[[f32; 3]; 3]> = OnceLock::new();
    M.get_or_init(|| {
        // chromatic_adaptation.h:375-378, rows of XYZ_D50_to_D65_CAT16.
        let cat = [
            [9.894_662_54e-1_f32, -4.003_046_26e-2, 4.405_303_17e-2],
            [-5.405_187_33e-3, 1.006_660_69, -1.755_519_55e-3],
            [-4.039_209_92e-4, 1.507_680_30e-2, 1.302_102_11],
        ];
        // Linear Rec.2020 matrix_in, rows, RGB → XYZ D50 (work profile dump).
        let rgb = [
            [0.673_474_8_f32, 0.165_675_46, 0.125_049_73],
            [0.279_040_55, 0.675_347_3, 0.045_612_1],
            [-0.001_932_709_7, 0.029_981_442, 0.796_851_3],
        ];
        let mut out = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                out[i][j] = cat[i][0] * rgb[0][j] + cat[i][1] * rgb[1][j] + cat[i][2] * rgb[2][j];
            }
        }
        out
    })
}

fn y_to_lstar(y: f32) -> f32 {
    const RANGE: f32 = 2.098_883_786_377;
    let y_hat = y.max(0.0).powf(0.631_651_345_306_265);
    RANGE * y_hat / (y_hat + 1.124_267_737_493_57)
}

fn l_white() -> f32 {
    // Y_to_dt_UCS_L_star(exp2f(1)).
    static W: OnceLock<f32> = OnceLock::new();
    *W.get_or_init(|| y_to_lstar(2.0))
}

fn jch_hue_chroma(xyz: [f32; 3]) -> (f32, f32) {
    let xyz = [xyz[0].max(0.0), xyz[1].max(0.0), xyz[2].max(0.0)];
    let sum = xyz[0] + xyz[1] + xyz[2];
    let (x, y, big_y) = if sum > 0.0 {
        (xyz[0] / sum, xyz[1] / sum, xyz[1])
    } else {
        (0.312_71, 0.329_02, xyz[1])
    };
    let (u, v) = xy_to_uv(x, y);
    let l = y_to_lstar(big_y);
    let m2 = u * u + v * v;
    let chroma = 15.932_993_652_962_535 * l.powf(0.652_399_752_473_801_8) * m2.powf(0.600_755_701_750_849_1) / l_white();
    (v.atan2(u), chroma)
}

fn xy_to_uv(x: f32, y: f32) -> (f32, f32) {
    let x_factors = [-0.783_941_002_840_055_f32, 0.745_273_540_913_283, 0.318_707_282_433_486];
    let y_factors = [0.277_512_987_809_202, -0.205_375_866_083_878, 2.167_436_927_321_58];
    let offsets = [0.153_836_578_598_858, -0.165_478_376_301_988, 0.291_320_554_395_942];
    let mut uvd = [0.0; 3];
    for c in 0..3 {
        uvd[c] = x_factors[c] * x + y_factors[c] * y + offsets[c];
    }
    let div = if uvd[2] >= 0.0 {
        uvd[2].max(f32::MIN_POSITIVE)
    } else {
        uvd[2].min(-f32::MIN_POSITIVE)
    };
    uvd[0] /= div;
    uvd[1] /= div;
    let factors = [1.396_562_256_67_f32, 1.451_395_428_7];
    let half = [1.492_173_529_29, 1.524_886_379_14];
    let mut star = [0.0; 2];
    for c in 0..2 {
        star[c] = factors[c] * uvd[c] / (uvd[c].abs() + half[c]);
    }
    let up = -1.124_983_854_323_892 * star[0] - 0.980_483_721_769_325 * star[1];
    let vp = 1.863_233_150_986_72 * star[0] + 1.971_853_092_390_862 * star[1];
    (up, vp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advice_hue_delta_uses_wheel_degrees_and_the_current_node() {
        for (band, current, delta) in [
            (Band::Red, 18.0, 18.0),
            (Band::Red, 0.0, -29.5),
            (Band::Magenta, 20.0, 25.0),
        ] {
            let centre = f64::from(node_hue(band as usize, 0.0)).to_degrees() + current;
            let native_delta = wheel_hue_delta(band, 0.0, current, delta);
            let after = ucs_to_wheel(centre + native_delta);
            assert!(lx_chroma::ang_diff(after, ucs_to_wheel(centre) + delta).abs() < 1e-3);
        }
        assert_eq!(bands_covering_wheel_range([350.0, 10.0], 0.0).collect::<Vec<_>>(), [Band::Red]);
    }

    fn dominant(w: &[f64; 8]) -> Vec<usize> {
        let mut idx: Vec<usize> = (0..8).filter(|&i| w[i].abs() >= 0.05).collect();
        idx.sort_by(|&a, &b| w[b].abs().partial_cmp(&w[a].abs()).unwrap());
        idx
    }

    #[test]
    fn pure_node_is_one_band_and_weights_sum_to_one() {
        for k in 0..8 {
            let w = band_weights(node_hue(k, 0.0), 0.0);
            let sum: f64 = w.iter().sum();
            assert!((w[k] - 1.0).abs() < 1e-5, "node {k} weight {} sum {sum}", w[k]);
            assert!(w.iter().enumerate().all(|(i, v)| i == k || v.abs() < 1e-5), "{w:?}");
            assert!((sum - 1.0).abs() < 1e-5, "sum {sum}");
        }
    }

    #[test]
    fn midpoints_split_two_bands_and_magenta_wraps_to_red() {
        // Smoothing π is not a tent map. Measured at every midpoint (a circulant
        // rotation): ~0.598 on each neighbour, then −0.127, +0.036, −0.007.
        // The two neighbours are the bands that move. The negative lobes are the
        // basis, so a drag nudges the next bands the other way. Weights sum to 1.
        let lobe = [0.597_677, 0.597_677, -0.127_041, 0.036_045, -0.007_413, -0.007_413, 0.036_045, -0.127_041];
        for k in 0..8 {
            let w = band_weights(midpoint_hue(k, 0.0), 0.0);
            let sum: f64 = w.iter().sum();
            assert!((sum - 1.0).abs() < 2e-3, "mid {k} sum {sum}");
            for step in 0..8 {
                let got = w[(k + step) % 8];
                assert!((got - lobe[step]).abs() < 2e-3, "mid {k} step {step}: {got} vs {}", lobe[step]);
            }
        }
        let wrap = band_weights(midpoint_hue(7, 0.0), 0.0);
        assert!(wrap[7] > 0.5 && wrap[0] > 0.5, "magenta/red {wrap:?}");
    }

    #[test]
    fn circle_support_and_sum() {
        let mut max_support = 0;
        let mut min_sum = f64::MAX;
        let mut max_sum = f64::MIN;
        for i in 0..360 {
            let hue = -std::f32::consts::PI + (i as f32) * std::f32::consts::TAU / 360.0;
            let w = band_weights(hue, 0.0);
            let sum: f64 = w.iter().sum();
            min_sum = min_sum.min(sum);
            max_sum = max_sum.max(sum);
            max_support = max_support.max(dominant(&w).len());
        }
        assert_eq!(max_support, 4, "max bands ≥ 0.05");
        assert!((min_sum - 1.0).abs() < 2e-3 && (max_sum - 1.0).abs() < 2e-3, "sum {min_sum}..{max_sum}");
        eprintln!(
            "BASIS sum {min_sum:.6}..{max_sum:.6}, max bands ≥ 0.05: {max_support}, CHROMA_MIN={:.6}",
            chroma_threshold()
        );
    }

    #[test]
    fn chroma_gate_is_oklab_and_rejects_grey() {
        assert!((chroma_threshold() - OKLAB_CHROMA_MIN).abs() < 1e-6);
        let grey = oklab_chroma(&[0.2, 0.2, 0.2]);
        let near = oklab_chroma(&[0.19, 0.19, 0.20]);
        let fabric = oklab_chroma(&[0.45, 0.08, 0.12]);
        assert!(grey < OKLAB_CHROMA_MIN, "grey {grey}");
        assert!(near < OKLAB_CHROMA_MIN, "near-neutral {near}");
        assert!(fabric > OKLAB_CHROMA_MIN * 2.0, "saturated {fabric}");
        assert!(!has_colour(&[0.2, 0.2, 0.2]));
        assert!(!has_colour(&[0.19, 0.19, 0.20]));
        assert!(has_colour(&[0.45, 0.08, 0.12]));
        eprintln!("OKLAB grey {grey:.4} near {near:.4} fabric {fabric:.4} gate {OKLAB_CHROMA_MIN:.4}");
    }

    #[test]
    fn mid_hue_sky_keeps_two_bands_and_the_curve_moves_by_d() {
        let mut max_kept = 0;
        for i in 0..3600 {
            let hue = -std::f32::consts::PI + (i as f32) * std::f32::consts::TAU / 3600.0;
            let full = band_weights(hue, 0.0);
            let edit = edit_weights(full);
            let kept = edit.iter().filter(|w| **w > 0.0).count();
            max_kept = max_kept.max(kept);
            assert!((1..=3).contains(&kept), "hue {hue} kept {kept} full {full:?} edit {edit:?}");
            assert!(edit.iter().all(|w| *w >= 0.0), "{edit:?}");
            for (e, f) in edit.iter().zip(full) {
                if f < KEEP_MIN {
                    assert_eq!(*e, 0.0, "dropped lobe survived: {edit:?}");
                }
            }
            let curve = curve_delta(hue, 0.0, &edit, 1.0);
            assert!((curve - 1.0).abs() < 1e-9, "curve {curve} at {hue}");
        }

        // Halfway from cyan to blue: a mid sky hue. The diagnostic basis still
        // carries the negative lobe; the gesture does not.
        let hue = midpoint_hue(Band::Cyan as usize, 0.0);
        let full = band_weights(hue, 0.0);
        let edit = edit_weights(full);
        let kept = edit.iter().filter(|w| **w > 0.0).count();
        assert!(kept <= 2, "sky midpoint kept {kept} edit {edit:?} full {full:?}");
        assert!(edit[Band::Cyan as usize] > 0.0 && edit[Band::Blue as usize] > 0.0, "{edit:?}");
        assert!(edit.iter().enumerate().all(|(i, w)| *w == 0.0 || i == Band::Cyan as usize || i == Band::Blue as usize));
        assert!(full.iter().any(|w| *w < -0.05), "diagnostic basis lost its negative lobe: {full:?}");
        let sum: f64 = edit.iter().sum();
        assert!(sum > 1.05, "midpoint was sum-normalised ({sum}); the scale is the basis dot product");
        let d = 40.0;
        let delta = curve_delta(hue, 0.0, &edit, d);
        assert!((delta - d).abs() < 1e-4, "curve moved {delta}, gesture {d}");
        let response = range_response(hue, &edit);
        assert!((response - 1.0).abs() < 0.02, "range highlight at the locked hue {response}");

        // A real linear Rec.2020 pixel whose UCS hue sits between cyan and blue.
        let mut found = false;
        for g in 0..24 {
            for b in 0..24 {
                let rgb = [0.04_f32, 0.05 + g as f32 / 24.0, 0.20 + b as f32 / 24.0];
                if !has_colour(&rgb) {
                    continue;
                }
                let sample = sample_ucs(&rgb);
                let full = band_weights(sample.hue, 0.0);
                if full[Band::Cyan as usize] < KEEP_MIN || full[Band::Blue as usize] < KEEP_MIN {
                    continue;
                }
                let edit = edit_weights(full);
                let n = edit.iter().filter(|w| **w > 0.0).count();
                assert!(n <= 2, "synthetic sky kept {n} rgb {rgb:?} edit {edit:?}");
                assert!(edit.iter().all(|w| *w >= 0.0));
                let moved = curve_delta(sample.hue, 0.0, &edit, d);
                assert!((moved - d).abs() < 1e-4, "synthetic curve {moved}");
                eprintln!(
                    "synthetic sky rgb {rgb:?} hue {:.4} chroma {:.4} edit {edit:?} full {full:?}",
                    sample.hue,
                    oklab_chroma(&rgb)
                );
                found = true;
                break;
            }
            if found {
                break;
            }
        }
        assert!(found, "no synthetic mid-hue sky pixel above the OKLab gate");
        eprintln!("sky midpoint edit {edit:?} sum {sum:.4} max kept on circle {max_kept}");
    }

    #[test]
    fn transfers_are_monotonic_exact_at_zero_and_clamped() {
        for id in IDS {
            let s = spec(id);
            let mut prev = f64::MIN;
            for i in 0..=20 {
                let v = s.min + (s.max - s.min) * i as f64 / 20.0;
                let n = native_value(s.native_default, v, &s);
                assert!(n >= prev, "{} {v} → {n}", s.key);
                assert!((s.native_min..=s.native_max).contains(&n));
                prev = n;
            }
            assert_eq!(native_value(s.native_default, 0.0, &s), s.native_default);
        }
        let sat = spec(MixerId::new(Band::Blue, MixerChannel::Sat));
        assert!((native_value(1.0, 100.0, &sat) - 2.0).abs() < 1e-12);
        assert!((native_value(1.0, -100.0, &sat) - 0.0).abs() < 1e-12);
        let hue = spec(MixerId::new(Band::Blue, MixerChannel::Hue));
        // +100 is the full distance to the next node, -100 to the previous one.
        assert!((native_value(0.0, 100.0, &hue) - 45.0).abs() < 1e-12);
        assert!((native_value(0.0, -100.0, &hue) + 45.0).abs() < 1e-12);
        assert!((native_value(0.0, 12.0, &hue) - 5.4).abs() < 1e-12);
        assert_eq!((hue.min, hue.max), (-100.0, 100.0));
        for k in 0..8 {
            let next = (node_hue((k + 1) % 8, 0.0) - node_hue(k, 0.0)).rem_euclid(std::f32::consts::TAU).to_degrees();
            let prev = (node_hue(k, 0.0) - node_hue((k + 7) % 8, 0.0)).rem_euclid(std::f32::consts::TAU).to_degrees();
            assert!((f64::from(next) - hue_shift_degrees(100.0)).abs() < 1e-3, "node {k} next {next}");
            assert!((f64::from(prev) + hue_shift_degrees(-100.0)).abs() < 1e-3, "node {k} prev {prev}");
        }
    }
}
