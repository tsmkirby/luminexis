use lx_cms::{Error, Flags, Format, Intent, MAX_PROFILE_SIZE, Profile, Transform};

#[test]
fn capped_untrusted_profiles_and_buffer_lengths() {
    assert!(matches!(Profile::from_bytes(&[]), Err(Error::ProfileSize)));
    assert!(matches!(
        Profile::from_bytes(&vec![0; MAX_PROFILE_SIZE + 1]),
        Err(Error::ProfileSize)
    ));
    assert!(matches!(
        Profile::from_bytes(&[0; 128]),
        Err(Error::InvalidProfile)
    ));
    let profile = Profile::srgb();
    let transform = Transform::new(
        &profile,
        Format::Rgba,
        &Profile::lab(),
        Format::LabA,
        Intent::Perceptual,
        Flags::NONE,
    )
    .unwrap();
    assert!(matches!(
        transform.apply(&[0.; 3], &mut [0.; 3]),
        Err(Error::BufferSize)
    ));
    assert!(matches!(
        transform.apply(&[0.; 4], &mut [0.; 8]),
        Err(Error::BufferSize)
    ));
    let mut output = [0., 0., 0., 0.75];
    transform.apply(&[0.2, 0.3, 0.4, 0.5], &mut output).unwrap();
    assert_eq!(output[3].to_bits(), 0.75f32.to_bits());
    let copy = Transform::new(
        &profile,
        Format::Rgba,
        &Profile::lab(),
        Format::LabA,
        Intent::Perceptual,
        Flags::COPY_ALPHA,
    )
    .unwrap();
    copy.apply(&[0.2, 0.3, 0.4, 0.5], &mut output).unwrap();
    assert_eq!(output[3].to_bits(), 0.5f32.to_bits());
}

#[test]
fn alarm_contexts_are_isolated() {
    let lab = Profile::lab();
    let rgb = Profile::srgb();
    let proof = rgb.temporary().unwrap();
    let flags = Flags::SOFT_PROOFING | Flags::GAMUT_CHECK | Flags::BLACK_POINT_COMPENSATION;
    let build = |alarm| {
        Transform::proofing(
            &lab,
            Format::LabA,
            &rgb,
            Format::Rgba,
            Intent::RelativeColorimetric,
            flags,
            Some(&proof),
            Intent::RelativeColorimetric,
            alarm,
        )
        .unwrap()
    };
    let mut alarm_a = [0; 16];
    alarm_a[0] = 65535;
    let mut alarm_b = [0; 16];
    alarm_b[1] = 65535;
    let a = build(Some(alarm_a));
    let b = build(Some(alarm_b));
    let input = [50., 120., -120., 0.];
    let (first, second) = std::thread::scope(|scope| {
        let x = scope.spawn(|| {
            let mut out = [0.; 4];
            a.apply(&input, &mut out).unwrap();
            out
        });
        let y = scope.spawn(|| {
            let mut out = [0.; 4];
            b.apply(&input, &mut out).unwrap();
            out
        });
        (x.join().unwrap(), y.join().unwrap())
    });
    assert_eq!(first, [1., 0., 0., 0.]);
    assert_eq!(second, [0., 1., 0., 0.]);
}
