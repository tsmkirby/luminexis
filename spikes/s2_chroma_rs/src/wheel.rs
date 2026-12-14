use crate::colour::xyz_to_oklab;

fn wheel_xyz(rgb: [f64; 3]) -> [f32; 3] {
    // wheel._build decodes its float64 HSV samples in float64, rounds the decoded
    // array to float32, multiplies by the float64 matrix, then xyz_to_oklab casts
    // the XYZ result to float32.
    let p = [[0.64/0.33,0.30/0.60,0.15/0.06],[1.0,1.0,1.0],
        [(1.0-0.64-0.33)/0.33,(1.0-0.30-0.60)/0.60,(1.0-0.15-0.06)/0.06]];
    let det=p[0][0]*(p[1][1]*p[2][2]-p[1][2]*p[2][1])-p[0][1]*(p[1][0]*p[2][2]-p[1][2]*p[2][0])+p[0][2]*(p[1][0]*p[2][1]-p[1][1]*p[2][0]);
    let inv=[
        [(p[1][1]*p[2][2]-p[1][2]*p[2][1])/det,(p[0][2]*p[2][1]-p[0][1]*p[2][2])/det,(p[0][1]*p[1][2]-p[0][2]*p[1][1])/det],
        [(p[1][2]*p[2][0]-p[1][0]*p[2][2])/det,(p[0][0]*p[2][2]-p[0][2]*p[2][0])/det,(p[0][2]*p[1][0]-p[0][0]*p[1][2])/det],
        [(p[1][0]*p[2][1]-p[1][1]*p[2][0])/det,(p[0][1]*p[2][0]-p[0][0]*p[2][1])/det,(p[0][0]*p[1][1]-p[0][1]*p[1][0])/det],
    ];
    let white=[0.95047,1.0,1.08883];
    let scale:[f64;3]=std::array::from_fn(|i|(0..3).map(|j|inv[i][j]*white[j]).sum());
    let decoded = rgb.map(|x| {
        let a = x.abs();
        (x.signum() * if a <= 0.04045 { a / 12.92 } else { ((a + 0.055) / 1.055).powf(2.4) }) as f32 as f64
    });
    std::array::from_fn(|i|(0..3).map(|j|p[i][j]*scale[j]*decoded[j]).sum::<f64>() as f32)
}
pub struct Wheel {
    w: Vec<f64>,
    ok: Vec<f64>,
    ext_ok: Vec<f64>,
    ext_w: Vec<f64>,
}
impl Wheel {
    pub fn new() -> Self {
        let n = 1440;
        let mut ok = Vec::with_capacity(n);
        let mut prev = 0.0f32;
        let mut envelope = f32::NEG_INFINITY;
        for i in 0..n {
            let w = i as f64 * 0.25;
            // Match colorsys.hsv_to_rgb(w / 360, 1, 1): normalize first,
            // then multiply by six to obtain its sector and fractional part.
            let h = (w / 360.0) * 6.0;
            let sector = h.floor() as usize;
            let t = h - sector as f64;
            let rgb = match sector {
                0 => [1.0, t, 0.0],
                1 => [1.0 - t, 1.0, 0.0],
                2 => [0.0, 1.0, t],
                3 => [0.0, 1.0 - t, 1.0],
                4 => [t, 0.0, 1.0],
                _ => [1.0, 0.0, 1.0 - t],
            };
            let lab = xyz_to_oklab(wheel_xyz(rgb));
            // NumPy's atan2/degrees stay float32 for the wheel construction.
            let degrees = lab[2].atan2(lab[1]).to_degrees().rem_euclid(360.0);
            let mut radians = degrees.to_radians();
            if i > 0 {
                let delta = radians - prev;
                if delta < -std::f32::consts::PI { radians += 2.0 * std::f32::consts::PI; }
                else if delta > std::f32::consts::PI { radians -= 2.0 * std::f32::consts::PI; }
            }
            prev = radians;
            let unwrapped = radians.to_degrees();
            envelope = envelope.max(unwrapped);
            ok.push(envelope as f64 + i as f64 * 1e-9);
        }
        let w = (0..n).map(|i| i as f64 * 0.25).collect::<Vec<_>>();
        let mut eo = Vec::with_capacity(n * 3);
        let mut ew = Vec::with_capacity(n * 3);
        for k in [-1.0, 0.0, 1.0] {
            for i in 0..n {
                eo.push(ok[i] + 360.0 * k);
                ew.push(w[i] + 360.0 * k)
            }
        }
        Self {
            w,
            ok,
            ext_ok: eo,
            ext_w: ew,
        }
    }
    fn interp(x: f64, xs: &[f64], ys: &[f64]) -> f64 {
        let i = xs
            .partition_point(|v| *v <= x)
            .saturating_sub(1)
            .min(xs.len() - 2);
        ys[i] + ((ys[i + 1] - ys[i]) / (xs[i + 1] - xs[i])) * (x - xs[i])
    }
    pub fn wheel_to_oklab(&self, w: f64) -> f64 {
        Self::interp(w.rem_euclid(360.0), &self.w, &self.ok).rem_euclid(360.0)
    }
    pub fn oklab_to_wheel(&self, h: f64) -> f64 {
        let x = self.ok[0] + (h - self.ok[0]).rem_euclid(360.0);
        Self::interp(x, &self.ext_ok, &self.ext_w).rem_euclid(360.0)
    }
    pub fn blue_envelope_oklab(&self) -> f64 {
        let flat = self.ok.windows(2).enumerate()
            .filter(|(_, p)| p[1] - p[0] < 1e-6)
            .map(|(i, _)| i).collect::<Vec<_>>();
        flat.get(flat.len() / 2).map(|&i| self.ok[i]).unwrap_or(f64::NAN)
    }
}
impl Default for Wheel {
    fn default() -> Self {
        Self::new()
    }
}
