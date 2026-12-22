// Positive-normal power matching Windows UCRT powf, evaluated in software f64.

const SF64_ONE: vec2<u32> = vec2<u32>(0x00000000u, 0x3ff00000u);
const SF64_TWO: vec2<u32> = vec2<u32>(0x00000000u, 0x40000000u);
const SF64_HALF: vec2<u32> = vec2<u32>(0x00000000u, 0x3fe00000u);
const SF64_LOG_A0: vec2<u32> = vec2<u32>(0x555554e6u, 0x3fb55555u);
const SF64_LOG_A1: vec2<u32> = vec2<u32>(0x99bac6d4u, 0x3f899999u);
const SF64_LOG_B0: vec2<u32> = vec2<u32>(0x07f1519fu, 0x3f624923u);
const SF64_LOG_B1: vec2<u32> = vec2<u32>(0xc85dfff0u, 0x3f3c8034u);
const SF64_BIN: vec2<u32> = vec2<u32>(0x00000000u, 0x3f600000u);
const SF64_LN2: vec2<u32> = vec2<u32>(0xfefa39efu, 0x3fe62e42u);
const SF64_THIRD: vec2<u32> = vec2<u32>(0x55555555u, 0x3fd55555u);
const SF64_N86: vec2<u32> = vec2<u32>(0x00000000u, 0xc0558000u);
const SF64_P88: vec2<u32> = vec2<u32>(0x00000000u, 0x40560000u);
const SF64_RLOG2: vec2<u32> = vec2<u32>(0x652b82feu, 0x40571547u);
const SF64_STEP: vec2<u32> = vec2<u32>(0xfefa39efu, 0x3f862e42u);
const SF64_SIXTH: vec2<u32> = vec2<u32>(0x55555555u, 0x3fc55555u);

fn ucrt_pow(x: f32, y: f32) -> f32 {
    let bits = bitcast<u32>(x);
    let field = (bits >> 23u) & 255u;
    if (y == 1.0) { return x; }
    if (field == 0u || field == 255u || x < 0.0 || y == 0.0) {
        return pow(x, y);
    }
    let xx = sf64_from_f32(x);
    let near_one = abs(x - 1.0) < 0.0625;
    var log_x = sf64_zero(0u);
    if (near_one) {
        let delta = sf64_sub(xx, SF64_ONE);
        let t = sf64_div(delta, sf64_add(delta, SF64_TWO));
        let u = sf64_mul(SF64_TWO, t);
        let u2 = sf64_mul(u, u);
        let u3 = sf64_mul(u, u2);
        let u7 = sf64_mul(sf64_mul(u2, u2), u3);
        let a = sf64_mul(sf64_add(SF64_LOG_A0, sf64_mul(SF64_LOG_A1, u2)), u3);
        let b = sf64_mul(sf64_add(SF64_LOG_B0, sf64_mul(SF64_LOG_B1, u2)), u7);
        log_x = sf64_add(delta, sf64_sub(sf64_add(a, b), sf64_mul(delta, t)));
    } else {
        let fraction = bits & 0x007fffffu;
        let k = (fraction + 0x00004000u) >> 15u;
        let f = sf64_from_f32(bitcast<f32>(fraction | 0x3f000000u));
        let r = sf64_mul(
            sf64_sub(sf64_add(SF64_HALF, sf64_mul(sf64_from_i32(i32(k)), SF64_BIN)), f),
            UCRT_LOG_REC[k],
        );
        let correction = sf64_mul(r, sf64_add(sf64_mul(r, sf64_add(sf64_mul(r, SF64_THIRD), SF64_HALF)), SF64_ONE));
        log_x = sf64_sub(
            sf64_add(sf64_mul(sf64_from_i32(i32(field) - 127), SF64_LN2), UCRT_LOG_LN[k]),
            correction,
        );
    }
    let p = sf64_mul(sf64_from_f32(y), log_x);
    if (sf64_lt(p, SF64_N86) || sf64_gt(p, SF64_P88)) {
        return pow(x, y);
    }
    let n = sf64_to_i32(sf64_round(sf64_mul(p, SF64_RLOG2)));
    let scale = sf64_from_f32(bitcast<f32>(u32((n >> 6) + 127) << 23u));
    let table = UCRT_EXP[u32(n & 63)];
    if (near_one) {
        let r = sf64_sub(p, sf64_mul(sf64_from_i32(n), SF64_STEP));
        let correction = sf64_add(r, sf64_mul(sf64_mul(r, r), sf64_add(SF64_HALF, sf64_mul(r, SF64_SIXTH))));
        return sf64_to_f32(sf64_mul(sf64_add(sf64_mul(table, correction), table), scale));
    }
    let r = sf64_add(sf64_mul(sf64_neg(sf64_from_i32(n)), SF64_STEP), p);
    let correction = sf64_mul(r, sf64_add(sf64_mul(r, sf64_add(sf64_mul(r, SF64_SIXTH), SF64_HALF)), SF64_ONE));
    return sf64_to_f32(sf64_mul(sf64_add(sf64_mul(table, correction), table), scale));
}

fn ucrt_exp(x: f32) -> f32 {
    if (x == 0.0) { return 1.0; }
    let p = sf64_from_f32(x);
    if (sf64_lt(p, SF64_N86) || sf64_gt(p, SF64_P88) || x != x) {
        return exp(x);
    }
    let n = sf64_to_i32(sf64_round(sf64_mul(p, SF64_RLOG2)));
    let scale = sf64_from_f32(bitcast<f32>(u32((n >> 6) + 127) << 23u));
    let table = UCRT_EXP[u32(n & 63)];
    let r = sf64_add(sf64_mul(sf64_neg(sf64_from_i32(n)), SF64_STEP), p);
    let correction = sf64_mul(r, sf64_add(sf64_mul(r, sf64_add(sf64_mul(r, SF64_SIXTH), SF64_HALF)), SF64_ONE));
    return sf64_to_f32(sf64_mul(sf64_add(sf64_mul(table, correction), table), scale));
}
