
// Positive-normal power matching Windows UCRT powf, evaluated in df64.

fn ucrt_pow(x: f32, y: f32) -> f32 {
    let bits = bitcast<u32>(x);
    let field = (bits >> 23u) & 255u;
    if (y == 1.0) { return x; }
    if (field == 0u || field == 255u || x < 0.0 || y == 0.0) {
        return pow(x, y);
    }
    let xx = df_from(x);
    let near_one = abs(x - 1.0) < 0.0625;
    var log_x = df_from(0.0);
    if (near_one) {
        let delta = df_sub(xx, vec2<f32>(1.0, 0.0));
        let t = df_div(delta, df_add(delta, vec2<f32>(2.0, 0.0)));
        let u = df_mul(vec2<f32>(2.0, 0.0), t);
        let u2 = df_mul(u, u);
        let u3 = df_mul(u, u2);
        let u7 = df_mul(df_mul(u2, u2), u3);
        let a = df_mul(df_add(vec2<f32>(0.0833333358168602, -2.483528493968379e-09), df_mul(vec2<f32>(0.012500000186264515, -1.8249277089488203e-10), u2)), u3);
        let b = df_mul(df_add(vec2<f32>(0.002232139930129051, 5.779039746744985e-11), df_mul(vec2<f32>(0.00043488777009770274, 7.609911832628935e-12), u2)), u7);
        log_x = df_add(delta, df_sub(df_add(a, b), df_mul(delta, t)));
    } else {
        let fraction = bits & 0x007fffffu;
        let k = (fraction + 0x00004000u) >> 15u;
        let f = df_from(bitcast<f32>(fraction | 0x3f000000u));
        let r = df_mul(
            df_sub(df_add(vec2<f32>(0.5, 0.0), df_mul(df_from_i32(i32(k)), vec2<f32>(0.001953125, 0.0))), f),
            ucrt_log_rec(k),
        );
        let correction = df_mul(r, df_add(df_mul(r, df_add(df_mul(r, vec2<f32>(0.3333333432674408, -9.934107758624577e-09)), vec2<f32>(0.5, 0.0))), vec2<f32>(1.0, 0.0)));
        log_x = df_sub(
            df_add(df_mul(df_from_i32(i32(field) - 127), vec2<f32>(0.6931471824645996, -1.9046542121259336e-09)), ucrt_log_ln(k)),
            correction,
        );
    }
    let p = df_mul(df_from(y), log_x);
    if (df_lt(p, vec2<f32>(-86.0, 0.0)) || df_gt(p, vec2<f32>(88.0, 0.0))) {
        return pow(x, y);
    }
    let n = df_to_i32(df_round_even_pair(df_mul(p, vec2<f32>(92.33248138427734, 1.232616341440007e-06))));
    let scale = df_from(bitcast<f32>(u32((n >> 6) + 127) << 23u));
    let table = ucrt_exp_tab(u32(n & 63));
    if (near_one) {
        let r = df_sub(p, df_mul(df_from_i32(n), vec2<f32>(0.010830424726009369, -2.976022206446771e-11)));
        let correction = df_add(r, df_mul(df_mul(r, r), df_add(vec2<f32>(0.5, 0.0), df_mul(r, vec2<f32>(0.1666666716337204, -4.967053879312289e-09)))));
        return df_to_f32(df_mul(df_add(df_mul(table, correction), table), scale));
    }
    let r = df_add(df_mul(df_neg(df_from_i32(n)), vec2<f32>(0.010830424726009369, -2.976022206446771e-11)), p);
    let correction = df_mul(r, df_add(df_mul(r, df_add(df_mul(r, vec2<f32>(0.1666666716337204, -4.967053879312289e-09)), vec2<f32>(0.5, 0.0))), vec2<f32>(1.0, 0.0)));
    return df_to_f32(df_mul(df_add(df_mul(table, correction), table), scale));
}

fn ucrt_exp(x: f32) -> f32 {
    if (x == 0.0) { return 1.0; }
    let p = df_from(x);
    if (df_lt(p, vec2<f32>(-86.0, 0.0)) || df_gt(p, vec2<f32>(88.0, 0.0)) || x != x) {
        return exp(x);
    }
    let n = df_to_i32(df_round_even_pair(df_mul(p, vec2<f32>(92.33248138427734, 1.232616341440007e-06))));
    let scale = df_from(bitcast<f32>(u32((n >> 6) + 127) << 23u));
    let table = ucrt_exp_tab(u32(n & 63));
    let r = df_add(df_mul(df_neg(df_from_i32(n)), vec2<f32>(0.010830424726009369, -2.976022206446771e-11)), p);
    let correction = df_mul(r, df_add(df_mul(r, df_add(df_mul(r, vec2<f32>(0.1666666716337204, -4.967053879312289e-09)), vec2<f32>(0.5, 0.0))), vec2<f32>(1.0, 0.0)));
    return df_to_f32(df_mul(df_add(df_mul(table, correction), table), scale));
}
