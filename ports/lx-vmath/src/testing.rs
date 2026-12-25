//! Pixels and comparisons for the kernels' own tests.

/// A small repeatable generator (xorshift).
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self { Self(seed ^ 0x9e37_79b9_7f4a_7c15) }

    pub fn bits(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 32) as u32
    }

    /// Between 0 and 1.
    pub fn unit(&mut self) -> f32 { self.bits() as f32 / u32::MAX as f32 }

    /// RGBA pixels: mostly ordinary ones, with deep shadows, bright and negative
    /// values, equal channels, special values and arbitrary bit patterns.
    pub fn pixels(&mut self, count: usize) -> Vec<f32> {
        const SPECIAL: [f32; 12] = [0.0, -0.0, 1.0, -1.0, f32::MIN_POSITIVE, 1e-42, 1e-20, 1e20, f32::MAX,
            f32::INFINITY, f32::NEG_INFINITY, f32::NAN];
        (0..count * 4).map(|i| {
            let bits = self.bits();
            let unit = bits as f32 / u32::MAX as f32;
            match i / 4 % 16 {
                0 => SPECIAL[bits as usize % SPECIAL.len()],
                1 => f32::from_bits(bits),
                2..=4 => unit * 0.01,
                5 => (bits % 3) as f32 * 0.5,
                6 => unit * 30.0 - 2.0,
                _ => unit,
            }
        }).collect()
    }
}

/// Compare RGBA results bit for bit. A NaN may carry any payload.
pub fn assert_same(input: &[f32], got: &[f32], want: &[f32], what: &str) {
    assert_eq!(got.len(), want.len());
    for (i, (a, b)) in got.iter().zip(want).enumerate() {
        assert!(a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()),
            "{a:e} is not {b:e}: pixel {:?}, channel {}, {what}", &input[i / 4 * 4..i / 4 * 4 + 4], i % 4);
    }
}
