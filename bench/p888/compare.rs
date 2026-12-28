use lx_gc_effects as lx;
fn main() {
    let mut n = 0;
    let mut check = |a: f32, b: f32| {
        assert_eq!(a.to_bits(), b.to_bits());
        n += 1;
    };
    for i in 0..1200 {
        let x = (i * 11 % 103) as f32 / 103.;
        let y = (i * 19 % 97) as f32 / 97.;
        let roundness = x * 2. - 1.;
        let feather = if i % 5 == 0 { 0. } else { y };
        let a = vignette::Vignette {
            center: [0.5; 2],
            roundness,
            feather,
            midpoint: 0.4,
        };
        let b = lx::vignette::Vignette {
            center: [0.5; 2],
            roundness,
            feather,
            midpoint: 0.4,
        };
        check(a.at(x, y, 1.7), b.at(x, y, 1.7));
        let size = 0.1 + x * 1.9;
        let a = grain::Grain {
            size,
            roughness: y,
            amount: 0.9,
            ..Default::default()
        };
        let b = lx::grain::Grain {
            size,
            roughness: y,
            amount: 0.9,
            ..Default::default()
        };
        let aa = grain::Grain::apply(a.at(x, y, 1.7), [0.3; 3]);
        let bb = lx::grain::Grain::apply(b.at(x, y, 1.7), [0.3; 3]);
        for j in 0..3 {
            check(aa[j], bb[j]);
        }
    }
    for style in lx::GlowStyle::ALL {
        let mut v = lx::Values::default();
        v.glow_style = style;
        v.glow[style as usize].amount = 80.;
        let mut opts = glow::EffectsOptions {
            bloom: None,
            halation: None,
            diffusion: None,
            gain: 1.,
        };
        match style {
            lx::GlowStyle::Diffusion => {
                opts.diffusion = Some(glow::Diffusion {
                    amount: 0.4,
                    radius: 0.015,
                })
            }
            lx::GlowStyle::Bloom => {
                opts.bloom = Some(glow::Bloom {
                    amount: 0.8,
                    threshold: 1.,
                    radius: 0.008,
                })
            }
            lx::GlowStyle::Halation => {
                opts.halation = Some(glow::Halation {
                    amount: 0.8,
                    threshold: 1.,
                    radius: 0.005,
                    tint: glow::HALATION_COLOR,
                })
            }
        }
        let (w, h) = (257, 179);
        let mut im = image::WorkingImage {
            width: w,
            height: h,
            data: (0..w * h * 3)
                .map(|i| {
                    if i % 401 == 0 {
                        99.
                    } else {
                        (i % 37) as f32 / 16.
                    }
                })
                .collect(),
        };
        let mut rgba: Vec<_> = im
            .data
            .chunks(3)
            .flat_map(|p| [p[0], p[1], p[2], 1.])
            .collect();
        glow::effects_at(&mut im, &opts, 2100);
        let plan = lx::glow::Plan::commit(v, w, h, 2100);
        let grid = plan.spread_rgba(&rgba);
        plan.apply_rgba(&mut rgba, &grid, w, [0, 0]);
        for (a, b) in im.data.chunks(3).zip(rgba.chunks(4)) {
            for j in 0..3 {
                check(a[j], b[j]);
            }
        }
    }
    println!("matched {n} components")
}
