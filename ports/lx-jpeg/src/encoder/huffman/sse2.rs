// AC permutation and negative amplitude preparation from jchuff-sse2.asm.
use std::arch::x86_64::*;

use crate::Block;

#[inline]
pub(super) fn has_ff(word: u64) -> bool {
    // SSE2 is baseline on x86-64. The upper eight lanes are zero.
    unsafe {
        let bytes = _mm_cvtsi64_si128(word as i64);
        _mm_movemask_epi8(_mm_cmpeq_epi8(bytes, _mm_set1_epi8(-1))) != 0
    }
}

#[inline]
pub(super) fn prepare_ac(block: &Block) -> ([i16; 64], u64) {
    // SSE2 is baseline on x86-64. Every load stays within the 8-by-8 block.
    unsafe {
        let load_row = |index| _mm_loadu_si128(block[index..][..8].as_ptr().cast());
        let load_half = |index| _mm_loadl_epi64(block[index..][..4].as_ptr().cast());

        // Each vector holds eight consecutive AC coefficients in zigzag order.
        // The last vector has seven coefficients and one zero.
        let row0 = load_row(0);
        let row1 = load_row(8);
        let right01 = _mm_unpackhi_epi32(row0, row1);
        let a = _mm_shufflelo_epi16::<0xc9>(_mm_unpacklo_epi32(row0, row1));
        let a = _mm_insert_epi16::<2>(a, i32::from(block[16]));
        let a = _mm_insert_epi16::<7>(a, i32::from(block[17]));

        let left3 = _mm_shufflelo_epi16::<0xd8>(load_half(24));
        let b = _mm_slli_si128::<2>(_mm_unpacklo_epi64(row1, right01));
        let b = _mm_unpacklo_epi64(left3, _mm_srli_si128::<8>(b));
        let b = _mm_insert_epi16::<1>(b, i32::from(block[32]));
        let b = _mm_insert_epi16::<3>(b, i32::from(block[18]));

        let row6 = load_row(48);
        let c = _mm_unpacklo_epi64(left3, row6);
        let c = _mm_insert_epi16::<0>(c, i32::from(block[19]));
        let c = _mm_insert_epi16::<2>(c, i32::from(block[33]));
        let c = _mm_insert_epi16::<3>(c, i32::from(block[40]));
        let c = _mm_insert_epi16::<5>(c, i32::from(block[41]));
        let c = _mm_insert_epi16::<6>(c, i32::from(block[34]));
        let c = _mm_insert_epi16::<7>(c, i32::from(block[27]));

        let d = _mm_srli_si128::<4>(right01);
        let d = _mm_insert_epi16::<0>(d, i32::from(block[20]));
        let d = _mm_insert_epi16::<5>(d, i32::from(block[21]));
        let d = _mm_insert_epi16::<6>(d, i32::from(block[28]));
        let d = _mm_insert_epi16::<7>(d, i32::from(block[35]));

        let row7 = load_row(56);
        let left67 = _mm_unpacklo_epi32(row6, row7);
        let e = _mm_insert_epi16::<0>(left67, i32::from(block[42]));
        let e = _mm_insert_epi16::<5>(e, i32::from(block[43]));
        let e = _mm_insert_epi16::<6>(e, i32::from(block[36]));
        let e = _mm_insert_epi16::<7>(e, i32::from(block[29]));

        let middle45 = _mm_unpacklo_epi32(load_half(36), load_half(44));
        let f = _mm_unpacklo_epi64(middle45, _mm_srli_si128::<8>(left67));
        let f = _mm_shuffle_epi32::<0xd8>(_mm_slli_si128::<2>(f));
        let f = _mm_unpacklo_epi64(load_half(20), _mm_srli_si128::<8>(f));
        let f = _mm_shufflelo_epi16::<0x72>(f);
        let f = _mm_insert_epi16::<1>(f, i32::from(block[15]));
        let f = _mm_insert_epi16::<3>(f, i32::from(block[30]));

        let g = _mm_shufflehi_epi16::<0xd3>(_mm_srli_si128::<2>(middle45));
        let g = _mm_insert_epi16::<0>(g, i32::from(block[59]));
        let g = _mm_insert_epi16::<1>(g, i32::from(block[52]));
        let g = _mm_insert_epi16::<4>(g, i32::from(block[31]));
        let g = _mm_insert_epi16::<7>(g, i32::from(block[53]));

        let h = _mm_srli_si128::<2>(_mm_unpackhi_epi32(row6, row7));
        let h = _mm_shufflelo_epi16::<0x39>(h);
        let h = _mm_insert_epi16::<3>(h, i32::from(block[47]));

        let zero = _mm_setzero_si128();
        let adjust = |v| _mm_add_epi16(v, _mm_srai_epi16::<15>(v));
        let zero_mask = |a, b| {
            let a = _mm_cmpeq_epi16(a, zero);
            let b = _mm_cmpeq_epi16(b, zero);
            _mm_movemask_epi8(_mm_packs_epi16(a, b)) as u64
        };
        let [a, b, c, d, e, f, g, h] = [a, b, c, d, e, f, g, h].map(adjust);
        let zeros = zero_mask(a, b)
            | (zero_mask(c, d) << 16)
            | (zero_mask(e, f) << 32)
            | (zero_mask(g, h) << 48);
        let mut values = [0; 64];
        for (chunk, vector) in values
            .as_chunks_mut::<8>()
            .0
            .iter_mut()
            .zip([a, b, c, d, e, f, g, h])
        {
            _mm_storeu_si128(chunk.as_mut_ptr().cast(), vector);
        }
        (values, !zeros)
    }
}

/// Emit one big-endian word with JPEG byte stuffing. The caller reserves 16 bytes.
#[inline(always)]
pub(super) unsafe fn emit_qword(mut output: *mut u8, word: u64) -> *mut u8 {
    if !has_ff(word) {
        // The common path writes the entire word in one store.
        unsafe { output.cast::<u64>().write_unaligned(word.to_be()) };
        return unsafe { output.add(8) };
    }
    for byte in word.to_be_bytes() {
        // As in EMIT_QWORD, a following byte overwrites an unused stuffed zero.
        unsafe {
            output.cast::<[u8; 2]>().write([byte, 0]);
            output = output.add(1 + usize::from(byte == 0xff));
        }
    }
    output
}
