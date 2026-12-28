// SPDX-License-Identifier: GPL-3.0-or-later
// The shipped CPU accumulates nonnegative detail squares in f32, in interleaved
// row order. A tree sum changes the shrink threshold on large frames.
//
// Use approximate prefixes only to predict each chunk's exponent. Within a
// binade every add rounds to the same power-of-two grid. For each starting
// parity, compose the rounded integer increments in order. Apply a map only
// when the exact running sum starts and ends in its binade. Replay a chunk in
// serial order when it crosses a boundary or its exponent prediction misses.
var<workgroup> sums: array<vec4<f32>, 128>;

fn reduce_group(lane: u32, value: vec4<f32>) {
    sums[lane] = value;
    workgroupBarrier();
    for (var stride = 64u; stride != 0u; stride /= 2u) {
        if lane < stride {
            sums[lane] += sums[lane + stride];
        }
        workgroupBarrier();
    }
}

const chunk_size = 512u;
const shift_limit = 0x01000000u;

// Convert the serial worker's stride-interleaved traversal into storage order.
fn detail_index(i: u32, level: u32) -> u32 {
    let stride = 1u << level;
    if stride == 1u { return i; }
    let width = params.extent.x;
    let height = params.extent.y;
    let short_rows = height / stride;
    let long_rows = short_rows + 1u;
    let long_groups = height % stride;
    let long_count = long_groups * long_rows;
    let row = i / width;
    var y = 0u;
    if row < long_count {
        y = row / long_rows + (row % long_rows) * stride;
    } else {
        let short_row = row - long_count;
        y = long_groups + short_row / short_rows + (short_row % short_rows) * stride;
    }
    return y * width + i - row * width;
}

// A chunk in a normal preview or full frame spans at most two storage rows.
// Cache both row offsets so each lane can address its taps without division.
struct DetailChunk {
    logical_start: u32,
    end: u32,
    split: u32,
    first: u32,
    second: u32,
}

fn detail_chunk(chunk: u32, band: Band) -> DetailChunk {
    let start = chunk * chunk_size;
    let end = min(chunk_size, params.pixel_count - start);
    let split = min(end, params.extent.x - start % params.extent.x);
    let base = band.slot * params.pixel_count;
    let first = base + detail_index(start, band.band);
    var second = first;
    if split < end {
        second = base + detail_index(start + split, band.band);
    }
    return DetailChunk(start, end, split, first, second);
}

fn chunk_pixel(chunk: DetailChunk, offset: u32, band: Band) -> u32 {
    if params.extent.x < chunk_size {
        return band.slot * params.pixel_count + detail_index(chunk.logical_start + offset, band.band);
    }
    return select(chunk.second + offset - chunk.split, chunk.first + offset, offset < chunk.split);
}

fn chunk_id(group: vec3<u32>) -> u32 {
    return group.x + 32768u * group.y;
}

@compute @workgroup_size(128)
fn estimate_chunks(@builtin(workgroup_id) group: vec3<u32>,
                   @builtin(local_invocation_index) lane: u32) {
    let band = bands.entries[group.z];
    let stat_base = band.slot * (7u * params.chunks + 3u);
    let chunk = chunk_id(group);
    if chunk >= params.chunks { return; }
    let span = detail_chunk(chunk, band);
    var sum = vec3<f32>(0.0);
    for (var i = lane; i < span.end; i += 128u) {
        let d = detail[chunk_pixel(span, i, band)].rgb;
        sum += d * d;
    }
    reduce_group(lane, vec4<f32>(sum, 0.0));
    if lane == 0u {
        statistics[stat_base + chunk] = bitcast<vec4<u32>>(sums[0]);
    }
}

@compute @workgroup_size(128)
fn estimate_prefixes(@builtin(workgroup_id) group: vec3<u32>,
                     @builtin(local_invocation_index) lane: u32) {
    let band = bands.entries[group.z];
    let stat_base = band.slot * (7u * params.chunks + 3u);
    let per_lane = (params.chunks + 127u) / 128u;
    let start = lane * per_lane;
    let end = min(start + per_lane, params.chunks);
    var sum = vec4<f32>(0.0);
    for (var i = start; i < end; i++) {
        sum += bitcast<vec4<f32>>(statistics[stat_base + i]);
    }
    sums[lane] = sum;
    workgroupBarrier();
    sum = vec4<f32>(0.0);
    for (var i = 0u; i < lane; i++) {
        sum += sums[i];
    }
    for (var i = start; i < end; i++) {
        sum += bitcast<vec4<f32>>(statistics[stat_base + i]);
        statistics[stat_base + i] = bitcast<vec4<u32>>(sum);
    }
}

struct Shifts {
    even: vec3<u32>,
    odd: vec3<u32>,
}

fn advance(shifts: Shifts, units: vec3<f32>) -> Shifts {
    let cap = vec3<f32>(f32(shift_limit));
    let bounded = select(cap, units, units < cap);
    let integer = vec3<u32>(bounded);
    let fraction = bounded - vec3<f32>(integer);
    let even = shifts.even + integer;
    let odd = shifts.odd + integer;
    let round_up = fraction > vec3<f32>(0.5);
    let tie = fraction == vec3<f32>(0.5);
    return Shifts(
        even + vec3<u32>(round_up | (tie & ((even & vec3<u32>(1u)) != vec3<u32>(0u)))),
        odd + vec3<u32>(round_up | (tie & ((odd & vec3<u32>(1u)) == vec3<u32>(0u)))),
    );
}

fn compose(a: Shifts, b: Shifts) -> Shifts {
    let limit = vec3<u32>(shift_limit);
    return Shifts(
        min(a.even + select(b.even, b.odd, (a.even & vec3<u32>(1u)) != vec3<u32>(0u)), limit),
        min(a.odd + select(b.even, b.odd, (a.odd & vec3<u32>(1u)) == vec3<u32>(0u)), limit),
    );
}

var<workgroup> estimated_shifts: array<Shifts, 128>;
var<workgroup> lower_shifts: array<Shifts, 128>;

@compute @workgroup_size(128)
fn round_chunks(@builtin(workgroup_id) group: vec3<u32>,
                @builtin(local_invocation_index) lane: u32) {
    let band = bands.entries[group.z];
    let stat_base = band.slot * (7u * params.chunks + 3u);
    let chunk = chunk_id(group);
    if chunk >= params.chunks { return; }
    let fields = (statistics[stat_base + chunk].xyz >> vec3<u32>(23u)) & vec3<u32>(255u);
    // Serial rounding can make the true sum lag the approximate prefix by an
    // entire binade near a boundary. Prepare the neighboring lower map too.
    let inverse_ulp = bitcast<vec3<f32>>((vec3<u32>(277u) - clamp(
        fields, vec3<u32>(23u), vec3<u32>(254u))) << vec3<u32>(23u));
    let span = detail_chunk(chunk, band);
    let start = lane * 4u;
    var estimated = Shifts(vec3<u32>(0u), vec3<u32>(0u));
    var lower = estimated;
    for (var i = start; i < min(start + 4u, span.end); i++) {
        let d = detail[chunk_pixel(span, i, band)].rgb;
        let units = (d * d) * inverse_ulp;
        estimated = advance(estimated, units);
        lower = advance(lower, units * 2.0);
    }
    let limit = vec3<u32>(shift_limit);
    estimated_shifts[lane] = Shifts(min(estimated.even, limit), min(estimated.odd, limit));
    lower_shifts[lane] = Shifts(min(lower.even, limit), min(lower.odd, limit));
    workgroupBarrier();
    // Compose the lower indices first. Each map has two integer shifts, one
    // for each possible parity of the incoming float's significand.
    for (var stride = 1u; stride < 128u; stride *= 2u) {
        let i = lane * stride * 2u;
        if i < 128u {
            estimated_shifts[i] = compose(estimated_shifts[i], estimated_shifts[i + stride]);
            lower_shifts[i] = compose(lower_shifts[i], lower_shifts[i + stride]);
        }
        workgroupBarrier();
    }
    if lane == 0u {
        for (var c = 0u; c < 3u; c++) {
            let e = estimated_shifts[0];
            let l = lower_shifts[0];
            let map = vec4<u32>(fields[c], e.even[c], e.odd[c], l.even[c]);
            let pos = params.chunks + 3u * chunk + c;
            statistics[stat_base + pos] = map;
            statistics[stat_base + 3u * params.chunks + pos] = vec4<u32>(l.odd[c], 0u, 0u, 0u);
        }
    }
}

var<workgroup> chunk_maps: array<vec4<u32>, 64>;
var<workgroup> lower_odd: array<u32, 64>;

@compute @workgroup_size(64)
fn ordered_threshold(@builtin(workgroup_id) group: vec3<u32>,
                     @builtin(local_invocation_index) lane: u32) {
    let band = bands.entries[group.z];
    let channel = group.x;
    let stat_base = band.slot * (7u * params.chunks + 3u);
    let detail_base = band.slot * params.pixel_count;
    var sum = 0.0;
    for (var batch = 0u; batch < params.chunks; batch += 64u) {
        let end = min(64u, params.chunks - batch);
        if lane < end {
            let pos = stat_base + params.chunks + 3u * (batch + lane) + channel;
            chunk_maps[lane] = statistics[pos];
            lower_odd[lane] = statistics[3u * params.chunks + pos].x;
        }
        workgroupBarrier();
        if lane == 0u {
            for (var j = 0u; j < end; j++) {
                let map = chunk_maps[j];
                let bits = bitcast<u32>(sum);
                let field = bits >> 23u;
                if field >= 23u && map.x < 255u && (field == map.x || field + 1u == map.x) {
                    let odd = (bits & 1u) != 0u;
                    let shift = select(select(map.w, lower_odd[j], odd),
                                       select(map.y, map.z, odd), field == map.x);
                    let next = bits + shift;
                    // Nonnegative terms keep every intermediate in the same
                    // binade if both ends of this chunk are in that binade.
                    if next >> 23u == field {
                        sum = bitcast<f32>(next);
                        continue;
                    }
                }
                var start = (batch + j) * chunk_size;
                let limit = min(start + chunk_size, params.pixel_count);
                while start < limit {
                    let length = min(limit - start, params.extent.x - start % params.extent.x);
                    let begin = detail_base + detail_index(start, band.band);
                    for (var i = begin; i < begin + length; i++) {
                        let d = detail[i][channel];
                        sum += d * d;
                    }
                    start += length;
                }
            }
        }
        workgroupBarrier();
    }
    if lane == 0u {
        noise_sums[3u * band.band + channel] = sum;
        let deviation = sqrt(max(1e-6, sum * band.inv_count - band.variance));
        let numerator = band.adjustment[channel] * band.variance;
        let q = numerator / deviation;
        let threshold = select(q, fma(fma(-q, deviation, numerator), 1.0 / deviation, q),
                               deviation < 3.402823466e38);
        statistics[stat_base + 7u * params.chunks + channel] = vec4<u32>(bitcast<u32>(threshold), 0u, 0u, 0u);
    }
}
