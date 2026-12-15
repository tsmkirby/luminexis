use lx_core::ImageF32;
use lx_semantic::ControlId;

const MID_GREY: f32 = 0.18;

// Native tone-equalizer EV is relative to 1.0 (CONTROLS.md calibration).
// Split deep blacks/blacks at -5.5 and highlights/whites at -1.5.
// Exposure covers middle grey between the shadow and highlight regions.
// Its upper boundary is halfway in EV from middle grey to the -2 EV band.
const BLACKS_EDGE: f32 = 0.022097087;
const SHADOWS_EDGE: f32 = 0.125;
const HIGHLIGHTS_EDGE: f32 = 0.21213204;
const WHITES_EDGE: f32 = 0.35355338;

/// The strip and photo probe share the same tone boundaries in scene EV.
pub const TONE_CONTROLS: [ControlId; 5] = [
    ControlId::Blacks, ControlId::Shadows, ControlId::Exposure, ControlId::Highlights, ControlId::Whites,
];

pub fn tone_position(y: f32) -> f32 {
    (((y.max(0.0) / MID_GREY).log2() + 8.0) / 11.2).clamp(0.0, 1.0)
}

pub fn tone_edges() -> [f32; 6] {
    [0.0, tone_position(BLACKS_EDGE), tone_position(SHADOWS_EDGE),
        tone_position(HIGHLIGHTS_EDGE), tone_position(WHITES_EDGE), 1.0]
}

pub fn luma(rgb: &[f32]) -> f32 {
    0.2627 * rgb[0] + 0.6780 * rgb[1] + 0.0593 * rgb[2]
}

pub fn tone_control(y: f32) -> ControlId {
    if y < BLACKS_EDGE {
        ControlId::Blacks
    } else if y < SHADOWS_EDGE {
        ControlId::Shadows
    } else if y < HIGHLIGHTS_EDGE {
        ControlId::Exposure
    } else if y < WHITES_EDGE {
        ControlId::Highlights
    } else {
        ControlId::Whites
    }
}

pub fn pixel(frame: &ImageF32, (x, y): (u32, u32)) -> &[f32] {
    let i = (y as usize * frame.w as usize + x as usize) * frame.channels as usize;
    &frame.data[i..i + 3]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Probe {
    pub control: ControlId,
    pub ev: f32,
    pub hue: &'static str,
    pub high_clip: bool,
    pub low_clip: bool,
}

impl Probe {
    pub fn read(rgb: &[f32]) -> Self {
        let y = luma(rgb);
        Self {
            control: tone_control(y),
            ev: (y.max(0.0) / MID_GREY).log2(),
            hue: hue_band(rgb),
            high_clip: rgb.iter().any(|&c| c >= 1.0),
            low_clip: rgb.iter().any(|&c| c <= 0.0),
        }
    }
}

fn hue_band(rgb: &[f32]) -> &'static str {
    let [r, g, b] = [rgb[0], rgb[1], rgb[2]];
    let high = r.max(g).max(b);
    let chroma = high - r.min(g).min(b);
    if high <= 0.0 || chroma < 0.05 * high {
        return "Neutral";
    }
    let sector = if high == r {
        (g - b) / chroma
    } else if high == g {
        (b - r) / chroma + 2.0
    } else {
        (r - g) / chroma + 4.0
    };
    let hue = (sector * 60.0).rem_euclid(360.0);
    match hue {
        h if !(15.0..330.0).contains(&h) => "Red",
        h if h < 45.0 => "Orange",
        h if h < 90.0 => "Yellow",
        h if h < 150.0 => "Green",
        h if h < 210.0 => "Aqua",
        h if h < 255.0 => "Blue",
        h if h < 285.0 => "Purple",
        _ => "Magenta",
    }
}
