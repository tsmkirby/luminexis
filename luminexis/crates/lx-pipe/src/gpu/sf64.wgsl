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
