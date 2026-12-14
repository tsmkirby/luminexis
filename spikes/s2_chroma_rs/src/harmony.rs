pub const NAMES: [&str; 6] = [
    "complementary",
    "analogous",
    "split_complementary",
    "triadic",
    "tetradic",
    "square",
];
const OFF: [&[i32]; 6] = [
    &[0, 180],
    &[-30, 0, 30],
    &[0, 150, 210],
    &[0, 120, 240],
    &[0, 60, 180, 240],
    &[0, 90, 180, 270],
];
pub fn fit(weights: &[f64; 360]) -> [(f64, f64); 6] {
    let mut out = [(0.0, 0.0); 6];
    for t in 0..6 {
        let mut best = (f64::NEG_INFINITY, f64::INFINITY, 0.0);
        for r in 0..360 {
            let mut dev = 0.0;
            let mut shares = vec![0.0; OFF[t].len()];
            for b in 0..360 {
                let mut md = 360.0;
                let mut ni = 0;
                for (i, o) in OFF[t].iter().enumerate() {
                    let d = ((b as i32 - r - *o + 540).rem_euclid(360) - 180).abs() as f64;
                    if d < md {
                        md = d;
                        ni = i
                    }
                }
                let d = (md - 15.0).max(0.0);
                dev += weights[b] * d;
                if d <= 1e-6 {
                    shares[ni] += weights[b]
                }
            }
            let coverage = if t == 1 {
                if shares.iter().sum::<f64>() > 1e-9 {
                    1.0
                } else {
                    0.0
                }
            } else {
                shares.iter().map(|x| (x / 0.05).min(1.0)).sum::<f64>() / shares.len() as f64
            };
            let score = (100.0 * (1.0 - (dev / 45.0).min(1.0)) * coverage).clamp(0.0, 100.0);
            let score_key = (score / 1e-9).round_ties_even();
            let dev_key = (dev / 1e-9).round_ties_even();
            let best_score_key = (best.0 / 1e-9).round_ties_even();
            let best_dev_key = (best.1 / 1e-9).round_ties_even();
            if score_key > best_score_key
                || (score_key == best_score_key && dev_key < best_dev_key)
                || (score_key == best_score_key && dev_key == best_dev_key && (r as f64) < best.2)
            {
                best = (score, dev, r as f64)
            }
        }
        out[t] = (best.0, best.2)
    }
    out
}
