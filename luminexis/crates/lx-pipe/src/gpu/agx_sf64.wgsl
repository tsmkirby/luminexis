// Software IEEE-754 binary64 for backends without SHADER_F64.
// Values are vec2<u32>(lo, hi). Arithmetic is round-to-nearest-even.

fn u64_shl(a: vec2<u32>, n: u32) -> vec2<u32> {
    if (n == 0u) { return a; }
    if (n >= 64u) { return vec2<u32>(0u, 0u); }
    if (n >= 32u) { return vec2<u32>(0u, a.x << (n - 32u)); }
    return vec2<u32>(a.x << n, (a.y << n) | (a.x >> (32u - n)));
}
fn u64_shr(a: vec2<u32>, n: u32) -> vec2<u32> {
    if (n == 0u) { return a; }
    if (n >= 64u) { return vec2<u32>(0u, 0u); }
    if (n >= 32u) { return vec2<u32>(a.y >> (n - 32u), 0u); }
    return vec2<u32>((a.x >> n) | (a.y << (32u - n)), a.y >> n);
}
fn u64_or(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> { return vec2<u32>(a.x | b.x, a.y | b.y); }
fn u64_add(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
    let lo = a.x + b.x;
    let carry = select(0u, 1u, lo < a.x);
    return vec2<u32>(lo, a.y + b.y + carry);
}
fn u64_sub(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
    let lo = a.x - b.x;
    let borrow = select(0u, 1u, a.x < b.x);
    return vec2<u32>(lo, a.y - b.y - borrow);
}
fn u64_ge(a: vec2<u32>, b: vec2<u32>) -> bool {
    return a.y > b.y || (a.y == b.y && a.x >= b.x);
}
fn u64_eq0(a: vec2<u32>) -> bool { return a.x == 0u && a.y == 0u; }
fn u64_bit(a: vec2<u32>, n: u32) -> u32 {
    if (n >= 32u) { return (a.y >> (n - 32u)) & 1u; }
    return (a.x >> n) & 1u;
}
fn mul32(a: u32, b: u32) -> vec2<u32> {
    let a0 = a & 0xffffu;
    let a1 = a >> 16u;
    let b0 = b & 0xffffu;
    let b1 = b >> 16u;
    let p0 = a0 * b0;
    let p1 = a0 * b1;
    let p2 = a1 * b0;
    let p3 = a1 * b1;
    let mid = (p0 >> 16u) + (p1 & 0xffffu) + (p2 & 0xffffu);
    let lo = (p0 & 0xffffu) | ((mid & 0xffffu) << 16u);
    let hi = p3 + (p1 >> 16u) + (p2 >> 16u) + (mid >> 16u);
    return vec2<u32>(lo, hi);
}

fn sf64_sign(x: vec2<u32>) -> u32 { return x.y >> 31u; }
fn sf64_exp(x: vec2<u32>) -> u32 { return (x.y >> 20u) & 0x7ffu; }
fn sf64_mant(x: vec2<u32>) -> vec2<u32> { return vec2<u32>(x.x, x.y & 0xfffffu); }
fn sf64_zero(sign: u32) -> vec2<u32> { return vec2<u32>(0u, sign << 31u); }
fn sf64_neg(x: vec2<u32>) -> vec2<u32> { return vec2<u32>(x.x, x.y ^ 0x80000000u); }
fn sf64_abs(x: vec2<u32>) -> vec2<u32> { return vec2<u32>(x.x, x.y & 0x7fffffffu); }

fn sf64_from_f32(x: f32) -> vec2<u32> {
    let bits = bitcast<u32>(x);
    let sign = bits >> 31u;
    let exp = (bits >> 23u) & 255u;
    let frac = bits & 0x7fffffu;
    if (exp == 0u) {
        if (frac == 0u) { return sf64_zero(sign); }
        var ff = frac;
        var unbiased = -126;
        loop {
            if ((ff & 0x800000u) != 0u) { break; }
            ff = ff << 1u;
            unbiased = unbiased - 1;
        }
        ff = ff & 0x7fffffu;
        let exp64 = u32(unbiased + 1023);
        return vec2<u32>(ff << 29u, (sign << 31u) | (exp64 << 20u) | (ff >> 3u));
    }
    if (exp == 255u) {
        return vec2<u32>(0u, (sign << 31u) | 0x7ff00000u | (frac >> 3u));
    }
    let exp64 = exp + 1023u - 127u;
    return vec2<u32>(frac << 29u, (sign << 31u) | (exp64 << 20u) | (frac >> 3u));
}

fn sf64_to_f32(x: vec2<u32>) -> f32 {
    let sign = sf64_sign(x);
    let exp = sf64_exp(x);
    if (exp == 0u) { return bitcast<f32>(sign << 31u); }
    if (exp == 0x7ffu) { return bitcast<f32>((sign << 31u) | 0x7f800000u); }
    var e = i32(exp) - 1023 + 127;
    var frac = ((x.y & 0xfffffu) << 3u) | (x.x >> 29u);
    let guard = (x.x >> 28u) & 1u;
    let sticky = select(0u, 1u, (x.x & 0x0fffffffu) != 0u);
    if (e <= 0) { return bitcast<f32>(sign << 31u); }
    let lsb = frac & 1u;
    if (guard != 0u && (sticky != 0u || lsb != 0u)) {
        frac = frac + 1u;
        if (frac == 0x800000u) {
            frac = 0u;
            e = e + 1;
        }
    }
    if (e >= 255) { return bitcast<f32>((sign << 31u) | 0x7f800000u); }
    return bitcast<f32>((sign << 31u) | (u32(e) << 23u) | frac);
}

fn sf64_from_i32(n: i32) -> vec2<u32> { return sf64_from_f32(f32(n)); }

fn sf64_unpack_sign(x: vec2<u32>) -> u32 { return sf64_sign(x); }
fn sf64_unpack_exp(x: vec2<u32>) -> i32 {
    let exp = sf64_exp(x);
    if (exp == 0u) {
        var m = sf64_mant(x);
        if (u64_eq0(m)) { return 0; }
        var e = 1;
        loop {
            if (u64_bit(m, 52u) != 0u) { break; }
            m = u64_shl(m, 1u);
            e = e - 1;
        }
        return e;
    }
    return i32(exp);
}
fn sf64_unpack_mant(x: vec2<u32>) -> vec2<u32> {
    let exp = sf64_exp(x);
    if (exp == 0u) {
        var m = sf64_mant(x);
        if (u64_eq0(m)) { return vec2<u32>(0u, 0u); }
        loop {
            if (u64_bit(m, 52u) != 0u) { break; }
            m = u64_shl(m, 1u);
        }
        return m;
    }
    return u64_or(sf64_mant(x), vec2<u32>(0u, 1u << 20u));
}

fn sf64_pack_normal(sign: u32, exp: i32, mant: vec2<u32>) -> vec2<u32> {
    if (exp >= 2047) { return vec2<u32>(0u, (sign << 31u) | 0x7ff00000u); }
    if (exp <= 0 || u64_eq0(mant)) { return sf64_zero(sign); }
    return vec2<u32>(mant.x, (sign << 31u) | (u32(exp) << 20u) | (mant.y & 0xfffffu));
}

fn sf64_round_ext(sign: u32, exp_in: i32, ext_in: vec2<u32>) -> vec2<u32> {
    var exp = exp_in;
    var ext = ext_in;
    if (u64_eq0(ext)) { return sf64_zero(sign); }
    loop {
        if (u64_bit(ext, 55u) != 0u || exp <= 1) { break; }
        ext = u64_shl(ext, 1u);
        exp = exp - 1;
    }
    let sticky = u64_bit(ext, 0u);
    let rnd = u64_bit(ext, 1u);
    let guard = u64_bit(ext, 2u);
    var mant = u64_shr(ext, 3u);
    let lsb = mant.x & 1u;
    if (guard != 0u && (rnd != 0u || sticky != 0u || lsb != 0u)) {
        mant = u64_add(mant, vec2<u32>(1u, 0u));
        if (mant.y == (1u << 21u) && mant.x == 0u) {
            mant = u64_shr(mant, 1u);
            exp = exp + 1;
        }
    }
    return sf64_pack_normal(sign, exp, mant);
}

fn sf64_shr_sticky(v: vec2<u32>, shift: i32) -> vec2<u32> {
    if (shift <= 0) { return v; }
    if (shift >= 64) { return select(vec2<u32>(0u, 0u), vec2<u32>(1u, 0u), !u64_eq0(v)); }
    var lost = false;
    if (shift < 32) {
        lost = (v.x & ((1u << u32(shift)) - 1u)) != 0u;
    } else if (shift == 32) {
        lost = v.x != 0u;
    } else {
        lost = v.x != 0u || (v.y & ((1u << u32(shift - 32)) - 1u)) != 0u;
    }
    var r = u64_shr(v, u32(shift));
    if (lost) { r.x = r.x | 1u; }
    return r;
}

fn sf64_mul53(a: vec2<u32>, b: vec2<u32>) -> array<vec2<u32>, 2> {
    let p00 = mul32(a.x, b.x);
    let p01 = mul32(a.x, b.y);
    let p10 = mul32(a.y, b.x);
    let p11 = mul32(a.y, b.y);
    let r0 = p00.x;
    let r1a = p00.y + p01.x;
    let c1 = select(0u, 1u, r1a < p00.y);
    let r1 = r1a + p10.x;
    let c2 = select(0u, 1u, r1 < r1a);
    let carry1 = c1 + c2;
    let r2a = p01.y + p10.y;
    let c3 = select(0u, 1u, r2a < p01.y);
    let r2b = r2a + p11.x;
    let c4 = select(0u, 1u, r2b < r2a);
    let r2c = r2b + carry1;
    let c5 = select(0u, 1u, r2c < r2b);
    let r3 = p11.y + c3 + c4 + c5;
    return array<vec2<u32>, 2>(vec2<u32>(r0, r1), vec2<u32>(r2c, r3));
}

fn sf64_mul(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
    let sa = sf64_unpack_sign(a);
    let ea = sf64_unpack_exp(a);
    let ma = sf64_unpack_mant(a);
    let sb = sf64_unpack_sign(b);
    let eb = sf64_unpack_exp(b);
    let mb = sf64_unpack_mant(b);
    let sign = sa ^ sb;
    if (u64_eq0(ma) || u64_eq0(mb)) { return sf64_zero(sign); }
    let prod = sf64_mul53(ma, mb);
    let plo = prod[0];
    let phi = prod[1];
    var exp = ea + eb - 1023;
    var ext: vec2<u32>;
    if (u64_bit(phi, 41u) == 1u) {
        exp = exp + 1;
        ext = u64_or(u64_shr(plo, 50u), u64_shl(phi, 14u));
        if (plo.x != 0u || (plo.y & ((1u << 18u) - 1u)) != 0u) { ext.x = ext.x | 1u; }
    } else {
        ext = u64_or(u64_shr(plo, 49u), u64_shl(phi, 15u));
        if (plo.x != 0u || (plo.y & ((1u << 17u) - 1u)) != 0u) { ext.x = ext.x | 1u; }
    }
    if (u64_bit(ext, 55u) == 0u) {
        ext = u64_shl(ext, 1u);
        exp = exp - 1;
    }
    return sf64_round_ext(sign, exp, ext);
}

fn sf64_add(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
    let sa = sf64_unpack_sign(a);
    let ea = sf64_unpack_exp(a);
    let ma = sf64_unpack_mant(a);
    let sb = sf64_unpack_sign(b);
    let eb = sf64_unpack_exp(b);
    let mb = sf64_unpack_mant(b);
    if (u64_eq0(ma)) { return b; }
    if (u64_eq0(mb)) { return a; }
    var sign = sa;
    var exp = ea;
    var big = ma;
    var small = mb;
    var es = eb;
    var ss = sb;
    if (!(ea > eb || (ea == eb && u64_ge(ma, mb)))) {
        sign = sb;
        exp = eb;
        big = mb;
        small = ma;
        es = ea;
        ss = sa;
    }
    let big_e = u64_shl(big, 3u);
    let small_e = sf64_shr_sticky(u64_shl(small, 3u), exp - es);
    if (sign == ss) {
        var sum = u64_add(big_e, small_e);
        if (u64_bit(sum, 56u) == 1u) {
            sum = sf64_shr_sticky(sum, 1);
            exp = exp + 1;
        }
        return sf64_round_ext(sign, exp, sum);
    }
    var diff = u64_sub(big_e, small_e);
    if (u64_eq0(diff)) { return vec2<u32>(0u, 0u); }
    loop {
        if (u64_bit(diff, 55u) != 0u || exp <= 1) { break; }
        diff = u64_shl(diff, 1u);
        exp = exp - 1;
    }
    return sf64_round_ext(sign, exp, diff);
}

fn sf64_sub(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> { return sf64_add(a, sf64_neg(b)); }

fn sf64_div(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
    let sa = sf64_unpack_sign(a);
    let ea = sf64_unpack_exp(a);
    let ma = sf64_unpack_mant(a);
    let sb = sf64_unpack_sign(b);
    let eb = sf64_unpack_exp(b);
    let mb = sf64_unpack_mant(b);
    let sign = sa ^ sb;
    if (u64_eq0(ma)) { return sf64_zero(sign); }
    var rem = ma;
    var q = vec2<u32>(0u, 0u);
    for (var i = 0; i < 56; i = i + 1) {
        q = u64_shl(q, 1u);
        if (u64_ge(rem, mb)) {
            rem = u64_sub(rem, mb);
            q.x = q.x | 1u;
        }
        rem = u64_shl(rem, 1u);
    }
    var exp = ea - eb + 1023;
    if (u64_bit(q, 55u) == 0u) {
        q = u64_shl(q, 1u);
        if (u64_ge(rem, mb)) {
            rem = u64_sub(rem, mb);
            q.x = q.x | 1u;
        }
        rem = u64_shl(rem, 1u);
        exp = exp - 1;
    }
    if (!u64_eq0(rem)) { q.x = q.x | 1u; }
    return sf64_round_ext(sign, exp, q);
}

fn sf64_lt(a: vec2<u32>, b: vec2<u32>) -> bool {
    let sa = sf64_sign(a);
    let sb = sf64_sign(b);
    let az = (a.y & 0x7fffffffu) == 0u && a.x == 0u;
    let bz = (b.y & 0x7fffffffu) == 0u && b.x == 0u;
    if (az && bz) { return false; }
    if (sa != sb) { return sa == 1u; }
    let mag_lt = (a.y & 0x7fffffffu) < (b.y & 0x7fffffffu)
        || (((a.y & 0x7fffffffu) == (b.y & 0x7fffffffu)) && a.x < b.x);
    if (sa == 0u) { return mag_lt; }
    return (!mag_lt) && (a.x != b.x || a.y != b.y);
}
fn sf64_gt(a: vec2<u32>, b: vec2<u32>) -> bool { return sf64_lt(b, a); }

fn sf64_round(x: vec2<u32>) -> vec2<u32> {
    let sign = sf64_sign(x);
    let exp = sf64_exp(x);
    if (exp == 0u) { return sf64_zero(sign); }
    if (exp >= 1023u + 52u) { return x; }
    if (exp < 1022u) { return sf64_zero(sign); }
    if (exp == 1022u) {
        // |x| in [0.5, 1): ties away from zero -> 1 if |x|>=0.5, which is always here except exactly? 0.5 rounds to 1.
        return vec2<u32>(0u, (sign << 31u) | 0x3ff00000u);
    }
    let shift = 1075u - exp; // fractional bits
    let bits_lo = x.x;
    let bits_hi = x.y & 0xfffffu;
    var mant = u64_or(vec2<u32>(bits_lo, bits_hi), vec2<u32>(0u, 1u << 20u));
    let frac_mask_shift = shift;
    // truncate toward zero, then apply ties away from zero
    let truncated = u64_shl(u64_shr(mant, frac_mask_shift), frac_mask_shift);
    let lost = u64_sub(mant, truncated);
    let half = u64_shl(vec2<u32>(1u, 0u), frac_mask_shift - 1u);
    var rounded = truncated;
    if (u64_ge(lost, half) && (!u64_eq0(lost))) {
        rounded = u64_add(truncated, u64_shl(vec2<u32>(1u, 0u), frac_mask_shift));
    }
    // rebuild
    var e = exp;
    if (u64_bit(rounded, 53u) == 1u) {
        rounded = u64_shr(rounded, 1u);
        e = e + 1u;
    }
    return vec2<u32>(rounded.x, (sign << 31u) | (e << 20u) | (rounded.y & 0xfffffu));
}

fn u128_from_u64_shl(a: vec2<u32>, n: u32) -> vec4<u32> {
    // a << n, n <= 64
    if (n == 0u) { return vec4<u32>(a.x, a.y, 0u, 0u); }
    if (n < 32u) {
        return vec4<u32>(a.x << n, (a.y << n) | (a.x >> (32u - n)), a.y >> (32u - n), 0u);
    }
    if (n == 32u) { return vec4<u32>(0u, a.x, a.y, 0u); }
    let m = n - 32u;
    return vec4<u32>(0u, a.x << m, (a.y << m) | (a.x >> (32u - m)), a.y >> (32u - m));
}
fn u128_ge(a: vec4<u32>, b: vec4<u32>) -> bool {
    if (a.w != b.w) { return a.w > b.w; }
    if (a.z != b.z) { return a.z > b.z; }
    if (a.y != b.y) { return a.y > b.y; }
    return a.x >= b.x;
}
fn u128_sub(a: vec4<u32>, b: vec4<u32>) -> vec4<u32> {
    let x0 = a.x - b.x;
    let br0 = select(0u, 1u, a.x < b.x);
    let x1a = a.y - b.y;
    let br1a = select(0u, 1u, a.y < b.y);
    let x1 = x1a - br0;
    let br1 = select(br1a, 1u, x1a < br0);
    let x2a = a.z - b.z;
    let br2a = select(0u, 1u, a.z < b.z);
    let x2 = x2a - br1;
    let br2 = select(br2a, 1u, x2a < br1);
    let x3 = a.w - b.w - br2;
    return vec4<u32>(x0, x1, x2, x3);
}
fn u128_shr2(a: vec4<u32>) -> vec4<u32> {
    return vec4<u32>(
        (a.x >> 2u) | (a.y << 30u),
        (a.y >> 2u) | (a.z << 30u),
        (a.z >> 2u) | (a.w << 30u),
        a.w >> 2u,
    );
}
fn u128_shl1_u64(a: vec2<u32>) -> vec2<u32> { return u64_shl(a, 1u); }

fn u128_eq0(a: vec4<u32>) -> bool { return a.x == 0u && a.y == 0u && a.z == 0u && a.w == 0u; }
fn u128_add(a: vec4<u32>, b: vec4<u32>) -> vec4<u32> {
    let t0 = a.x + b.x;
    let c0 = select(0u, 1u, t0 < a.x);
    let t1a = a.y + b.y;
    let c1a = select(0u, 1u, t1a < a.y);
    let t1 = t1a + c0;
    let c1 = c1a + select(0u, 1u, t1 < t1a);
    let t2a = a.z + b.z;
    let c2a = select(0u, 1u, t2a < a.z);
    let t2 = t2a + c1;
    let c2 = c2a + select(0u, 1u, t2 < t2a);
    return vec4<u32>(t0, t1, t2, a.w + b.w + c2);
}
fn u128_shr1(a: vec4<u32>) -> vec4<u32> {
    return vec4<u32>(
        (a.x >> 1u) | (a.y << 31u),
        (a.y >> 1u) | (a.z << 31u),
        (a.z >> 1u) | (a.w << 31u),
        a.w >> 1u,
    );
}

fn u128_isqrt_rem(n_in: vec4<u32>) -> array<vec4<u32>, 2> {
    var op = n_in;
    var res = vec4<u32>(0u, 0u, 0u, 0u);
    var one = vec4<u32>(0u, 0u, 0u, 1u << 30u);
    loop {
        if (u128_ge(op, one) || u128_eq0(one)) { break; }
        one = u128_shr2(one);
    }
    loop {
        if (u128_eq0(one)) { break; }
        let trial = u128_add(res, one);
        if (u128_ge(op, trial)) {
            op = u128_sub(op, trial);
            res = u128_add(u128_shr1(res), one);
        } else {
            res = u128_shr1(res);
        }
        one = u128_shr2(one);
    }
    return array<vec4<u32>, 2>(res, op);
}

fn sf64_sqrt(x: vec2<u32>) -> vec2<u32> {
    let sign = sf64_sign(x);
    if (sf64_exp(x) == 0u && u64_eq0(sf64_mant(x))) { return x; }
    if (sign == 1u) { return vec2<u32>(0u, 0x7ff80000u); }
    var exp = sf64_unpack_exp(x);
    var mant = sf64_unpack_mant(x);
    var unbiased = exp - 1023;
    if ((unbiased & 1) != 0) {
        mant = u64_shl(mant, 1u);
        unbiased = unbiased - 1;
        exp = exp - 1;
    }
    let rad = u128_from_u64_shl(mant, 56u);
    let sr = u128_isqrt_rem(rad);
    let s0 = vec2<u32>(sr[0].x, sr[0].y);
    var rem = !u128_eq0(sr[1]);
    var s = s0;
    loop {
        if (u64_ge(s, vec2<u32>(0u, 1u << 23u))) { break; } // s >= 2^55
        s = u64_shl(s, 1u);
    }
    loop {
        if (!u64_ge(s, vec2<u32>(0u, 1u << 24u))) { break; } // s < 2^56
        s = u64_shr(s, 1u);
    }
    var ext = s;
    if (rem) { ext.x = ext.x | 1u; }
    let out_exp = 1023 + unbiased / 2;
    return sf64_round_ext(0u, out_exp, ext);
}

fn sf64_round_even(x: vec2<u32>) -> vec2<u32> {
    let sign = sf64_sign(x);
    let exp = sf64_exp(x);
    if (exp == 0u) { return sf64_zero(sign); }
    if (exp >= 1023u + 52u) { return x; }
    if (exp < 1022u) { return sf64_zero(sign); }
    if (exp == 1022u) {
        let half = vec2<u32>(0u, 0x3fe00000u);
        let mag = sf64_abs(x);
        if (mag.x == half.x && mag.y == half.y) { return sf64_zero(sign); }
        return vec2<u32>(0u, (sign << 31u) | 0x3ff00000u);
    }
    let shift = 1075u - exp;
    var mant = u64_or(sf64_mant(x), vec2<u32>(0u, 1u << 20u));
    let truncated = u64_shl(u64_shr(mant, shift), shift);
    let lost = u64_sub(mant, truncated);
    let half = u64_shl(vec2<u32>(1u, 0u), shift - 1u);
    var rounded = truncated;
    if (u64_ge(lost, half) && !u64_eq0(lost)) {
        let lsb_set = u64_bit(truncated, shift) ;
        if (u64_gt_lost(lost, half) || lsb_set != 0u) {
            rounded = u64_add(truncated, u64_shl(vec2<u32>(1u, 0u), shift));
        }
    }
    var e = exp;
    if (u64_bit(rounded, 53u) == 1u) {
        rounded = u64_shr(rounded, 1u);
        e = e + 1u;
    }
    return vec2<u32>(rounded.x, (sign << 31u) | (e << 20u) | (rounded.y & 0xfffffu));
}
fn u64_gt_lost(a: vec2<u32>, b: vec2<u32>) -> bool {
    return a.y > b.y || (a.y == b.y && a.x > b.x);
}

fn sf64_to_i32(x: vec2<u32>) -> i32 {
    let sign = sf64_sign(x);
    let exp = sf64_exp(x);
    if (exp < 1023u) { return 0; }
    let shift = 1075u - exp;
    var mant = u64_or(sf64_mant(x), vec2<u32>(0u, 1u << 20u));
    var mag: u32;
    if (exp >= 1075u) {
        mag = u64_shl(mant, exp - 1075u).x;
    } else {
        mag = u64_shr(mant, shift).x;
    }
    if (sign == 1u) { return -i32(mag); }
    return i32(mag);
}

// IEEE f32 rounding for adapters without SHADER_F64.
// AgX keeps its own Dekker banks; this header only supplies pinned div/sqrt.

var<workgroup> ieee_round: array<atomic<u32>, 256>;
var<private> ieee_lane: u32;

fn ieee_pin(v: f32) -> f32 {
    let i = ieee_lane & 255u;
    atomicStore(&ieee_round[i], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&ieee_round[i]));
}

fn ieee_div(a: f32, b: f32) -> f32 {
    let q = ieee_pin(a / b);
    let inv = ieee_pin(1.0 / b);
    if (abs(b) >= 1.17549435e-38 && abs(b) <= 3.40282347e38
        && abs(inv) >= 1.17549435e-38 && abs(q) <= 3.40282347e38) {
        return ieee_pin(fma(ieee_pin(fma(-q, b, a)), inv, q));
    }
    return q;
}

fn ieee_sqrt(x: f32) -> f32 {
    if (x <= 0.0) { return x; }
    var y = ieee_pin(sqrt(x));
    let q = ieee_div(x, y);
    return ieee_pin(0.5 * ieee_pin(y + q));
}

// AgX twin. Tone-mapping scalars and the four matrices are the CPU commit.
// `pow` and `log2` are Dekker double-floats. A uniform LUT and the f32 builtins
// both miss the toe/shoulder cancellation: the residual is exactly zero in f32
// against UCRT, and any ulp of pow flips it into a step under power 0.01.
// f64 log2/exp2 builtins crash this Vulkan driver, so the series stays in f32.

struct AgxParams {
    black_relative_ev: f32,
    inv_range_in_ev: f32,
    curve_gamma: f32,
    toe_transition_x: f32,
    shoulder_transition_x: f32,
    slope: f32,
    intercept: f32,
    target_black: f32,
    target_white: f32,
    toe_scale: f32,
    toe_power: f32,
    toe_transition_y: f32,
    toe_fallback_coefficient: f32,
    toe_fallback_power: f32,
    shoulder_scale: f32,
    shoulder_power: f32,
    shoulder_transition_y: f32,
    shoulder_fallback_coefficient: f32,
    shoulder_fallback_power: f32,
    look_lift: f32,
    look_slope: f32,
    look_power: f32,
    look_saturation: f32,
    look_original_hue_mix_ratio: f32,
    need_convex_toe: u32,
    need_concave_shoulder: u32,
    look_tuned: u32,
    restore_hue: u32,
    same_profile: u32,
    width: u32,
    height: u32,
    stride: u32,
    mats: array<f32, 64>,
}

@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> params: AgxParams;

fn epsilon() -> f32 { return bitcast<f32>(0x358637bdu); }
fn inv_018() -> f32 { return bitcast<f32>(0x40b1c71cu); }
fn luma_r() -> f32 { return bitcast<f32>(0x3e88194du); }
fn luma_g() -> f32 { return bitcast<f32>(0x3f193552u); }
fn luma_b() -> f32 { return bitcast<f32>(0x3e0af81du); }
fn inv_six() -> f32 { return bitcast<f32>(0x3e2aaaabu); }
fn four() -> f32 { return bitcast<f32>(0x40800000u); }
fn clamp_lo() -> f32 { return bitcast<f32>((1u << 31u) | 0x49742400u); }
fn clamp_hi() -> f32 { return bitcast<f32>(0x49742400u); }

fn clampf(x: f32, lo: f32, hi: f32) -> f32 {
    if (x >= lo) {
        if (x <= hi) { return x; }
        return hi;
    }
    return lo;
}

fn fmax(a: f32, b: f32) -> f32 {
    if (a != a) { return b; }
    if (b != b) { return a; }
    if (a > b) { return a; }
    return b;
}

fn fmin(a: f32, b: f32) -> f32 {
    if (a != a) { return b; }
    if (b != b) { return a; }
    if (a < b) { return a; }
    return b;
}

var<workgroup> pin_bits: array<atomic<u32>, 1024>;
var<private> pin_i: u32;

// One slot per lane is not enough: independent chains in the same invocation
// share it, and the driver interleaves the stores. `bank` selects a lane-private
// column so a chain cannot read another chain's value.
fn pin_at(bank: u32, v: f32) -> f32 {
    let i = pin_i + bank * 256u;
    atomicStore(&pin_bits[i], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&pin_bits[i]));
}

fn pin(v: f32) -> f32 {
    return pin_at(0u, v);
}

fn split_f(a: f32) -> vec2<f32> {
    let c = pin(4097.0 * a);
    let hi = pin(c - pin(c - a));
    return vec2<f32>(hi, pin(a - hi));
}

fn two_prod(a: f32, b: f32) -> vec2<f32> {
    let p = pin(a * b);
    let as_ = split_f(a);
    let bs = split_f(b);
    var t = pin(-p + pin(as_.x * bs.x));
    t = pin(t + pin(as_.x * bs.y));
    t = pin(t + pin(as_.y * bs.x));
    return vec2<f32>(p, pin(t + pin(as_.y * bs.y)));
}

fn two_sum(a: f32, b: f32) -> vec2<f32> {
    // Knuth. f64(a)+f64(b) is a different rounding and breaks the UCRT pow bits
    // the toe cancellation needs. Pins keep each step from folding to zero.
    let s = pin(a + b);
    let bb = pin(s - a);
    return vec2<f32>(s, pin(pin(a - pin(s - bb)) + pin(b - bb)));
}

fn df_add(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let s = two_sum(a.x, b.x);
    return two_sum(s.x, pin(pin(s.y + a.y) + b.y));
}

fn df_mul_f(a: vec2<f32>, b: f32) -> vec2<f32> {
    let p = two_prod(a.x, b);
    return two_sum(p.x, pin(p.y + pin(a.y * b)));
}

fn df_mul(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let p = two_prod(a.x, b.x);
    return two_sum(p.x, pin(pin(p.y + pin(a.x * b.y)) + pin(a.y * b.x)));
}

fn ln_df(x: f32) -> vec2<f32> {
    let bits = bitcast<u32>(x);
    var e = i32((bits >> 23u) & 0xffu) - 127;
    var f = bitcast<f32>((bits & 0x007fffffu) | 0x3f800000u);
    if (f > bitcast<f32>(0x3fb504f3u)) { f = f * 0.5; e = e + 1; }
    let s = f - 1.0;
    var term = vec2<f32>(s, 0.0);
    var sum = term;
    var sign = -1.0;
    for (var n = 2; n < 16; n = n + 1) {
        term = df_mul(term, vec2<f32>(s, 0.0));
        sum = df_add(sum, df_mul_f(term, sign / f32(n)));
        sign = -sign;
    }
    return df_add(df_mul_f(vec2<f32>(bitcast<f32>(0x3f317218u), bitcast<f32>(0xb102e308u)), f32(e)), sum);
}

fn log2_df(x: f32) -> vec2<f32> {
    return df_mul(ln_df(x), vec2<f32>(bitcast<f32>(0x3fb8aa3bu), bitcast<f32>(0x32a57060u)));
}

fn sf64_ln2() -> vec2<u32> { return vec2<u32>(0xfefa39efu, 0x3fe62e42u); }
fn sf64_sqrt2() -> vec2<u32> { return vec2<u32>(0x667f3bcdu, 0x3ff6a09eu); }

fn log2_matched(x: f32) -> f32 {
    return sf64_to_f32(sf64_div(ln_sf64(sf64_from_f32(x)), sf64_ln2()));
}

fn exp_df(a: vec2<f32>) -> f32 {
    let ln2 = bitcast<f32>(0x3f317218u);
    let q = pin(a.x * pin(1.0 / ln2));
    let nf = pin(select(ceil(pin(q - 0.5)), floor(pin(q + 0.5)), q >= 0.0));
    let nh = two_prod(nf, ln2);
    var r = df_add(a, vec2<f32>(-nh.x, -nh.y));
    r = df_add(r, vec2<f32>(-nf * bitcast<f32>(0xb102e308u), 0.0));
    var term = r;
    var sum = df_add(vec2<f32>(1.0, 0.0), r);
    for (var k = 2; k < 12; k = k + 1) {
        term = df_mul_f(df_mul(term, r), 1.0 / f32(k));
        sum = df_add(sum, term);
    }
    let n = i32(nf);
    if (n >= 128) { return bitcast<f32>(0x7f800000u); }
    if (n <= -127) { return 0.0; }
    let scale = bitcast<f32>(u32(n + 127) << 23u);
    return pin(fma(sum.x, scale, pin(sum.y * scale)));
}

fn pow_df(x: f32, y: f32) -> f32 {
    if (!(x > 0.0)) {
        if (x == 0.0 && y > 0.0) { return 0.0; }
        if (x == 0.0 && y == 0.0) { return 1.0; }
        return bitcast<f32>(0x7fc00000u);
    }
    let lg = df_mul_f(log2_df(x), y);
    let a = df_mul(lg, vec2<f32>(bitcast<f32>(0x3f317218u), bitcast<f32>(0xb102e308u)));
    return exp_df(a);
}

fn sanitise(x: f32) -> f32 {
    if (x != x) { return 0.0; }
    return clampf(x, clamp_lo(), clamp_hi());
}

fn floor_f(x: f32) -> f32 {
    if (abs(x) >= 8388608.0) { return x; }
    let i = i32(x);
    let f = f32(i);
    if (f > x) { return f - 1.0; }
    return f;
}

fn mat_at(base: u32, k: u32, r: u32) -> f32 {
    return params.mats[base + k * 4u + r];
}

fn add2(a: f32, b: f32) -> f32 {
    return pin(a + b);
}

fn mul2(a: f32, b: f32) -> f32 {
    return sf64_to_f32(sf64_mul(sf64_from_f32(a), sf64_from_f32(b)));
}

fn div2(a: f32, b: f32) -> f32 {
    return sf64_to_f32(sf64_div(sf64_from_f32(a), sf64_from_f32(b)));
}

fn apply_m(base: u32, x: f32, y: f32, z: f32) -> vec3<f32> {
    let a0 = mul2(mat_at(base, 0u, 0u), x);
    let a1 = mul2(mat_at(base, 1u, 0u), y);
    let a2 = mul2(mat_at(base, 2u, 0u), z);
    let o0 = add2(add2(a0, a1), a2);
    let b0 = mul2(mat_at(base, 0u, 1u), x);
    let b1 = mul2(mat_at(base, 1u, 1u), y);
    let b2 = mul2(mat_at(base, 2u, 1u), z);
    let o1 = add2(add2(b0, b1), b2);
    let c0 = mul2(mat_at(base, 0u, 2u), x);
    let c1 = mul2(mat_at(base, 1u, 2u), y);
    let c2 = mul2(mat_at(base, 2u, 2u), z);
    let o2 = add2(add2(c0, c1), c2);
    return vec3<f32>(o0, o1, o2);
}

fn sf64_ge(a: vec2<u32>, b: vec2<u32>) -> bool { return !sf64_lt(a, b); }
fn sf64_le(a: vec2<u32>, b: vec2<u32>) -> bool { return !sf64_gt(a, b); }

fn ln_sf64(x: vec2<u32>) -> vec2<u32> {
    var f = x;
    var e: i32 = 0;
    let k1024 = sf64_from_f32(1024.0);
    let kinv1024 = sf64_from_f32(1.0 / 1024.0);
    let k2 = sf64_from_f32(2.0);
    let khalf = sf64_from_f32(0.5);
    let k1 = sf64_from_f32(1.0);
    for (var i = 0; i < 20; i = i + 1) {
        if (sf64_ge(f, k1024)) { f = sf64_mul(f, kinv1024); e = e + 10; }
    }
    for (var i = 0; i < 20; i = i + 1) {
        if (sf64_lt(f, kinv1024)) { f = sf64_mul(f, k1024); e = e - 10; }
    }
    for (var i = 0; i < 16; i = i + 1) {
        if (sf64_ge(f, k2)) { f = sf64_mul(f, khalf); e = e + 1; }
    }
    for (var i = 0; i < 16; i = i + 1) {
        if (sf64_lt(f, k1)) { f = sf64_mul(f, k2); e = e - 1; }
    }
    if (sf64_gt(f, sf64_sqrt2())) { f = sf64_mul(f, khalf); e = e + 1; }
    let s = sf64_sub(f, k1);
    var term = s;
    var sum = s;
    var sign = sf64_from_f32(-1.0);
    for (var n = 2; n < 40; n = n + 1) {
        term = sf64_mul(term, s);
        sum = sf64_add(sum, sf64_mul(term, sf64_div(sign, sf64_from_i32(n))));
        sign = sf64_neg(sign);
    }
    return sf64_add(sum, sf64_mul(sf64_from_i32(e), sf64_ln2()));
}

fn exp_sf64(a: vec2<u32>) -> vec2<u32> {
    let ln2 = sf64_ln2();
    let q = sf64_div(a, ln2);
    let qf = sf64_to_f32(q);
    let nf = select(ceil(qf - 0.5), floor(qf + 0.5), qf >= 0.0);
    let r = sf64_sub(a, sf64_mul(sf64_from_f32(nf), ln2));
    var term = sf64_from_f32(1.0);
    var sum = sf64_from_f32(1.0);
    for (var k = 1; k < 24; k = k + 1) {
        term = sf64_div(sf64_mul(term, r), sf64_from_i32(k));
        sum = sf64_add(sum, term);
    }
    let n = i32(nf);
    if (n >= 1023) { return sf64_mul(sf64_from_f32(1e30), sf64_from_f32(1e30)); }
    if (n <= -1022) { return sf64_from_f32(0.0); }
    var scale = sf64_from_f32(1.0);
    if (n >= 0) {
        for (var i = 0; i < n; i = i + 1) { scale = sf64_mul(scale, sf64_from_f32(2.0)); }
    } else {
        for (var i = 0; i < -n; i = i + 1) { scale = sf64_mul(scale, sf64_from_f32(0.5)); }
    }
    return sf64_mul(sum, scale);
}

fn pow_gamma(x: f32, y: f32) -> f32 {
    if (!(x > 0.0)) { return 0.0; }
    return sf64_to_f32(exp_sf64(sf64_mul(sf64_from_f32(y), ln_sf64(sf64_from_f32(x)))));
}

fn gamma_pow(x: f32) -> f32 {
    let y = fmax(0.0, x);
    if (params.curve_gamma == 0.0) { return 1.0; }
    // f64 exp(y*ln(x)) matches UCRT powf on the values Dekker misses once a
    // slope of 10 has pushed the base above 1, where one ulp is already > 1e-5.
    return pow_gamma(y, params.curve_gamma);
}

fn apply_log(x: f32) -> f32 {
    let x_rel = fmax(epsilon(), pin(x * inv_018()));
    let mapped = pin(pin(log2_matched(x_rel) - params.black_relative_ev) * params.inv_range_in_ev);
    return clampf(mapped, 0.0, 1.0);
}

fn pow_real(base: f32, exp: f32) -> f32 {
    if (base < 0.0) {
        // UCRT powf is NaN for a negative base and a non-integer exponent.
        // The curve clamp then takes target_black, matching the CPU.
        let whole = floor(exp);
        if (exp != whole) { return bitcast<f32>(0x7fc00000u); }
        let mag = pow_df(-base, exp);
        let odd = (i32(whole) & 1) != 0;
        if (odd) { return -mag; }
        return mag;
    }
    return pow_df(base, exp);
}

fn scaled_sigmoid(x: f32, scale: f32, power: f32, tx: f32, ty: f32) -> f32 {
    // GPU `/` is about 1 ulp high of divss. One ulp of u leaves a dust residual
    // that look power 0.01 lifts to about 0.68.
    let u = pin(div2(pin(params.slope * add2(x, -tx)), scale));
    let z = pow_real(u, power);
    let inv_power = div2(1.0, power);
    // Exact f32 cancellation (brightness at the stop) must stay exact: gamma 0.01
    // turns a leftover ulp into a step. Everywhere else the f64 pow stays with UCRT.
    let prod = pin(pin(u * scale) * pow_df(add2(1.0, z), -inv_power));
    if (!(u > 0.0)) { return add2(prod, ty); }
    let zf = pow_gamma(u, power);
    let wide = add2(pin(pin(u * scale) * pow_gamma(add2(1.0, zf), -inv_power)), ty);
    // Exact f32 zero is the brightness stop. A clearly positive wide sum is a real toe.
    if (add2(prod, ty) == 0.0 && wide <= 1.0e-6) { return 0.0; }
    return wide;
}

fn apply_curve(x: f32) -> f32 {
    var result = 0.0;
    if (x < params.toe_transition_x) {
        if (params.need_convex_toe != 0u) {
            if (x < 0.0) {
                result = params.target_black;
            } else {
                result = params.target_black + fmax(0.0, pin(params.toe_fallback_coefficient * pow_gamma(x, params.toe_fallback_power)));
            }
        } else {
            result = scaled_sigmoid(x, params.toe_scale, params.toe_power, params.toe_transition_x, params.toe_transition_y);
        }
    } else if (x <= params.shoulder_transition_x) {
        result = add2(pin(params.slope * x), params.intercept);
    } else if (params.need_concave_shoulder != 0u) {
        if (x >= 1.0) {
            result = params.target_white;
        } else {
            result = params.target_white - fmax(0.0, pin(params.shoulder_fallback_coefficient * pow_gamma(1.0 - x, params.shoulder_fallback_power)));
        }
    } else {
        result = scaled_sigmoid(x, params.shoulder_scale, params.shoulder_power, params.shoulder_transition_x, params.shoulder_transition_y);
    }
    return clampf(result, params.target_black, params.target_white);
}

fn slope_lift(x: f32) -> f32 {
    let m = div2(params.look_slope, add2(1.0, params.look_lift));
    return pin(mul2(add2(x, params.look_lift), m));
}

fn agx_look(r: ptr<function, f32>, g: ptr<function, f32>, b: ptr<function, f32>) {
    var x = slope_lift(*r);
    var y = slope_lift(*g);
    var z = slope_lift(*b);
    // powf(v, 1) is v. The Dekker pow of exponent 1 is not, and slope or
    // saturation of 10 turns that residual into the 1e-5 miss.
    if (x > 0.0 && params.look_power != 1.0) { x = pow_gamma(x, params.look_power); }
    if (y > 0.0 && params.look_power != 1.0) { y = pow_gamma(y, params.look_power); }
    if (z > 0.0 && params.look_power != 1.0) { z = pow_gamma(z, params.look_power); }
    let luma = apply_m(0u, x, y, z).y;
    let sat = params.look_saturation;
    *r = add2(luma, mul2(sat, add2(x, -luma)));
    *g = add2(luma, mul2(sat, add2(y, -luma)));
    *b = add2(luma, mul2(sat, add2(z, -luma)));
}

fn compress_gamut(r: ptr<function, f32>, g: ptr<function, f32>, b: ptr<function, f32>) {
    let rr = *r;
    let gg = *g;
    let bb = *b;
    let max_rgb = fmax(fmax(rr, gg), bb);
    let o0 = add2(max_rgb, -rr);
    let o1 = add2(max_rgb, -gg);
    let o2 = add2(max_rgb, -bb);
    let max_opp = fmax(fmax(o0, o1), o2);
    let t1 = add2(mul2(bb, luma_b()), max_opp);
    let t2 = add2(mul2(o1, luma_g()), mul2(o0, luma_r()));
    let d = add2(add2(mul2(luma_r(), rr), mul2(luma_g(), gg)), -mul2(o2, luma_b()));
    let y_comp = add2(add2(t1, -t2), d);
    let min_rgb = fmin(fmin(rr, gg), bb);
    let offset = fmax(-min_rgb, 0.0);
    let ro = add2(rr, offset);
    let go = add2(gg, offset);
    let bo = add2(bb, offset);
    let max_off = fmax(fmax(ro, go), bo);
    let oo0 = add2(max_off, -ro);
    let oo1 = add2(max_off, -go);
    let oo2 = add2(max_off, -bo);
    let max_inv = fmax(fmax(oo0, oo1), oo2);
    let u1 = add2(mul2(bo, luma_b()), max_inv);
    let u2 = add2(mul2(oo1, luma_g()), mul2(oo0, luma_r()));
    let ud = add2(add2(mul2(luma_r(), ro), mul2(luma_g(), go)), -mul2(oo2, luma_b()));
    let y_new = add2(add2(u1, -u2), ud);
    var ratio = 1.0;
    if (y_new > y_comp && y_new > epsilon()) {
        ratio = div2(y_comp, y_new);
    }
    *r = mul2(ratio, ro);
    *g = mul2(ratio, go);
    *b = mul2(ratio, bo);
}

fn rgb_2_hue(r: f32, g: f32, b: f32, mx: f32, delta: f32) -> f32 {
    var hue = 0.0;
    if (r == mx) {
        hue = div2(add2(g, -b), delta);
    } else if (g == mx) {
        hue = add2(2.0, div2(add2(b, -r), delta));
    } else {
        hue = add2(four(), div2(add2(r, -g), delta));
    }
    hue = pin(hue * inv_six());
    return add2(hue, -floor_f(hue));
}

fn rgb_2_hsv(r: f32, g: f32, b: f32) -> vec3<f32> {
    let mn = fmin(fmin(r, g), b);
    let mx = fmax(fmax(r, g), b);
    let delta = add2(mx, -mn);
    var s = 0.0;
    var h = 0.0;
    if (abs(mx) > epsilon() && abs(delta) > epsilon()) {
        s = div2(delta, mx);
        h = rgb_2_hue(r, g, b, mx, delta);
    }
    return vec3<f32>(h, s, mx);
}

fn hue_2_rgb(h: f32, c: f32, m: f32) -> vec3<f32> {
    let hh = pin(h * 6.0);
    let i = floor_f(hh);
    let f = pin(hh - i);
    let fc = pin(f * c);
    let top = pin(c + m);
    let inc = pin(fc + m);
    let dec = pin(top - fc);
    let idx = i32(i);
    if (idx == 0) { return vec3<f32>(top, inc, m); }
    if (idx == 1) { return vec3<f32>(dec, top, m); }
    if (idx == 2) { return vec3<f32>(m, top, inc); }
    if (idx == 3) { return vec3<f32>(m, dec, top); }
    if (idx == 4) { return vec3<f32>(inc, m, top); }
    return vec3<f32>(top, m, dec);
}

fn remainder1(x: f32) -> f32 {
    let n = x;
    let f = floor(n);
    let frac = n - f;
    var r = f;
    if (frac > 0.5) {
        r = f + 1.0;
    } else if (frac < 0.5) {
        r = f;
    } else {
        let bits = i32(f);
        if ((bits & 1) == 0) { r = f; } else { r = f + 1.0; }
    }
    return x - r;
}

fn lerp_hue(original: f32, processed: f32, mix: f32) -> f32 {
    let dist = remainder1(add2(processed, -original));
    let mixed = add2(pin((1.0 - mix) * dist), original);
    return add2(mixed, -floor_f(mixed));
}

@compute @workgroup_size(16, 16, 1)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    ieee_lane = lid;
    pin_i = lid;
    if (gid.x >= params.width || gid.y >= params.height) {
        return;
    }
    let i = gid.y * params.stride + gid.x;
    let p = src[i];
    let a = sanitise(p.w);
    var r = sanitise(p.x);
    var g = sanitise(p.y);
    var b = sanitise(p.z);
    if (params.same_profile == 0u) {
        let q = apply_m(16u, r, g, b);
        r = q.x; g = q.y; b = q.z;
    }
    compress_gamut(&r, &g, &b);
    let rend = apply_m(32u, r, g, b);
    r = rend.x; g = rend.y; b = rend.z;

    var h_before = 0.0;
    if (params.restore_hue != 0u) {
        h_before = rgb_2_hsv(r, g, b).x;
    }
    r = apply_curve(apply_log(r));
    g = apply_curve(apply_log(g));
    b = apply_curve(apply_log(b));
    if (params.look_tuned != 0u) {
        agx_look(&r, &g, &b);
    }
    r = gamma_pow(r);
    g = gamma_pow(g);
    b = gamma_pow(b);
    if (params.restore_hue != 0u) {
        let hsv = rgb_2_hsv(r, g, b);
        let h = lerp_hue(h_before, hsv.x, params.look_original_hue_mix_ratio);
        let c = pin(hsv.y * hsv.z);
        let rgb = hue_2_rgb(h, c, add2(hsv.z, -c));
        r = rgb.x; g = rgb.y; b = rgb.z;
    }
    let out_rgb = apply_m(48u, r, g, b);
    dst[i] = vec4<f32>(out_rgb.x, out_rgb.y, out_rgb.z, a);
}
