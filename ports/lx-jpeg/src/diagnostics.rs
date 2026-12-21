// Derived from libjpeg-turbo 3.2.1 jerror.c. See LICENSE.md and README.ijg.

mod catalog;

use std::fmt::Write;

use crate::{Error, ErrorKind, Warning, WarningKind};

pub use catalog::MESSAGES;

/// A message and its libjpeg parameters.
#[derive(Clone, Copy, Debug)]
pub struct Message<'a> {
    pub code: i32,
    pub parameters: Parameters<'a>,
}

#[derive(Clone, Copy, Debug)]
pub enum Parameters<'a> {
    Integers([i32; 8]),
    Text(&'a str),
}

impl Message<'_> {
    /// Formats the pinned JPEG 8 message catalog, including its unknown-code fallback.
    pub fn format(self) -> String {
        let mut values = match self.parameters {
            Parameters::Integers(values) => values,
            Parameters::Text(_) => [0; 8],
        };
        let template = if let Some(&(_, template)) =
            MESSAGES.get(self.code as usize).filter(|_| self.code > 0)
        {
            template
        } else {
            values[0] = self.code;
            MESSAGES[0].1
        };
        let mut result = String::new();
        let mut parts = template.split('%');
        result.push_str(parts.next().unwrap_or_default());
        let mut values = values.into_iter();
        for part in parts {
            let spec_len = part.bytes().take_while(u8::is_ascii_digit).count();
            let (width, field) = part.split_at(spec_len);
            let (specifier, remainder) = field.split_at(1);
            let fill_zero = width.starts_with('0');
            let width = width.parse().unwrap_or(0);
            let value = values.next().unwrap_or(0);
            match specifier {
                "s" => {
                    if let Parameters::Text(text) = self.parameters {
                        result.push_str(terminated_prefix(text, 79));
                    }
                }
                "d" if fill_zero => write!(result, "{value:0width$}").unwrap(),
                "d" => write!(result, "{value:width$}").unwrap(),
                "u" => write!(result, "{:width$}", value as u32).unwrap(),
                "x" if fill_zero => write!(result, "{:0width$x}", value as u32).unwrap(),
                "x" => write!(result, "{:width$x}", value as u32).unwrap(),
                "c" => result.push(char::from(value as u8)),
                _ => unreachable!("unknown JPEG 8 message format"),
            }
            result.push_str(remainder);
        }
        terminated_prefix(&result, 199).to_owned()
    }
}

fn terminated_prefix(text: &str, maximum: usize) -> &str {
    let len = text.len().min(maximum);
    let text = &text[..text.floor_char_boundary(len)];
    text.split_once('\0').map_or(text, |(prefix, _)| prefix)
}

fn integers(code: u16, values: &[i32]) -> Message<'static> {
    let mut parameters = [0; 8];
    parameters[..values.len()].copy_from_slice(values);
    Message {
        code: i32::from(code),
        parameters: Parameters::Integers(parameters),
    }
}

impl From<Warning> for Message<'static> {
    fn from(warning: Warning) -> Self {
        let code = warning.kind.jpeg_code();
        match warning.kind {
            WarningKind::UnknownAdobeTransform { transform } => {
                integers(code, &[i32::from(transform)])
            }
            WarningKind::InvalidProgression {
                component,
                coefficient,
            } => integers(code, &[component as i32, coefficient as i32]),
            WarningKind::ExtraneousBytes { count, next_marker } => {
                integers(code, &[count as i32, i32::from(next_marker)])
            }
            WarningKind::UnknownJfifRevision { major, minor } => {
                integers(code, &[i32::from(major), i32::from(minor)])
            }
            WarningKind::RestartResync { actual, expected } => {
                integers(code, &[i32::from(actual), i32::from(expected)])
            }
            _ => integers(code, &[]),
        }
    }
}

impl Message<'static> {
    /// Maps structured codec errors with a JPEG 8 equivalent. Input supplies the
    /// initial bytes needed by the missing-SOI diagnostic.
    pub fn from_error(error: Error, input: &[u8]) -> Option<Self> {
        use ErrorKind::*;
        let code = error.kind.jpeg_code()?;
        Some(match error.kind {
            InvalidComponentId { id } => integers(code, &[i32::from(id)]),
            UnsupportedDataPrecision { precision } => integers(code, &[i32::from(precision)]),
            InvalidScanProgression {
                start,
                end,
                high,
                low,
            } => integers(code, &[start.into(), end.into(), high.into(), low.into()]),
            TooManyComponents { count, maximum } => integers(code, &[count.into(), maximum.into()]),
            InvalidArithmeticTableIndex { index }
            | InvalidHuffmanTableIndex { index }
            | InvalidQuantizationTableIndex { index }
            | MissingHuffmanTable { index }
            | MissingQuantizationTable { index } => integers(code, &[index.into()]),
            InvalidArithmeticConditioning { value } => integers(code, &[value.into()]),
            ImageTooBig { maximum } | TooManyQuantizationColors { maximum } => {
                integers(code, &[maximum.into()])
            }
            TooFewQuantizationColors { minimum } => integers(code, &[minimum.into()]),
            MissingSoi => integers(
                code,
                &[
                    input.first().copied().unwrap_or(0xff).into(),
                    input.get(1).copied().unwrap_or(0xd9).into(),
                ],
            ),
            TooManyQuantizationComponents => integers(code, &[4]),
            UnsupportedSof { marker } | UnknownMarker { marker } => {
                integers(code, &[marker.into()])
            }
            InvalidRestartInterval {
                interval,
                mcus_per_row,
            } => integers(code, &[interval.into(), mcus_per_row as i32]),
            BadRestart => return None,
            _ => integers(code, &[]),
        })
    }
}

/// The class of an emitted message. Trace levels are supplied by the codec.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Severity {
    Fatal,
    Warning,
    Trace(u32),
}

type Output<'a> = dyn FnMut(Severity, &str) + 'a;
type Emit<'a> = dyn FnMut(Severity, Message<'_>, &mut EmitContext<'_>) + 'a;

/// State accessible to a custom emit callback. It can delegate to the default
/// policy, count warnings itself, or invoke the configured output directly.
pub struct EmitContext<'a> {
    pub trace_level: i32,
    pub warning_count: &'a mut usize,
    output: &'a mut dyn FnMut(Severity, &str),
}

impl EmitContext<'_> {
    pub fn emit_default(&mut self, severity: Severity, message: Message<'_>) {
        match severity {
            Severity::Fatal => self.output(severity, message),
            Severity::Warning => {
                if *self.warning_count == 0 || self.trace_level >= 3 {
                    self.output(severity, message);
                }
                *self.warning_count += 1;
            }
            Severity::Trace(level) => {
                if self.trace_level >= 0 && level <= self.trace_level as u32 {
                    self.output(severity, message);
                }
            }
        }
    }

    pub fn output(&mut self, severity: Severity, message: Message<'_>) {
        (self.output)(severity, &message.format());
    }
}

/// Policy and callbacks corresponding to jpeg_std_error. Fatal events bypass
/// emit and go directly to output. The caller controls how to return the error.
pub struct Diagnostics<'a> {
    pub trace_level: i32,
    pub warning_count: usize,
    pub last_code: i32,
    output: Box<Output<'a>>,
    emit: Option<Box<Emit<'a>>>,
}

impl Default for Diagnostics<'_> {
    fn default() -> Self {
        Self::new(|_, message| eprintln!("{message}"))
    }
}

impl<'a> Diagnostics<'a> {
    pub fn new(output: impl FnMut(Severity, &str) + 'a) -> Self {
        Self {
            trace_level: 0,
            warning_count: 0,
            last_code: 0,
            output: Box::new(output),
            emit: None,
        }
    }

    pub fn set_emit(&mut self, emit: impl FnMut(Severity, Message<'_>, &mut EmitContext<'_>) + 'a) {
        self.emit = Some(Box::new(emit));
    }

    pub fn reset(&mut self) {
        self.last_code = 0;
        self.warning_count = 0;
    }

    pub fn report(&mut self, severity: Severity, message: Message<'_>) {
        self.last_code = message.code;
        let mut context = EmitContext {
            trace_level: self.trace_level,
            warning_count: &mut self.warning_count,
            output: &mut self.output,
        };
        match (&mut self.emit, severity) {
            (_, Severity::Fatal) => context.output(severity, message),
            (Some(emit), _) => emit(severity, message, &mut context),
            (None, _) => context.emit_default(severity, message),
        }
    }
}
