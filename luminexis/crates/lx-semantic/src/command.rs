//! Deterministic command-bar parser. No fuzzy matching, no network, no model.
//! Grammar (case-insensitive): `<control> <number>`; a number with an explicit `+`/`-` sign is relative,
//! an unsigned number or one written `=n` / `to n` is absolute. `warmer`/`cooler`/`brighter`/`darker`
//! (+ optional amount), `more|less <control>`, `reset [control|all|wb]`, WB preset names, else `Search`.

use crate::mixer::{Band, MixerChannel};
use crate::wb::{PRESETS, WbMenu, WbPreset};
use crate::{ControlId, SPECS, spec};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Absolute(f64),
    Relative(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Set { control: ControlId, value: Value },
    /// One Color Mixer band, e.g. `blue saturation -20`.
    SetMixer { band: Band, channel: MixerChannel, value: Value },
    /// `sky` — the caller splits `value` across the probe colour's bands.
    Sky { channel: MixerChannel, value: Value },
    Preset(WbPreset),
    Reset(ControlId),
    ResetWb,
    ResetAll,
    /// Unrecognised text; the caller treats it as a search over controls and help.
    Search(String),
}

fn control_by_word(w: &str) -> Option<ControlId> {
    let w = w.trim_start_matches("basic.");
    SPECS.iter().find(|s| s.label.eq_ignore_ascii_case(w)).map(|s| s.id).or(match w {
        "temperature" | "temp" | "kelvin" => Some(ControlId::Temp),
        "exp" | "ev" => Some(ControlId::Exposure),
        "highlight" | "hilights" => Some(ControlId::Highlights),
        "shadow" => Some(ControlId::Shadows),
        "white" => Some(ControlId::Whites),
        "black" => Some(ControlId::Blacks),
        "sat" | "saturate" => Some(ControlId::Saturation),
        "vib" => Some(ControlId::Vibrance),
        _ => None,
    })
}

fn preset_by_words(s: &str) -> Option<WbPreset> {
    let s = s.trim_start_matches("wb ").trim_start_matches("white balance ").trim();
    match s {
        "as shot" | "as-shot" | "asshot" | "camera" => return Some(WbPreset::AsShot),
        "auto" | "auto wb" => return Some(WbPreset::Auto),
        "daylight" => return Some(WbPreset::D65),
        "tungsten" | "incandescent" => return Some(WbPreset::A),
        "fluorescent" => return Some(WbPreset::F2),
        _ => {}
    }
    PRESETS.iter().find(|p| {
        let l = p.label().to_ascii_lowercase();
        l == s
            || l.split(' ').next() == Some(s)
                && s.len() >= 2
                && **p != WbPreset::AsShot
                && **p != WbPreset::Auto
    }).cloned()
}

/// A camera preset from the loaded image's menu, matched on its data-file name (`wb_presets.json` lower-cases
/// nothing but the menu label, so both spellings are accepted). The camera's own row wins over our illuminant
/// aliases: with a Nikon loaded, "daylight" is the camera's Direct Sunlight, exactly as darktable's menu shows it.
fn menu_by_words<'a>(s: &str, menu: &'a WbMenu) -> Option<WbPreset> {
    let s = s.trim_start_matches("wb ").trim_start_matches("white balance ").trim();
    let wanted = s.trim_start_matches("camera ").trim();
    menu.choices().iter().find_map(|choice| {
        let preset = match &choice.preset {
            WbPreset::Camera(wb) => {
                let name = wb.name.as_str();
                (name == wanted || name.replace("direct sunlight", "daylight") == wanted
                    || wb.label.eq_ignore_ascii_case(wanted))
                .then(|| choice.preset.clone())
            }
            // "camera reference" is only reachable with the explicit prefix, so a bare illuminant name keeps
            // meaning the illuminant.
            WbPreset::CameraReference { .. } => (wanted == "reference").then(|| choice.preset.clone()),
            _ => None,
        };
        preset
    })
}

/// `parse_command`, with the loaded image's camera presets resolved first. The caller passes
/// `SemanticState::wb_menu`; without a camera menu this is exactly [`parse_command`].
pub fn parse_command_for(input: &str, menu: &WbMenu) -> Command {
    let lower = input.trim().to_ascii_lowercase();
    if let Some(preset) = menu_by_words(&lower, menu) {
        return Command::Preset(preset);
    }
    parse_command(input)
}

fn band_word(w: &str) -> Option<Band> {
    Some(match w {
        "red" => Band::Red,
        "orange" => Band::Orange,
        "yellow" => Band::Yellow,
        "green" => Band::Green,
        "cyan" | "aqua" => Band::Cyan,
        "blue" => Band::Blue,
        "lavender" | "purple" => Band::Lavender,
        "magenta" => Band::Magenta,
        _ => return None,
    })
}

fn channel_word(w: &str) -> Option<MixerChannel> {
    Some(match w {
        "hue" => MixerChannel::Hue,
        "saturation" | "sat" => MixerChannel::Sat,
        "luminance" | "lum" | "brightness" | "bright" => MixerChannel::Lum,
        _ => return None,
    })
}

/// `<band|sky> <hue|saturation|luminance> <number>`. `aqua` is cyan and `purple` is lavender.
fn parse_mixer(toks: &[&str]) -> Option<Command> {
    let [name, channel, number] = toks else { return None };
    let channel = channel_word(channel)?;
    let value = parse_number(number)?;
    if *name == "sky" {
        return Some(Command::Sky { channel, value });
    }
    Some(Command::SetMixer { band: band_word(name)?, channel, value })
}

fn parse_number(tok: &str) -> Option<Value> {
    let t = tok.trim_end_matches(['%', 'k']);
    if let Some(rest) = t.strip_prefix('=') {
        return rest.parse().ok().map(Value::Absolute);
    }
    let v: f64 = t.parse().ok()?;
    if !v.is_finite() {
        return None;
    }
    if t.starts_with('+') || t.starts_with('-') { Some(Value::Relative(v)) } else { Some(Value::Absolute(v)) }
}

pub fn parse_command(input: &str) -> Command {
    let lower = input.trim().to_ascii_lowercase();
    let search = || Command::Search(input.trim().to_string());
    if lower.is_empty() {
        return search();
    }
    let toks: Vec<&str> = lower.split_whitespace().collect();

    if let Some(cmd) = parse_mixer(&toks) {
        return cmd;
    }
    if toks[0] == "reset" {
        return match toks.get(1).copied() {
            None | Some("all") => Command::ResetAll,
            Some("wb") | Some("white") => Command::ResetWb,
            Some(w) => control_by_word(w).map(Command::Reset).unwrap_or_else(search),
        };
    }
    if let Some(p) = preset_by_words(&lower) {
        return Command::Preset(p);
    }
    let amount = |i: usize| match toks.get(i) {
        None => Some(None),
        Some(t) => t.trim_start_matches(['+', '-']).trim_end_matches('%').parse::<f64>().ok().filter(|v| v.is_finite()).map(Some),
    };
    let alias = |c: ControlId, sign: f64| match amount(1) {
        Some(a) if toks.len() <= 2 => Command::Set {
            control: c,
            value: Value::Relative(sign * a.unwrap_or(spec(c).strip_step * if c == ControlId::Exposure { 0.6 } else { 1.0 })),
        },
        _ => search(),
    };
    match toks[0] {
        "warmer" => return alias(ControlId::Temp, 1.0),
        "cooler" | "colder" => return alias(ControlId::Temp, -1.0),
        "brighter" | "lighter" => return alias(ControlId::Exposure, 1.0),
        "darker" => return alias(ControlId::Exposure, -1.0),
        "more" | "less" if toks.len() == 2 => {
            return match control_by_word(toks[1]) {
                Some(c) => Command::Set {
                    control: c,
                    value: Value::Relative(if toks[0] == "more" { 1.0 } else { -1.0 } * spec(c).strip_step),
                },
                None => search(),
            };
        }
        _ => {}
    }
    // "<control> [to|=] <number>"
    let (name, rest) = match toks.as_slice() {
        [n, "to", v] | [n, "=", v] => (*n, Some(format!("={v}"))),
        [n, v] => (*n, Some(v.to_string())),
        _ => return search(),
    };
    match (control_by_word(name), rest.as_deref().and_then(parse_number)) {
        (Some(control), Some(value)) => Command::Set { control, value },
        _ => search(),
    }
}
