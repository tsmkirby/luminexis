// highlights twin: clip, and opposed / linear opposed.
// Chrominance evaluates candidate deltas in parallel, adds them in row-major
// order inside each of the port's fixed bands, then folds bands ascending.
// The cube root is f64 rounded to f32, using three Halley steps.
// Workgroup X is 32 and Y is 1, so a local row id is not a sensor row.

struct HlParams {
    op: u32,
    linear: u32,
    width: u32,
    height: u32,
    stride: u32,
    out_w: u32,
    out_h: u32,
    out_stride: u32,
    filters: u32,
    mwidth: u32,
    mheight: u32,
    msize: u32,
    bands: u32,
    per: u32,
    in_x: i32,
    in_y: i32,
    out_x: i32,
    out_y: i32,
    clear_n: u32,
    clear_span: u32,
    passthru: u32,
    pad_u: u32,
    clip0: f32,
    clip1: f32,
    clip2: f32,
    clip3: f32,
    corr0: f32,
    corr1: f32,
    corr2: f32,
    corr3: f32,
    lo0: f32,
    lo1: f32,
    lo2: f32,
    lo3: f32,
    gate: f32,
    pad0: f32,
    pad1: f32,
    pad2: f32,
    pad3: f32,
    pad4: f32,
}

@group(0) @binding(0) var<storage, read> src: array<f32>;
@group(0) @binding(1) var<storage, read_write> dst: array<f32>;
@group(0) @binding(2) var<storage, read_write> mask: array<atomic<u32>>;
@group(0) @binding(3) var<storage, read_write> partials: array<u32>;
@group(0) @binding(4) var<storage, read_write> chroma: array<f32>;
@group(0) @binding(5) var<storage, read> params: HlParams;
@group(0) @binding(6) var<storage, read> xt: array<u32>;

var<workgroup> td0: array<f32, 32>;
var<workgroup> td1: array<f32, 32>;
var<workgroup> td2: array<f32, 32>;
var<workgroup> tn0: array<f32, 32>;
var<workgroup> tn1: array<f32, 32>;
var<workgroup> tn2: array<f32, 32>;
var<workgroup> tcol: array<u32, 32>;
var<workgroup> reduce_values: array<f32, 1024>;
var<workgroup> reduce_samples: array<f32, 1024>;
var<workgroup> reduce_flags: array<u32, 32>;

var<workgroup> tile_hits: array<atomic<u32>, 12>;

const TILE: u32 = 128u;

fn cbrt_hl(x: f32) -> f32 {
    if (x == 0.0) { return x; }
    let neg = x < 0.0;
    var a = x;
    if (neg) { a = -x; }
    let bits = bitcast<u32>(a);
    let seed = bitcast<f32>(0x2a51067fu + bits / 3u);
    var y = df_from(seed);
    let xd = df_from(a);
    for (var k = 0u; k < 3u; k = k + 1u) {
        let y2 = df_mul(y, y);
        let y3 = df_mul(y2, y);
        y = df_div(df_mul(y, df_add(y3, df_mul_f(xd, 2.0))), df_add(df_mul_f(y3, 2.0), xd));
    }
    var r = df_to_f32(y);
    if (neg) { r = -r; }
    return r;
}

fn fcube(a: f32) -> f32 {
    let a2 = hmul(a, a);
    return hmul(a2, a);
}

fn clip_at(c: u32) -> f32 {
    if (c == 0u) { return params.clip0; }
    if (c == 1u) { return params.clip1; }
    if (c == 2u) { return params.clip2; }
    return params.clip3;
}

fn corr_at(c: u32) -> f32 {
    if (c == 0u) { return params.corr0; }
    if (c == 1u) { return params.corr1; }
    if (c == 2u) { return params.corr2; }
    return params.corr3;
}

fn lo_at(c: u32) -> f32 {
    if (c == 0u) { return params.lo0; }
    if (c == 1u) { return params.lo1; }
    if (c == 2u) { return params.lo2; }
    return params.lo3;
}

fn chroma_at(c: u32) -> f32 {
    if (c == 0u) { return chroma[0]; }
    if (c == 1u) { return chroma[1]; }
    if (c == 2u) { return chroma[2]; }
    return chroma[3];
}

fn fcol(row: u32, col: u32) -> u32 {
    if (params.filters == 9u) {
        let irow = (row + 600u) % 6u;
        let icol = (col + 600u) % 6u;
        return xt[irow * 6u + icol];
    }
    let r = (row << 1u) & 14u;
    let c = col & 1u;
    return (params.filters >> ((r + c) << 1u)) & 3u;
}

fn root_mean(mean: f32, cnt: f32, corr: f32) -> f32 {
    if (!(cnt > 0.0)) { return 0.0; }
    if params.pad0 != 0.0 {
        return cbrt_ucrt(hdiv(hmul(corr, mean), cnt));
    }
    return cbrt_hl(hmul(corr, mean) / cnt);
}

fn refavg(row: u32, col: u32) -> f32 {
    let color = fcol(row, col);
    var dymin = 0u;
    if (row > 0u) { dymin = row - 1u; }
    var dxmin = 0u;
    if (col > 0u) { dxmin = col - 1u; }
    var h1 = 0u;
    if (params.height > 0u) { h1 = params.height - 1u; }
    var w1 = 0u;
    if (params.width > 0u) { w1 = params.width - 1u; }
    let dymax = min(h1, row + 2u);
    let dxmax = min(w1, col + 2u);
    var mean0 = 0.0;
    var mean1 = 0.0;
    var mean2 = 0.0;
    var mean3 = 0.0;
    var cnt0 = 0.0;
    var cnt1 = 0.0;
    var cnt2 = 0.0;
    var cnt3 = 0.0;
    for (var dy = dymin; dy < dymax; dy = dy + 1u) {
        for (var dx = dxmin; dx < dxmax; dx = dx + 1u) {
            var val = src[dy * params.stride + dx];
            if (val < 0.0) { val = 0.0; }
            let c = fcol(dy, dx);
            if (c == 0u) { mean0 = hadd(mean0, val); cnt0 = hadd(cnt0, 1.0); }
            else if (c == 1u) { mean1 = hadd(mean1, val); cnt1 = hadd(cnt1, 1.0); }
            else if (c == 2u) { mean2 = hadd(mean2, val); cnt2 = hadd(cnt2, 1.0); }
            else { mean3 = hadd(mean3, val); cnt3 = hadd(cnt3, 1.0); }
        }
    }
    mean0 = root_mean(mean0, cnt0, params.corr0);
    mean1 = root_mean(mean1, cnt1, params.corr1);
    mean2 = root_mean(mean2, cnt2, params.corr2);
    mean3 = root_mean(mean3, cnt3, params.corr3);
    var r = 0.0;
    if (color == 0u) { r = hmul(0.5, hadd(mean1, mean2)); }
    else if (color == 1u) { r = hmul(0.5, hadd(mean0, mean2)); }
    else if (color == 2u) { r = hmul(0.5, hadd(mean0, mean1)); }
    return fcube(r);
}

fn linear_ref(idx: u32, color: u32) -> f32 {
    var a0 = src[idx];
    var a1 = src[idx + 1u];
    var a2 = src[idx + 2u];
    if (a0 < 0.0) { a0 = 0.0; }
    if (a1 < 0.0) { a1 = 0.0; }
    if (a2 < 0.0) { a2 = 0.0; }
    let i0 = cbrt_hl(a0);
    let i1 = cbrt_hl(a1);
    let i2 = cbrt_hl(a2);
    var opp = 0.0;
    if (color == 0u) { opp = hmul(0.5, hadd(i1, i2)); }
    else if (color == 1u) { opp = hmul(0.5, hadd(i0, i2)); }
    else if (color == 2u) { opp = hmul(0.5, hadd(i0, i1)); }
    return fcube(opp);
}

fn mask_load(base: u32, row: i32, col: i32) -> u32 {
    return atomicLoad(&mask[base + u32(row) * params.mwidth + u32(col)]);
}

fn mask_store(i: u32, v: u32) {
    atomicStore(&mask[i], v);
}

fn dilated(base: u32, row: u32, col: u32) -> u32 {
    let r = i32(row);
    let c = i32(col);
    if (mask_load(base, r, c) != 0u) { return 1u; }
    let ring = mask_load(base, r - 1, c - 1) | mask_load(base, r - 1, c) | mask_load(base, r - 1, c + 1)
        | mask_load(base, r, c - 1) | mask_load(base, r, c + 1)
        | mask_load(base, r + 1, c - 1) | mask_load(base, r + 1, c) | mask_load(base, r + 1, c + 1);
    if (ring != 0u) { return 1u; }
    let outer = mask_load(base, r - 3, c - 2) | mask_load(base, r - 3, c - 1) | mask_load(base, r - 3, c)
        | mask_load(base, r - 3, c + 1) | mask_load(base, r - 3, c + 2)
        | mask_load(base, r - 2, c - 3) | mask_load(base, r - 2, c - 2) | mask_load(base, r - 2, c - 1)
        | mask_load(base, r - 2, c) | mask_load(base, r - 2, c + 1) | mask_load(base, r - 2, c + 2) | mask_load(base, r - 2, c + 3)
        | mask_load(base, r - 1, c - 3) | mask_load(base, r - 1, c - 2) | mask_load(base, r - 1, c + 2) | mask_load(base, r - 1, c + 3)
        | mask_load(base, r, c - 3) | mask_load(base, r, c - 2) | mask_load(base, r, c + 2) | mask_load(base, r, c + 3)
        | mask_load(base, r + 1, c - 3) | mask_load(base, r + 1, c - 2) | mask_load(base, r + 1, c + 2) | mask_load(base, r + 1, c + 3)
        | mask_load(base, r + 2, c - 3) | mask_load(base, r + 2, c - 2) | mask_load(base, r + 2, c - 1)
        | mask_load(base, r + 2, c) | mask_load(base, r + 2, c + 1) | mask_load(base, r + 2, c + 2) | mask_load(base, r + 2, c + 3)
        | mask_load(base, r + 3, c - 2) | mask_load(base, r + 3, c - 1) | mask_load(base, r + 3, c)
        | mask_load(base, r + 3, c + 1) | mask_load(base, r + 3, c + 2);
    if (outer != 0u) { return 1u; }
    return 0u;
}

fn mask_linear_px(x: u32, y: u32) {
    if (x + 1u >= params.width || y + 1u >= params.height) { return; }
    let v0 = src[(y * params.stride + x) * 4u];
    let cmap = (y / 3u) * params.mwidth + (x / 3u);
    if (v0 >= params.clip0) {
        let p = cmap;
        if (p < params.clear_n) { atomicOr(&mask[p], 1u); }
    }
    if (v0 >= params.clip1) {
        let p = params.msize + cmap;
        if (p < params.clear_n) { atomicOr(&mask[p], 1u); }
    }
    if (v0 >= params.clip2) {
        let p = params.msize * 2u + cmap;
        if (p < params.clear_n) { atomicOr(&mask[p], 1u); }
    }
}

fn mask_cell(mcol: u32, mrow: u32) {
    if (mcol >= params.mwidth || mrow >= params.mheight) { return; }
    // The shipped CPU mask loop stops one coarse cell before either edge.
    if params.pad0 != 0.0 && (mcol + 1u == params.mwidth || mrow + 1u == params.mheight) { return; }
    var mb0 = 0u;
    var mb1 = 0u;
    var mb2 = 0u;
    for (var y = 0u; y < 3u; y = y + 1u) {
        for (var x = 0u; x < 3u; x = x + 1u) {
            let row = 3u * mrow + y;
            let col = 3u * mcol + x;
            if (row >= params.height || col >= params.width) { continue; }
            let color = fcol(row, col);
            let v = src[row * params.stride + col];
            if (v >= clip_at(color)) {
                if (color == 0u) { mb0 = 1u; }
                else if (color == 1u) { mb1 = 1u; }
                else if (color == 2u) { mb2 = 1u; }
            }
        }
    }
    let cell = mrow * params.mwidth + mcol;
    mask_store(cell, mb0);
    mask_store(params.msize + cell, mb1);
    mask_store(params.msize * 2u + cell, mb2);
}

fn dilate_cell(col: u32, row: u32) {
    if (col >= params.mwidth || row >= params.mheight) { return; }
    let mx = row * params.mwidth + col;
    for (var c = 0u; c < 3u; c = c + 1u) {
        let src_base = c * params.msize;
        let dst_i = (c + 3u) * params.msize + mx;
        if (params.linear == 1u) {
            if (row >= 3u && col >= 3u && row + 3u < params.mheight && col + 3u < params.mwidth) {
                mask_store(dst_i, dilated(src_base, row, col));
            }
        } else {
            let safe = col >= 3u && row >= 3u && col + 4u < params.mwidth && row + 4u < params.mheight;
            if (safe) {
                mask_store(dst_i, dilated(src_base, row, col));
            } else {
                mask_store(dst_i, atomicLoad(&mask[src_base + mx]));
            }
        }
    }
}

fn store_band(band: u32, s0: f32, s1: f32, s2: f32, s3: f32, c0: f32, c1: f32, c2: f32, c3: f32) {
    let base = band * 8u;
    partials[base] = bitcast<u32>(s0);
    partials[base + 1u] = bitcast<u32>(s1);
    partials[base + 2u] = bitcast<u32>(s2);
    partials[base + 3u] = bitcast<u32>(s3);
    partials[base + 4u] = bitcast<u32>(c0);
    partials[base + 5u] = bitcast<u32>(c1);
    partials[base + 6u] = bitcast<u32>(c2);
    partials[base + 7u] = bitcast<u32>(c3);
}

fn take_color(color: u32, delta: f32, s0: ptr<function, f32>, s1: ptr<function, f32>, s2: ptr<function, f32>, s3: ptr<function, f32>, c0: ptr<function, f32>, c1: ptr<function, f32>, c2: ptr<function, f32>, c3: ptr<function, f32>) {
    if (color == 0u) { *s0 = hadd(*s0, delta); *c0 = hadd(*c0, 1.0); }
    else if (color == 1u) { *s1 = hadd(*s1, delta); *c1 = hadd(*c1, 1.0); }
    else if (color == 2u) { *s2 = hadd(*s2, delta); *c2 = hadd(*c2, 1.0); }
    else if (color == 3u) { *s3 = hadd(*s3, delta); *c3 = hadd(*c3, 1.0); }
}

fn tiles_per_band() -> u32 {
    if (params.width == 0u) { return 0u; }
    return (params.per * params.width + (TILE - 1u)) / TILE;
}

fn flag_index(band: u32, tile: u32, tpb: u32) -> u32 {
    return 256u + (band * tpb + tile) * 12u;
}

fn gather_fits() -> bool {
    return flag_index(params.bands, 0u, tiles_per_band()) <= arrayLength(&partials) &&
        params.clear_n + params.width * params.height <= arrayLength(&mask);
}

// Evaluate each eligible site's contribution in parallel. Four bitmasks per colour
// record the contributing lanes in each tile, so cold sites require no fold.
fn gather_tiles(tile0: u32, band: u32, lid: u32, stride: u32) {
    if (band >= params.bands || !gather_fits()) { return; }
    let tpb = tiles_per_band();
    let start = band * params.per;
    let end = min(start + params.per, params.height);
    let end_tile = select(min(tpb, params.pad_u + params.clear_span), tpb, params.clear_span == 8192u);
    for (var tile = tile0 + params.pad_u; tile < end_tile; tile += stride) {
        if (lid < 12u) { atomicStore(&tile_hits[lid], 0u); }
        workgroupBarrier();
        for (var step = 0u; step < 4u; step += 1u) {
            let local = tile * TILE + step * 32u + lid;
            let row = start + local / params.width;
            let col = local % params.width;
            if (row < end) {
                let color = fcol(row, col);
                if (color < 3u) {
                    let inval = src[row * params.stride + col];
                    let cmap = (row / 3u) * params.mwidth + (col / 3u);
                    let plane = (color + 3u) * params.msize + cmap;
                    if (plane < params.clear_n && atomicLoad(&mask[plane]) != 0u &&
                        inval < clip_at(color) && inval > lo_at(color)) {
                        let reference = refavg(row, col);
                        let delta = select(hsub(inval, reference), reference, params.pad0 != 0.0);
                        atomicStore(&mask[params.clear_n + row * params.width + col], bitcast<u32>(delta));
                        atomicOr(&tile_hits[color * 4u + step], 1u << lid);
                    }
                }
            }
        }
        workgroupBarrier();
        if (lid < 12u) {
            partials[flag_index(band, tile, tpb) + lid] = atomicLoad(&tile_hits[lid]);
        }
        workgroupBarrier();
    }
}

// Compact each independent 1024-site block into an ordered candidate list.
// Integer prefix offsets preserve sensor order without touching FP32 sums.
const COMPACT_TILES: u32 = 8u;
const COMPACT_SITES: u32 = 1024u;
var<workgroup> compact_offsets: array<u32, 32>;
var<workgroup> compact_lower: array<u32, 32>;
var<workgroup> compact_next: vec2<u32>;
fn compact_blocks() -> u32 {
    return (tiles_per_band() + COMPACT_TILES - 1u) / COMPACT_TILES;
}
fn compact_index(band: u32, color: u32, block: u32) -> u32 {
    return (band * 3u + color) * compact_blocks() + block;
}
fn compact_count_index(index: u32) -> u32 {
    return flag_index(params.bands, 0u, tiles_per_band()) + index;
}
// A site has one colour, so the three lists of a block share its 1024 slots:
// first colour 0, then 1, then 2.
fn compact_base(band: u32, block: u32) -> u32 {
    return params.clear_n + params.width * params.height + (band * compact_blocks() + block) * COMPACT_SITES;
}
fn compact_fits() -> bool {
    let blocks = params.bands * 3u * compact_blocks();
    return compact_blocks() <= 65535u && gather_fits() && compact_count_index(blocks) <= arrayLength(&partials) &&
        compact_base(params.bands, 0u) <= arrayLength(&mask);
}
@compute @workgroup_size(32, 1, 1)
fn compact(@builtin(workgroup_id) wgid: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if !compact_fits() { return; }
    let band = wgid.y / 3u;
    let color = wgid.y % 3u;
    let block = wgid.x;
    let tpb = tiles_per_band();
    let tile = block * COMPACT_TILES + lid.x / 4u;
    var bits = 0u;
    var lower = 0u;
    if tile < tpb {
        let flags = flag_index(band, tile, tpb) + lid.x % 4u;
        bits = partials[flags + color * 4u];
        for (var other = 0u; other < color; other++) {
            lower += countOneBits(partials[flags + other * 4u]);
        }
    }
    compact_offsets[lid.x] = countOneBits(bits);
    compact_lower[lid.x] = lower;
    workgroupBarrier();
    let index = compact_index(band, color, block);
    if lid.x == 0u {
        var first = 0u;
        for (var step = 0u; step < 32u; step++) { first += compact_lower[step]; }
        var offset = first;
        for (var step = 0u; step < 32u; step++) {
            let count = compact_offsets[step];
            compact_offsets[step] = offset;
            offset += count;
        }
        partials[compact_count_index(index)] = offset - first;
    }
    workgroupBarrier();
    var offset = compact_offsets[lid.x];
    let start = band * params.per * params.width + block * COMPACT_SITES + lid.x * 32u;
    let dest = compact_base(band, block);
    for (var j = 0u; j < 32u; j++) {
        if bits == 0u { break; }
        let site = firstTrailingBit(bits);
        let source_index = start + site;
        if params.pad0 == 0.0 {
            let delta = atomicLoad(&mask[params.clear_n + source_index]);
            atomicStore(&mask[dest + offset], delta);
        } else {
            atomicStore(&mask[dest + offset], source_index);
        }
        offset++;
        bits &= bits - 1u;
    }
}

fn reduce_compacted(band: u32, color: u32, lid: u32) {
    let header = band * 8u;
    var sum = 0.0;
    var count = 0u;
    if lid == 0u && params.pad_u != 0u {
        sum = bitcast<f32>(partials[header + color]);
        count = u32(bitcast<f32>(partials[header + color + 4u]));
    }
    let tpb = tiles_per_band();
    let end_tile = select(min(tpb, params.pad_u + params.clear_span), tpb, params.clear_span == 8192u);
    var tile = params.pad_u;
    loop {
        if lid == 0u {
            // Skip empty blocks without a workgroup barrier per block.
            // The next populated block retains its original sensor position.
            var next = tile;
            var count = 0u;
            while next < end_tile {
                let index = compact_index(band, color, next / COMPACT_TILES);
                count = partials[compact_count_index(index)];
                if count != 0u { break; }
                next += COMPACT_TILES;
            }
            compact_next = vec2(next, min(count, COMPACT_SITES));
        }
        let block = workgroupUniformLoad(&compact_next);
        if block.x >= end_tile { break; }
        let n = block.y;
        var base = compact_base(band, block.x / COMPACT_TILES);
        for (var other = 0u; other < color; other++) {
            base += partials[compact_count_index(compact_index(band, other, block.x / COMPACT_TILES))];
        }
        for (var j = lid; j < n; j += 32u) {
            let value = atomicLoad(&mask[base + j]);
            if params.pad0 == 0.0 {
                reduce_values[j] = bitcast<f32>(value);
            } else {
                reduce_values[j] = bitcast<f32>(atomicLoad(&mask[params.clear_n + value]));
                reduce_samples[j] = src[(value / params.width) * params.stride + value % params.width];
            }
        }
        workgroupBarrier();
        if lid == 0u {
            if params.pad0 == 0.0 {
                for (var j = 0u; j < n; j++) { sum += reduce_values[j]; }
            } else {
                for (var j = 0u; j < n; j++) {
                    sum = hsub(hadd(reduce_samples[j], sum), reduce_values[j]);
                }
            }
            count += n;
        }
        workgroupBarrier();
        tile = block.x + COMPACT_TILES;
    }
    if lid == 0u {
        partials[header + color] = bitcast<u32>(sum);
        partials[header + color + 4u] = bitcast<u32>(f32(count));
        if color == 0u {
            partials[header + 3u] = 0u;
            partials[header + 7u] = 0u;
        }
    }
}

// Each band visits contributors in sensor order, and fold_bands consumes
// bands in ascending order. Only the independent delta evaluation is tiled.
fn reduce_gathered(band: u32, color: u32, lid: u32) {
    let tpb = tiles_per_band();
    let start = band * params.per * params.width;
    let header = band * 8u;
    var sum = 0.0;
    var count = 0u;
    if lid == 0u && params.pad_u != 0u {
        sum = bitcast<f32>(partials[header + color]);
        count = u32(bitcast<f32>(partials[header + color + 4u]));
    }
    let end_tile = select(min(tpb, params.pad_u + params.clear_span), tpb, params.clear_span == 8192u);
    // Prefetch eight tiles in parallel to remove global load latency from
    // the ordered floating-point recurrence. No partial sums are reassociated.
    for (var tile = params.pad_u; tile < end_tile; tile += 8u) {
        let flags = flag_index(band, tile + lid / 4u, tpb) + color * 4u;
        var bits = 0u;
        if tile + lid / 4u < end_tile {
            bits = partials[flags + lid % 4u];
        }
        reduce_flags[lid] = bits;
        workgroupBarrier();
        for (var step = 0u; step < 32u; step++) {
            if (reduce_flags[step] & (1u << lid)) != 0u {
                let local = tile * TILE + step * 32u + lid;
                reduce_values[step * 32u + lid] = bitcast<f32>(atomicLoad(&mask[params.clear_n + start + local]));
                if params.pad0 != 0.0 {
                    let index = start + local;
                    reduce_samples[step * 32u + lid] =
                        src[(index / params.width) * params.stride + index % params.width];
                }
            }
        }
        workgroupBarrier();
        if lid == 0u {
            for (var step = 0u; step < 32u; step++) {
                var hits = reduce_flags[step];
                count += countOneBits(hits);
                for (var hit = 0u; hit < 32u; hit++) {
                    if hits == 0u { break; }
                    let site = step * 32u + firstTrailingBit(hits);
                    let value = reduce_values[site];
                    if params.pad0 == 0.0 {
                        sum += value;
                    } else {
                        // Shipped one-thread recurrence: (sample + sum) - reference.
                        sum = hsub(hadd(reduce_samples[site], sum), value);
                    }
                    hits &= hits - 1u;
                }
            }
        }
        workgroupBarrier();
    }
    if lid == 0u {
        partials[header + color] = bitcast<u32>(sum);
        partials[header + color + 4u] = bitcast<u32>(f32(count));
        if color == 0u {
            partials[header + 3u] = 0u;
            partials[header + 7u] = 0u;
        }
    }
}

// One workgroup owns one band. Thread 0 adds in the port's row-major order.
fn reduce_band(band: u32, color_group: u32, lid: u32) {
    var s0 = 0.0;
    var s1 = 0.0;
    var s2 = 0.0;
    var s3 = 0.0;
    var c0 = 0.0;
    var c1 = 0.0;
    var c2 = 0.0;
    var c3 = 0.0;
    if (band >= params.bands) { return; }
    if (params.linear == 1u) {
        let h0 = 3u;
        var h1 = 0u;
        if (params.height > 3u) { h1 = params.height - 3u; }
        var w1 = 0u;
        if (params.width > 3u) { w1 = params.width - 3u; }
        for (var row = h0; row < h1; row = row + 1u) {
            for (var col0 = h0; col0 < w1; col0 += 32u) {
                let col = col0 + lid;
                var d0 = 0.0;
                var d1 = 0.0;
                var d2 = 0.0;
                var n0 = 0.0;
                var n1 = 0.0;
                var n2 = 0.0;
                if (col < w1) {
                    let idx = (row * params.stride + col) * 4u;
                    let cmap = (row / 3u) * params.mwidth + (col / 3u);
                    let v0 = src[idx];
                    let v1 = src[idx + 1u];
                    let v2 = src[idx + 2u];
                    let p0 = params.msize * 3u + cmap;
                    let p1 = params.msize * 4u + cmap;
                    let p2 = params.msize * 5u + cmap;
                    if (v0 > params.lo0 && v0 < params.clip0 && p0 < params.clear_n && atomicLoad(&mask[p0]) != 0u) {
                        d0 = hsub(v0, linear_ref(idx, 0u));
                        n0 = 1.0;
                    }
                    if (v1 > params.lo1 && v1 < params.clip1 && p1 < params.clear_n && atomicLoad(&mask[p1]) != 0u) {
                        d1 = hsub(v1, linear_ref(idx, 1u));
                        n1 = 1.0;
                    }
                    if (v2 > params.lo2 && v2 < params.clip2 && p2 < params.clear_n && atomicLoad(&mask[p2]) != 0u) {
                        d2 = hsub(v2, linear_ref(idx, 2u));
                        n2 = 1.0;
                    }
                }
                td0[lid] = d0;
                td1[lid] = d1;
                td2[lid] = d2;
                tn0[lid] = n0;
                tn1[lid] = n1;
                tn2[lid] = n2;
                workgroupBarrier();
                if (lid == 0u) {
                    let ntake = min(32u, w1 - col0);
                    for (var k = 0u; k < 32u; k = k + 1u) {
                        if (k < ntake) {
                            if (tn0[k] != 0.0) { s0 = hadd(s0, td0[k]); c0 = hadd(c0, 1.0); }
                            if (tn1[k] != 0.0) { s1 = hadd(s1, td1[k]); c1 = hadd(c1, 1.0); }
                            if (tn2[k] != 0.0) { s2 = hadd(s2, td2[k]); c2 = hadd(c2, 1.0); }
                        }
                    }
                }
                workgroupBarrier();
            }
        }
        if (lid == 0u) { store_band(0u, s0, s1, s2, s3, c0, c1, c2, c3); }
        return;
    }
    if (compact_fits()) {
        reduce_compacted(band, color_group, lid);
        return;
    }
    if (gather_fits()) {
        reduce_gathered(band, color_group, lid);
        return;
    }
    if (color_group != 0u) { return; }
    let start = band * params.per;
    var end = start + params.per;
    if (end > params.height) { end = params.height; }
    if (start >= params.height) {
        if (lid == 0u) { store_band(band, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0); }
        return;
    }
    for (var row = start; row < end; row = row + 1u) {
        for (var col0 = 0u; col0 < params.width; col0 += 32u) {
            let col = col0 + lid;
            var delta = 0.0;
            var cnt = 0.0;
            var color = 4u;
            if (col < params.width) {
                color = fcol(row, col);
                if (color < 3u) {
                    let inval = src[row * params.stride + col];
                    let cmap = (row / 3u) * params.mwidth + (col / 3u);
                    let plane = (color + 3u) * params.msize + cmap;
                    if (inval < clip_at(color) && inval > lo_at(color) && plane < params.clear_n && atomicLoad(&mask[plane]) != 0u) {
                        let reference = refavg(row, col);
                        delta = select(hsub(inval, reference), reference, params.pad0 != 0.0);
                        td1[lid] = inval;
                        cnt = 1.0;
                    }
                }
            }
            td0[lid] = delta;
            tn0[lid] = cnt;
            tcol[lid] = color;
            workgroupBarrier();
            if (lid == 0u) {
                let ntake = min(32u, params.width - col0);
                for (var k = 0u; k < 32u; k = k + 1u) {
                    if (k < ntake && tn0[k] != 0.0) {
                        let c = tcol[k];
                        if params.pad0 == 0.0 {
                            take_color(c, td0[k], &s0, &s1, &s2, &s3, &c0, &c1, &c2, &c3);
                        } else if c == 0u {
                            s0 = hsub(hadd(td1[k], s0), td0[k]);
                            c0 += 1.0;
                        } else if c == 1u {
                            s1 = hsub(hadd(td1[k], s1), td0[k]);
                            c1 += 1.0;
                        } else if c == 2u {
                            s2 = hsub(hadd(td1[k], s2), td0[k]);
                            c2 += 1.0;
                        }
                    }
                }
            }
            workgroupBarrier();
        }
    }
    if (lid == 0u) { store_band(band, s0, s1, s2, s3, c0, c1, c2, c3); }
}

fn fold_bands() {
    var s0 = 0.0;
    var s1 = 0.0;
    var s2 = 0.0;
    var s3 = 0.0;
    var c0 = 0.0;
    var c1 = 0.0;
    var c2 = 0.0;
    var c3 = 0.0;
    for (var b = 0u; b < params.bands; b = b + 1u) {
        let base = b * 8u;
        s0 = hadd(s0, bitcast<f32>(partials[base]));
        s1 = hadd(s1, bitcast<f32>(partials[base + 1u]));
        s2 = hadd(s2, bitcast<f32>(partials[base + 2u]));
        s3 = hadd(s3, bitcast<f32>(partials[base + 3u]));
        c0 = hadd(c0, bitcast<f32>(partials[base + 4u]));
        c1 = hadd(c1, bitcast<f32>(partials[base + 5u]));
        c2 = hadd(c2, bitcast<f32>(partials[base + 6u]));
        c3 = hadd(c3, bitcast<f32>(partials[base + 7u]));
    }
    chroma[0] = 0.0;
    chroma[1] = 0.0;
    chroma[2] = 0.0;
    chroma[3] = 0.0;
    if (c0 > params.gate) { chroma[0] = s0 / c0; }
    if (c1 > params.gate) { chroma[1] = s1 / c1; }
    if (c2 > params.gate) { chroma[2] = s2 / c2; }
    if (c3 > params.gate) { chroma[3] = s3 / c3; }
    if params.pad0 != 0.0 {
        if (c0 > params.gate) { chroma[0] = hdiv(s0, c0); }
        if (c1 > params.gate) { chroma[1] = hdiv(s1, c1); }
        if (c2 > params.gate) { chroma[2] = hdiv(s2, c2); }
    }
}

fn recon_at(x: u32, y: u32) {
    if (x >= params.out_w || y >= params.out_h) { return; }
    let irow = i32(y) + params.out_y - params.in_y;
    let icol = i32(x) + params.out_x - params.in_x;
    let inside = irow >= 0 && icol >= 0 && u32(irow) < params.height && u32(icol) < params.width;
    if (params.linear == 1u) {
        let base = (y * params.out_stride + x) * 4u;
        if (!inside) {
            dst[base] = 0.0;
            dst[base + 1u] = 0.0;
            dst[base + 2u] = 0.0;
            dst[base + 3u] = 0.0;
            return;
        }
        let idx = (u32(irow) * params.stride + u32(icol)) * 4u;
        for (var c = 0u; c < 3u; c = c + 1u) {
            var inval = src[idx + c];
            if (inval < 0.0) { inval = 0.0; }
            var o = inval;
            if (inval >= clip_at(c)) {
                o = max(inval, hadd(linear_ref(idx, c), chroma_at(c)));
            }
            dst[base + c] = o;
        }
        dst[base + 3u] = src[idx + 3u];
        return;
    }
    let o = y * params.out_stride + x;
    if (!inside) {
        dst[o] = 0.0;
        return;
    }
    let row = u32(irow);
    let col = u32(icol);
    let color = fcol(row, col);
    var v = src[row * params.stride + col];
    if (v >= clip_at(color)) {
        v = max(v, hadd(refavg(row, col), chroma_at(color)));
    }
    dst[o] = v;
}

@compute @workgroup_size(32, 1, 1)
fn mask_pixels(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if (params.linear == 1u) { mask_linear_px(gid.x, gid.y); }
    else { mask_cell(gid.x, gid.y); }
}

@compute @workgroup_size(32, 1, 1)
fn dilate(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    dilate_cell(gid.x, gid.y);
}

@compute @workgroup_size(32, 1, 1)
fn reduce(@builtin(workgroup_id) wgid: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    reduce_band(wgid.x, wgid.y, lid.x);
}

@compute @workgroup_size(32, 1, 1)
fn reduce_native_compact(@builtin(workgroup_id) wgid: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    reduce_compacted(wgid.x, wgid.y, lid.x);
}

@compute @workgroup_size(32, 1, 1)
fn gather(@builtin(workgroup_id) wgid: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>, @builtin(num_workgroups) nwg: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    gather_tiles(wgid.x, wgid.y, lid.x, nwg.x);
}

@compute @workgroup_size(32, 1, 1)
fn fold(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    if (gid.x == 0u && gid.y == 0u) { fold_bands(); }
}

@compute @workgroup_size(32, 1, 1)
fn reconstruct(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    recon_at(gid.x, gid.y);
}

@compute @workgroup_size(32, 1, 1)
fn clear_mask(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    let i = gid.x + gid.y * params.clear_span;
    if (i < params.clear_n) { mask_store(i, 0u); }
}
