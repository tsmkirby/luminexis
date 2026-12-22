// SPDX-License-Identifier: GPL-2.0-or-later
// Derived from Exiv2 0.28.9 pentaxmn_int.cpp by the Exiv2 authors.

use super::{format_float, PrintError, Value, ValueError};

pub(super) fn print(printer: &'static str, value: &Value) -> Result<Vec<u8>, PrintError> {
    let int = |index| Ok::<_, ValueError>(value.to_int64(index)?.value);
    let float = |value: f32, precision| format_float(f64::from(value), precision);
    let printed = match printer {
        "printVersion" | "printResolution" => {
            let mut text = value.to_string()?.into_owned();
            let separator = if printer == "printVersion" {
                b'.'
            } else {
                b'x'
            };
            for byte in &mut text {
                if *byte == b' ' {
                    *byte = separator;
                }
            }
            return Ok(text);
        }
        "printDate" => format!(
            "{}:{:02}:{:02}",
            (i64::from(int(0)? as u16) << 8) + int(1)?,
            int(2)?,
            int(3)?
        ),
        "printTime" => format!("{:02}:{:02}:{:02}", int(0)?, int(1)?, int(2)?),
        "printExposure" => format!("{} ms", float(int(0)? as f32 / 100.0, 6)),
        "printFValue" => format!("F{}", float(int(0)? as f32 / 10.0, 2)),
        "printFocalLength" => format!("{:.1} mm", int(0)? as f32 / 100.0),
        "printCompensation" => format!("{} EV", float((int(0)? as f32 - 50.0) / 10.0, 2)),
        "printTemperature" => format!("{} C", int(0)?),
        "printFlashCompensation" => format!("{} EV", float(int(0)? as f32 / 256.0, 2)),
        "printBracketing" => {
            use std::fmt::Write;
            let first = value.to_uint32(0)?.value;
            let ev = if first < 10 {
                first as f32 / 3.0
            } else {
                first as f32 - 9.5
            };
            let mut text = format!("{} EV", float(ev, 2));
            if value.count() == 2 {
                let second = value.to_uint32(1)?.value;
                if second == 0 {
                    text.push_str(" (No extended bracketing)");
                } else {
                    let kind = second >> 8;
                    let label = match kind {
                        1 => "WB-BA",
                        2 => "WB-GM",
                        3 => "Saturation",
                        4 => "Sharpness",
                        5 => "Contrast",
                        _ => "",
                    };
                    if label.is_empty() {
                        write!(text, " (Unknown {kind} {})", second & 0xff).unwrap();
                    } else {
                        write!(text, " ({label} {})", second & 0xff).unwrap();
                    }
                }
            }
            text
        }
        _ => return Err(PrintError::UnsupportedPrinter(printer)),
    };
    Ok(printed.into_bytes())
}
