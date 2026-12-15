//! Thread invariance for `lx-op-gamma`.
//!
//! `LX_THREADS=1` runs every band on the caller; the default runs them on the pool. The invariant is
//! structural: every output byte is a pure function of one input pixel's four lanes plus the module's
//! flags and preferences, and the loop bands whole pixels, so a band boundary cannot change a byte.
//! There is no reduced quantity anywhere in the module - no sum, no maximum - unlike the highlights port.
//!
//! One sequential test, because `lx-par` reads `LX_THREADS` on every call and two tests flipping it at
//! once would race rather than test anything.

use lx_op_gamma::{display, process, Branch, ChannelDisplay, Ctx, Roi};

fn with_threads<T>(threads: Option<&str>, f: impl FnOnce() -> T) -> T {
    match threads {
        Some(t) => std::env::set_var("LX_THREADS", t),
        None => std::env::remove_var("LX_THREADS"),
    }
    f()
}

/// A plane with every value class the module distinguishes: below the transfer breakpoint, at it, above
/// it, exactly on half steps, saturated, negative, signed zero and a NaN payload.
fn coded_plane(w: usize, h: usize) -> Vec<f32> {
    let mut px = vec![0.0f32; w * h * 4];
    for j in 0..h {
        for i in 0..w {
            let k = j * w + i;
            let base = k * 4;
            px[base] = match k % 9 {
                0 => 0.0,
                1 => 0.003_130_8,
                2 => f32::from_bits(0x3b4d_2e1b),
                3 => 0.5,
                4 => 1.0,
                5 => 1.25,
                6 => -0.25,
                7 => -0.0,
                _ => f32::from_bits(0x7fc0_0001),
            };
            px[base + 1] = (k as f32) / (w * h) as f32;
            px[base + 2] = 0.75 - px[base + 1];
            px[base + 3] = match k % 5 {
                0 => 0.0,
                1 => 0.5,
                2 => 1.0,
                3 => 1.25,
                _ => -0.25,
            };
        }
    }
    px
}

#[test]
fn every_kernel_is_identical_serial_and_banded() {
    const W: usize = 1023;
    const H: usize = 511;
    let px = coded_plane(W, H);
    let roi = Roi::new(W as i32, H as i32);
    assert_eq!(px.len(), W * H * 4);

    // One case per branch, so every code path is banded over a megapixel.
    let cases: [(&str, i32, ChannelDisplay, f32, Branch); 5] = [
        ("bytes", 0, ChannelDisplay::Monochrome, 0.3, Branch::Bytes),
        ("mask", display::MASK, ChannelDisplay::Monochrome, 0.3, Branch::Mask),
        (
            "channel mono",
            display::CHANNEL | display::OUTPUT | display::channel::R,
            ChannelDisplay::Monochrome,
            0.3,
            Branch::ChannelMonochrome,
        ),
        (
            "channel false colour",
            display::CHANNEL | display::OUTPUT | display::channel::B,
            ChannelDisplay::FalseColor,
            0.3,
            Branch::ChannelFalseColor,
        ),
        (
            "mask plus channel",
            display::MASK | display::CHANNEL | display::OUTPUT | display::channel::LCH_H,
            ChannelDisplay::FalseColor,
            0.62,
            Branch::ChannelFalseColor,
        ),
    ];

    let run = |flags: i32, pref: ChannelDisplay, mix: f32, threads: Option<&str>| -> Vec<u8> {
        with_threads(threads, || {
            let mut out = vec![0xA5u8; W * H * 4];
            let c = Ctx { mask_display: flags, channel_display: pref, mask_mix: mix };
            let o = process(&px, &roi, 4, &mut out, &roi, &c).unwrap();
            assert_eq!(o.input_cache_invalidated, flags != 0);
            out
        })
    };

    // Warm the pool, so the comparison is between two existing pools.
    let _ = run(0, ChannelDisplay::Monochrome, 0.3, None);

    let mut lanes = 0usize;
    for (name, flags, pref, mix, want_branch) in cases {
        let banded = run(flags, pref, mix, None);
        let serial = run(flags, pref, mix, Some("1"));
        assert_eq!(banded, serial, "{name}: the output changed with the pool width");
        // And the banded run reproduces itself.
        let again = run(flags, pref, mix, None);
        assert_eq!(again, banded, "{name}: the banded run is not reproducible");
        // Lane 3 is never written by any branch.
        for i in 0..W * H {
            assert_eq!(banded[i * 4 + 3], 0xA5, "{name}: byte 3 at pixel {i}");
        }
        // The branch is what the case names.
        let mut probe = vec![0u8; 4];
        let c = Ctx { mask_display: flags, channel_display: pref, mask_mix: mix };
        let one = Roi::new(1, 1);
        let o = process(&px[..4], &one, 4, &mut probe, &one, &c).unwrap();
        assert_eq!(o.branch, want_branch, "{name}");
        lanes += banded.len();
    }

    std::env::remove_var("LX_THREADS");
    println!("thread invariance: {lanes} bytes across five dispatch cases identical serial vs banded");
}
