// Darktable xtrans.c, with the shipped worker's f32 operation ordering.
const TILE: i32 = 122;
const AREA: i32 = TILE * TILE;
const LANES: i32 = 128;

struct Tile {
    base: i32,
    top: i32,
    left: i32,
    rows: i32,
    cols: i32,
    pad: i32,
    dirs: i32,
}

fn rgb(t: Tile, d: i32, p: i32, c: i32) -> f32 {
    return scratch[t.base + (3 * d + c) * AREA + p];
}

fn put(t: Tile, d: i32, p: i32, c: i32, value: f32) {
    scratch[t.base + (3 * d + c) * AREA + p] = value;
}

fn aux(t: Tile, plane: i32, p: i32) -> i32 {
    return t.base + (3 * t.dirs + plane) * AREA + p;
}

fn hx(row: i32, col: i32, index: i32) -> i32 {
    return lookup[((row + 600) % 3 * 3 + (col + 600) % 3) * 8 + index];
}

fn inset(t: Tile, y: i32, x: i32, pad: i32) -> bool {
    return y >= pad && x >= pad && y < t.rows - pad && x < t.cols - pad;
}

fn mirror(x: i32, ext: i32) -> i32 {
    return select(abs(x), 2 * ext - x - 2, x >= ext);
}

fn mirrored_sample(y: i32, x: i32, color: u32) -> f32 {
    if inside(y, x) { return sample(y, x); }
    let cy = mirror(y, params[1]);
    let cx = mirror(x, params[0]);
    if fc(cy, cx) == color { return sample(cy, cx); }
    var sum = 0.0;
    var count = 0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let sy = mirror(y + dy, params[1]);
            let sx = mirror(x + dx, params[0]);
            if fc(sy, sx) == color {
                sum += sample(sy, sx);
                count++;
            }
        }
    }
    return divide(sum, f32(count));
}

fn scan_six_greens(t: Tile, p: i32) -> vec2<f32> {
    let row = t.top + p / TILE;
    let col = t.left + p % TILE;
    var low = 3.402823466e+38;
    var high = 0.0;
    for (var k = 0; k < 6; k++) {
        let g = rgb(t, 0, p + hx(row, col, k), 1);
        low = min(low, g);
        high = max(high, g);
    }
    return vec2(low, high);
}

fn green_bounds(t: Tile, p: i32, partner: i32) -> vec2<f32> {
    if partner < 0 { return vec2(0.0); }
    let first = scan_six_greens(t, partner);
    // A zero upper bound makes the source scan read the second site's
    // neighbors, carrying the first site's zero lower bound with it.
    if first.y == 0.0 && partner != p {
        return vec2(0.0, scan_six_greens(t, p).y);
    }
    return first;
}

fn clamp_green(t: Tile, p: i32, value: f32) -> f32 {
    return min(max(value, scratch[aux(t, 0, p)]), scratch[aux(t, 1, p)]);
}

fn initial_green(t: Tile, p: i32, row: i32, col: i32, c: i32) {
    let a = hx(row, col, 0);
    let b = hx(row, col, 1);
    let h2 = hx(row, col, 2);
    let h3 = hx(row, col, 3);
    let center = rgb(t, 0, p, c);
    var g = array<f32, 4>();
    g[0] = mul(0.6796875, rgb(t, 0, p + b, 1) + rgb(t, 0, p + a, 1))
         - mul(0.1796875, rgb(t, 0, p + 2 * b, 1) + rgb(t, 0, p + 2 * a, 1));
    g[1] = add(mul(0.87109375, rgb(t, 0, p + h3, 1)), mul(rgb(t, 0, p + h2, 1), 0.13))
         + mul(0.359375, sub(center, rgb(t, 0, p - h2, c)));
    for (var d = 2; d < 4; d++) {
        let k = hx(row, col, d + 2);
        g[d] = add(mul(0.640625, rgb(t, 0, p + k, 1)), mul(0.359375, rgb(t, 0, p - 2 * k, 1)))
             + mul(0.12890625, sub(mul(2.0, center), rgb(t, 0, p + 3 * k, c)) - rgb(t, 0, p - 3 * k, c));
    }
    let shift = i32((row - lookup[72]) % 3 == 0);
    for (var d = 0; d < 4; d++) {
        put(t, d ^ shift, p, 1, clamp_green(t, p, g[d]));
    }
}

fn refine_green(t: Tile, p: i32, row: i32, col: i32, c: i32) {
    let shift = i32((row - lookup[72]) % 3 == 0);
    for (var d = 1; d < 4; d++) {
        let delta = hx(row, col, d + 2);
        let k = 4 + (d ^ shift);
        let near = p + delta;
        let far = p - 2 * delta;
        let far_minus_near = sub(rgb(t, k, far, 1), mul(2.0, rgb(t, k, near, c)));
        let near_plus_center = add(mul(2.0, rgb(t, k, near, 1)), mul(3.0, rgb(t, k, p, c)));
        let g = add(far_minus_near, sub(near_plus_center, rgb(t, k, far, c)));
        put(t, k, p, 1, clamp_green(t, p, mul(g, 1.0 / 3.0)));
    }
}

fn sq(x: f32) -> f32 { return mul(x, x); }

fn solitary(t: Tile, p: i32, row: i32, col: i32, candidate_base: i32) {
    var c = i32(fc(row, col + 1));
    var colors = array<vec2<f32>, 6>();
    var diff = array<f32, 6>();
    var step = 1;
    var d = candidate_base;
    for (var k = 0; k < 6; k++) {
        var terms: array<vec2<f32>, 2>;
        for (var i = 0; i < 2; i++) {
            let delta = step << u32(i);
            let a = p + delta;
            let b = p - delta;
            let g = sub(sub(mul(2.0, rgb(t, d, p, 1)), rgb(t, d, a, 1)), rgb(t, d, b, 1));
            let color = add(rgb(t, d, a, c), rgb(t, d, b, c)) + g;
            if c == 0 { colors[k].x = color; }
            else { colors[k].y = color; }
            if k > 1 {
                let ga = rgb(t, d, a, 1);
                let gb = rgb(t, d, b, 1);
                let ca = rgb(t, d, a, c);
                let cb = rgb(t, d, b, c);
                var delta = add(sub(ga, gb), sub(cb, ca));
                if (k & 1) == 0 {
                    delta = sub(sub(add(ga, cb), ca), gb);
                }
                terms[i] = vec2<f32>(sq(delta), sq(g));
            }
            c ^= 2;
        }
        if k > 1 {
            if (k & 1) == 0 {
                diff[k] = add(add(terms[1].x, terms[0].y), add(terms[1].y, terms[0].x));
            } else {
                diff[k] = add(add(terms[0].x, terms[1].x), add(terms[0].y, terms[1].y));
            }
        }
        if k < 2 || (k & 1) != 0 {
            var choice = k;
            if k > 1 && diff[k - 1] < diff[k] { choice--; }
            put(t, d, p, 0, colors[choice].x * 0.5);
            put(t, d, p, 2, colors[choice].y * 0.5);
            d++;
        }
        step ^= TILE ^ 1;
        c ^= 2;
    }
}

fn opposite(t: Tile, p: i32, row: i32, color: i32, candidate_base: i32) {
    let c = select(1, TILE, (row - lookup[72]) % 3 != 0);
    let h = 3 * (c ^ TILE ^ 1);
    for (var d = 0; d < 4; d++) {
        let k = candidate_base + d;
        let g = rgb(t, k, p, 1);
        var i = c;
        if d < 2 && ((d ^ c) & 1) == 0 &&
           abs(g - rgb(t, k, p + c, 1)) + abs(g - rgb(t, k, p - c, 1)) >=
           2.0 * (abs(g - rgb(t, k, p + h, 1)) + abs(g - rgb(t, k, p - h, 1))) {
            i = h;
        }
        let chroma = add(rgb(t, k, p + i, color), rgb(t, k, p - i, color));
        let v = add(chroma, mul(2.0, g)) - add(rgb(t, k, p + i, 1), rgb(t, k, p - i, 1));
        put(t, k, p, color, v * 0.5);
    }
}

fn green_block(t: Tile, p: i32, row: i32, col: i32, candidate_base: i32) {
    for (var d = 0; d < t.dirs / 2; d++) {
        let k = candidate_base + d;
        let da = hx(row, col, d * 2);
        let db = hx(row, col, d * 2 + 1);
        let a = p + da;
        let b = p + db;
        let g = rgb(t, k, p, 1);
        if da + db != 0 {
            let delta = sub(mul(3.0, g), add(mul(2.0, rgb(t, k, a, 1)), rgb(t, k, b, 1)));
            for (var c = 0; c < 3; c += 2) {
                let chroma = add(mul(2.0, rgb(t, k, a, c)), rgb(t, k, b, c));
                put(t, k, p, c, mul(add(chroma, delta), 1.0 / 3.0));
            }
        } else {
            let delta = sub(sub(mul(2.0, g), rgb(t, k, a, 1)), rgb(t, k, b, 1));
            for (var c = 0; c < 3; c += 2) {
                put(t, k, p, c, mul(add(add(rgb(t, k, a, c), rgb(t, k, b, c)), delta), 0.5));
            }
        }
    }
}

fn yuv(t: Tile, d: i32, p: i32, pad: i32) -> vec3<f32> {
    let r = rgb(t, d, p, 0);
    let g = rgb(t, d, p, 1);
    let b = rgb(t, d, p, 2);
    let vector_lane = p % TILE - pad < (t.cols - 2 * pad) / 2 * 2;
    let red = mul(0.2627, r);
    let green = mul(0.6780, g);
    let blue = mul(0.0593, b);
    let y = select(add(add(red, green), blue), add(add(blue, green), red), vector_lane);
    return vec3(y, mul(sub(b, y), 0.56433), mul(sub(r, y), 0.67815));
}

// Store the narrow, two-lane epilogue's YUV neighborhood on WGSL devices.
// A driver may otherwise fold the neighboring chroma multiplies into their
// sum even when the individually rounded YUV values are also observable.
const EPILOGUE_WIDTH: i32 = 4;
const EPILOGUE_WORDS: i32 = TILE * EPILOGUE_WIDTH * 3;
fn epilogue_slot(t: Tile, d: i32, y: i32, x: i32) -> i32 {
    return t.base + (5 * t.dirs + 2) * AREA
         + d * EPILOGUE_WORDS + (y * EPILOGUE_WIDTH + x) * 3;
}

fn epilogue_yuv(t: Tile, d: i32, p: i32, start: i32) -> vec3<f32> {
    let slot = epilogue_slot(t, d, p / TILE, p % TILE - start);
    return vec3(scratch[slot], scratch[slot + 1], scratch[slot + 2]);
}

fn derivative(t: Tile, p: i32, x: i32, d: i32, pad: i32) -> f32 {
    let f = array<i32, 4>(1, TILE, TILE + 1, TILE - 1)[d % 4];
    let cols = t.cols - 2 * pad;
    let first_pair = pad + cols / 4 * 4;
    let paired = x >= first_pair && x < pad + cols / 2 * 2;
    var center: vec3<f32>;
    var before: vec3<f32>;
    var after: vec3<f32>;
    if !native_rounding && paired {
        center = epilogue_yuv(t, d, p, first_pair - 1);
        before = epilogue_yuv(t, d, p - f, first_pair - 1);
        after = epilogue_yuv(t, d, p + f, first_pair - 1);
    } else {
        center = yuv(t, d, p, pad - 1);
        before = yuv(t, d, p - f, pad - 1);
        after = yuv(t, d, p + f, pad - 1);
    }
    center = vec3(mul(2.0, center.x), mul(2.0, center.y), mul(2.0, center.z));
    if paired {
        let delta = vec3(sub(center.x, add(after.x, before.x)),
                         sub(center.y, add(after.y, before.y)),
                         sub(center.z, add(after.z, before.z)));
        return add(add(sq(delta.z), sq(delta.y)), sq(delta.x));
    }
    let delta = vec3(sub(sub(center.x, after.x), before.x),
                     sub(sub(center.y, after.y), before.y),
                     sub(sub(center.z, after.z), before.z));
    return add(add(sq(delta.x), sq(delta.y)), sq(delta.z));
}

fn choose(t: Tile, p: i32) -> vec4<f32> {
    var hm = array<i32, 8>();
    var high = 0;
    for (var d = 0; d < t.dirs; d++) {
        let base = aux(t, 2 + d, p);
        for (var y = -2; y <= 2; y++) {
            hm[d] += i32(scratch[base + y * TILE]);
        }
        high = max(high, hm[d]);
    }
    let threshold = high - (high >> 3u);
    for (var d = 0; d < t.dirs - 4; d++) {
        if hm[d] < hm[d + 4] { hm[d] = 0; }
        else if hm[d] > hm[d + 4] { hm[d + 4] = 0; }
    }
    var avg = vec3<f32>(0.0);
    var count = 0;
    for (var d = 0; d < t.dirs; d++) {
        if hm[d] >= threshold {
            avg += vec3(rgb(t, d, p, 0), rgb(t, d, p, 1), rgb(t, d, p, 2));
            count++;
        }
    }
    return vec4(max(vec3<f32>(0.0), avg * divide(1.0, f32(count))), 0.0);
}

@compute @workgroup_size(128)
fn markesteijn(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let id = params[2] + i32(group.x);
    let pad = params[3];
    let dirs = params[4];
    let stride = TILE - 2 * pad;
    let top = id / params[5] * stride - pad;
    let left = id % params[5] * stride - pad;
    let t = Tile(i32(group.x) * ((5 * dirs + 2) * AREA + dirs * EPILOGUE_WORDS), top, left,
                 min(TILE, params[1] + pad - top), min(TILE, params[0] + pad - left), pad, dirs);
    let rb_pad = select(6, 5, dirs == 8);
    let block_pad = select(8, 4, dirs == 8);
    let drv_pad = select(9, 14, dirs == 8);
    let passes = select(1, 3, dirs == 8);
    let green_pairs = lookup[74 + id];
    for (var p = i32(lane); p < AREA; p += LANES) {
        let y = p / TILE;
        let x = p % TILE;
        var src = vec3<f32>(0.0);
        if inset(t, y, x, 0) {
            let c = fc(top + y, left + x);
            let value = mirrored_sample(top + y, left + x, c);
            src = select(vec3<f32>(0.0), vec3<f32>(value), vec3<u32>(c) == vec3<u32>(0u, 1u, 2u));
        }
        for (var d = 0; d < 4; d++) {
            for (var c = 0; c < 3; c++) { put(t, d, p, c, src[c]); }
        }
    }
    storageBarrier();
    for (var p = i32(lane); p < AREA; p += LANES) {
        let bounds = green_bounds(t, p, lookup[green_pairs + p]);
        scratch[aux(t, 0, p)] = bounds.x;
        scratch[aux(t, 1, p)] = bounds.y;
    }
    storageBarrier();
    for (var p = i32(lane); p < AREA; p += LANES) {
        let y = p / TILE;
        let x = p % TILE;
        let c = i32(fc(top + y, left + x));
        if inset(t, y, x, 3) && c != 1 { initial_green(t, p, top + y, left + x, c); }
    }
    storageBarrier();
    for (var iteration = 0; iteration < passes; iteration++) {
        let candidate_base = select(0, 4, iteration > 0);
        if iteration == 1 {
            for (var p = i32(lane); p < AREA; p += LANES) {
                for (var d = 0; d < 4; d++) {
                    for (var c = 0; c < 3; c++) { put(t, d + 4, p, c, rgb(t, d, p, c)); }
                }
            }
        }
        storageBarrier();
        if iteration > 0 {
            for (var p = i32(lane); p < AREA; p += LANES) {
                let y = p / TILE;
                let x = p % TILE;
                let c = i32(fc(top + y, left + x));
                if inset(t, y, x, 6) && c != 1 { refine_green(t, p, top + y, left + x, c); }
            }
        }
        storageBarrier();
        let sy = (top - lookup[72] + rb_pad + 2) / 3 * 3 + lookup[72] - top;
        let sx = (left - lookup[73] + rb_pad + 2) / 3 * 3 + lookup[73] - left;
        for (var p = i32(lane); p < AREA; p += LANES) {
            let y = p / TILE;
            let x = p % TILE;
            if y >= sy && x >= sx && y < t.rows - rb_pad && x < t.cols - rb_pad &&
               (y - sy) % 3 == 0 && (x - sx) % 3 == 0 {
                solitary(t, p, top + y, left + x, candidate_base);
            }
        }
        storageBarrier();
        for (var p = i32(lane); p < AREA; p += LANES) {
            let y = p / TILE;
            let x = p % TILE;
            let c = 2 - i32(fc(top + y, left + x));
            if inset(t, y, x, rb_pad) && c != 1 { opposite(t, p, top + y, c, candidate_base); }
        }
        storageBarrier();
        for (var p = i32(lane); p < AREA; p += LANES) {
            let y = p / TILE;
            let x = p % TILE;
            let row = top + y;
            let col = left + x;
            if inset(t, y, x, block_pad) && (row - lookup[72]) % 3 != 0 && (col - lookup[73]) % 3 != 0 {
                green_block(t, p, row, col, candidate_base);
            }
        }
        storageBarrier();
    }
    if !native_rounding && (t.cols - 2 * drv_pad) % 4 >= 2 {
        let start = drv_pad + (t.cols - 2 * drv_pad) / 4 * 4 - 1;
        for (var i = i32(lane); i < TILE * EPILOGUE_WIDTH; i += LANES) {
            let y = i / EPILOGUE_WIDTH;
            let x = i % EPILOGUE_WIDTH;
            if y >= drv_pad - 1 && y <= t.rows - drv_pad {
                for (var d = 0; d < dirs; d++) {
                    let v = yuv(t, d, y * TILE + start + x, drv_pad - 1);
                    let slot = epilogue_slot(t, d, y, x);
                    scratch[slot] = v.x;
                    scratch[slot + 1] = v.y;
                    scratch[slot + 2] = v.z;
                }
            }
        }
    }
    storageBarrier();
    for (var p = i32(lane); p < AREA; p += LANES) {
        let y = p / TILE;
        let x = p % TILE;
        if inset(t, y, x, drv_pad) {
            for (var d = 0; d < dirs; d++) {
                scratch[aux(t, 2 + d, p)] = derivative(t, p, x, d, drv_pad);
            }
        }
    }
    storageBarrier();
    for (var p = i32(lane); p < AREA; p += LANES) {
        let y = p / TILE;
        let x = p % TILE;
        if inset(t, y, x, drv_pad + 1) {
            var low = 3.402823466e+38;
            for (var d = 0; d < dirs; d++) {
                low = min(low, scratch[aux(t, 2 + d, p)]);
            }
            let threshold = low * 8.0;
            for (var d = 0; d < dirs; d++) {
                let base = aux(t, 2 + d, p);
                var score = 0;
                for (var dy = -1; dy <= 1; dy++) {
                    for (var dx = -1; dx <= 1; dx++) {
                        score += i32(scratch[base + dy * TILE + dx] <= threshold);
                    }
                }
                scratch[aux(t, 2 + dirs + d, p)] = f32(score);
            }
        }
    }
    storageBarrier();
    // Integer horizontal sums reuse the derivative planes. A second
    // vertical sum in choose() completes the original 5x5 window.
    for (var p = i32(lane); p < AREA; p += LANES) {
        let y = p / TILE;
        let x = p % TILE;
        if y >= drv_pad + 1 && y < t.rows - drv_pad - 1 && x >= t.pad && x < t.cols - t.pad {
            for (var d = 0; d < dirs; d++) {
                let base = aux(t, 2 + dirs + d, p);
                var sum = 0.0;
                for (var dx = -2; dx <= 2; dx++) { sum += scratch[base + dx]; }
                scratch[aux(t, 2 + d, p)] = sum;
            }
        }
    }
    storageBarrier();
    for (var p = i32(lane); p < AREA; p += LANES) {
        let y = p / TILE;
        let x = p % TILE;
        if inset(t, y, x, t.pad) {
            output[(top + y) * params[0] + left + x] = choose(t, p);
        }
    }
}
