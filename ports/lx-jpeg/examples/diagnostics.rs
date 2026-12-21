use lx_jpeg::diagnostics::{Diagnostics, Message, Parameters, Severity, MESSAGES};

fn main() {
    for code in [-1, 0, 1].into_iter().chain(2..=MESSAGES.len() as i32) {
        let format = MESSAGES.get(code as usize).map_or("", |message| message.1);
        for large in [false, true] {
            let parameters = if format.contains("%s") {
                Parameters::Text(if large {
                    "/abcdefghijklmnopqrstuvwxyz/0123456789/ABCDEFGHIJKLMNOPQRSTUVWXYZ/abcdefghijklmnopqrstuvwxyz"
                } else {
                    "test.dat"
                })
            } else if large {
                Parameters::Integers([-2147483648, -1, 0, 2147483647, 20000, 65, 65535, 8])
            } else {
                Parameters::Integers([1, 2, 3, 4, 5, 65, 7, 8])
            };
            println!("{code} {}", Message { code, parameters }.format());
        }
    }

    for trace in [-1, 0, 1, 3, 5] {
        for custom in [false, true] {
            let mut manager = Diagnostics::new(|_, message| println!("OUT {message}"));
            manager.trace_level = trace;
            if custom {
                manager.set_emit(|severity, message, context| {
                    let level = match severity {
                        Severity::Trace(level) => level as i32,
                        Severity::Warning => -1,
                        Severity::Fatal => unreachable!(),
                    };
                    println!("EMIT {level} {}", message.code);
                    if level != 1 {
                        context.emit_default(severity, message);
                    }
                });
            }
            for (code, severity) in [
                (104, Severity::Trace(1)),
                (84, Severity::Trace(0)),
                (85, Severity::Trace(2)),
                (121, Severity::Warning),
                (123, Severity::Warning),
                (84, Severity::Trace(4)),
                (43, Severity::Fatal),
            ] {
                manager.report(
                    severity,
                    Message {
                        code,
                        parameters: Parameters::Integers([0; 8]),
                    },
                );
                println!("STATE {} {}", manager.last_code, manager.warning_count);
            }
            manager.reset();
            println!(
                "RESET {} {} {}",
                manager.last_code, manager.warning_count, manager.trace_level
            );
        }
    }
}
