// Translated from libjpeg-turbo 3.2.1 jidctint.c.
// Copyright (C) 1991-1998, Thomas G. Lane.
// Modification developed 2002-2018 by Guido Vollbeding.
// Copyright (C) 2015, 2020, 2022, 2026, D. R. Commander.
// See LICENSE.md and README.ijg.

use std::num::Wrapping as W;

use super::CONST_BITS;

pub(super) fn column_3(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 3] {
    let tmp0 = input[0];
    let tmp0 = tmp0 << (CONST_BITS);
    let tmp0 = tmp0 + (W(1) << (CONST_BITS - pass1_bits - 1));
    let tmp2 = input[2];
    let tmp12 = tmp2 * W(5793);
    let tmp10 = tmp0 + tmp12;
    let tmp2 = tmp0 - tmp12 - tmp12;
    let tmp12 = input[1];
    let tmp0 = tmp12 * W(10033);
    [
        ((tmp10 + tmp0) >> (CONST_BITS - pass1_bits)),
        (tmp2 >> (CONST_BITS - pass1_bits)),
        ((tmp10 - tmp0) >> (CONST_BITS - pass1_bits)),
    ]
}

pub(super) fn row_3(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 3] {
    let tmp0 = input[0] + (W(1) << (pass1_bits + 2));
    let tmp0 = tmp0 << (CONST_BITS);
    let tmp2 = input[2];
    let tmp12 = tmp2 * W(5793);
    let tmp10 = tmp0 + tmp12;
    let tmp2 = tmp0 - tmp12 - tmp12;
    let tmp12 = input[1];
    let tmp0 = tmp12 * W(10033);
    [
        ((tmp10 + tmp0) >> (CONST_BITS + pass1_bits + 3)),
        (tmp2 >> (CONST_BITS + pass1_bits + 3)),
        ((tmp10 - tmp0) >> (CONST_BITS + pass1_bits + 3)),
    ]
}

pub(super) fn column_5(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 5] {
    let tmp12 = input[0];
    let tmp12 = tmp12 << (CONST_BITS);
    let tmp12 = tmp12 + (W(1) << (CONST_BITS - pass1_bits - 1));
    let tmp0 = input[2];
    let tmp1 = input[4];
    let z1 = (tmp0 + tmp1) * W(6476);
    let z2 = (tmp0 - tmp1) * W(2896);
    let z3 = tmp12 + z2;
    let tmp10 = z3 + z1;
    let tmp11 = z3 - z1;
    let tmp12 = tmp12 - (z2 << (2));
    let z2 = input[1];
    let z3 = input[3];
    let z1 = (z2 + z3) * W(6810);
    let tmp0 = z1 + (z2 * W(4209));
    let tmp1 = z1 - (z3 * W(17828));
    [
        ((tmp10 + tmp0) >> (CONST_BITS - pass1_bits)),
        ((tmp11 + tmp1) >> (CONST_BITS - pass1_bits)),
        (tmp12 >> (CONST_BITS - pass1_bits)),
        ((tmp11 - tmp1) >> (CONST_BITS - pass1_bits)),
        ((tmp10 - tmp0) >> (CONST_BITS - pass1_bits)),
    ]
}

pub(super) fn row_5(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 5] {
    let tmp12 = input[0] + (W(1) << (pass1_bits + 2));
    let tmp12 = tmp12 << (CONST_BITS);
    let tmp0 = input[2];
    let tmp1 = input[4];
    let z1 = (tmp0 + tmp1) * W(6476);
    let z2 = (tmp0 - tmp1) * W(2896);
    let z3 = tmp12 + z2;
    let tmp10 = z3 + z1;
    let tmp11 = z3 - z1;
    let tmp12 = tmp12 - (z2 << (2));
    let z2 = input[1];
    let z3 = input[3];
    let z1 = (z2 + z3) * W(6810);
    let tmp0 = z1 + (z2 * W(4209));
    let tmp1 = z1 - (z3 * W(17828));
    [
        ((tmp10 + tmp0) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp11 + tmp1) >> (CONST_BITS + pass1_bits + 3)),
        (tmp12 >> (CONST_BITS + pass1_bits + 3)),
        ((tmp11 - tmp1) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp10 - tmp0) >> (CONST_BITS + pass1_bits + 3)),
    ]
}

pub(super) fn column_6(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 6] {
    let tmp0 = input[0];
    let tmp0 = tmp0 << (CONST_BITS);
    let tmp0 = tmp0 + (W(1) << (CONST_BITS - pass1_bits - 1));
    let tmp2 = input[4];
    let tmp10 = tmp2 * W(5793);
    let tmp1 = tmp0 + tmp10;
    let tmp11 = (tmp0 - tmp10 - tmp10) >> (CONST_BITS - pass1_bits);
    let tmp10 = input[2];
    let tmp0 = tmp10 * W(10033);
    let tmp10 = tmp1 + tmp0;
    let tmp12 = tmp1 - tmp0;
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let tmp1 = (z1 + z3) * W(2998);
    let tmp0 = tmp1 + ((z1 + z2) << (CONST_BITS));
    let tmp2 = tmp1 + ((z3 - z2) << (CONST_BITS));
    let tmp1 = (z1 - z2 - z3) << (pass1_bits);
    [
        ((tmp10 + tmp0) >> (CONST_BITS - pass1_bits)),
        (tmp11 + tmp1),
        ((tmp12 + tmp2) >> (CONST_BITS - pass1_bits)),
        ((tmp12 - tmp2) >> (CONST_BITS - pass1_bits)),
        (tmp11 - tmp1),
        ((tmp10 - tmp0) >> (CONST_BITS - pass1_bits)),
    ]
}

pub(super) fn row_6(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 6] {
    let tmp0 = input[0] + (W(1) << (pass1_bits + 2));
    let tmp0 = tmp0 << (CONST_BITS);
    let tmp2 = input[4];
    let tmp10 = tmp2 * W(5793);
    let tmp1 = tmp0 + tmp10;
    let tmp11 = tmp0 - tmp10 - tmp10;
    let tmp10 = input[2];
    let tmp0 = tmp10 * W(10033);
    let tmp10 = tmp1 + tmp0;
    let tmp12 = tmp1 - tmp0;
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let tmp1 = (z1 + z3) * W(2998);
    let tmp0 = tmp1 + ((z1 + z2) << (CONST_BITS));
    let tmp2 = tmp1 + ((z3 - z2) << (CONST_BITS));
    let tmp1 = (z1 - z2 - z3) << (CONST_BITS);
    [
        ((tmp10 + tmp0) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp11 + tmp1) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp12 + tmp2) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp12 - tmp2) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp11 - tmp1) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp10 - tmp0) >> (CONST_BITS + pass1_bits + 3)),
    ]
}

pub(super) fn column_7(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 7] {
    let tmp13 = input[0];
    let tmp13 = tmp13 << (CONST_BITS);
    let tmp13 = tmp13 + (W(1) << (CONST_BITS - pass1_bits - 1));
    let z1 = input[2];
    let z2 = input[4];
    let z3 = input[6];
    let tmp10 = (z2 - z3) * W(7223);
    let tmp12 = (z1 - z2) * W(2578);
    let tmp11 = tmp10 + tmp12 + tmp13 - (z2 * W(15083));
    let tmp0 = z1 + z3;
    let z2 = z2 - (tmp0);
    let tmp0 = (tmp0 * W(10438)) + tmp13;
    let tmp10 = tmp10 + (tmp0 - (z3 * W(637)));
    let tmp12 = tmp12 + (tmp0 - (z1 * W(20239)));
    let tmp13 = tmp13 + (z2 * W(11585));
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let tmp1 = (z1 + z2) * W(7663);
    let tmp2 = (z1 - z2) * W(1395);
    let tmp0 = tmp1 - tmp2;
    let tmp1 = tmp1 + (tmp2);
    let tmp2 = (z2 + z3) * -W(11295);
    let tmp1 = tmp1 + (tmp2);
    let z2 = (z1 + z3) * W(5027);
    let tmp0 = tmp0 + (z2);
    let tmp2 = tmp2 + (z2 + (z3 * W(15326)));
    [
        ((tmp10 + tmp0) >> (CONST_BITS - pass1_bits)),
        ((tmp11 + tmp1) >> (CONST_BITS - pass1_bits)),
        ((tmp12 + tmp2) >> (CONST_BITS - pass1_bits)),
        (tmp13 >> (CONST_BITS - pass1_bits)),
        ((tmp12 - tmp2) >> (CONST_BITS - pass1_bits)),
        ((tmp11 - tmp1) >> (CONST_BITS - pass1_bits)),
        ((tmp10 - tmp0) >> (CONST_BITS - pass1_bits)),
    ]
}

pub(super) fn row_7(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 7] {
    let tmp13 = input[0] + (W(1) << (pass1_bits + 2));
    let tmp13 = tmp13 << (CONST_BITS);
    let z1 = input[2];
    let z2 = input[4];
    let z3 = input[6];
    let tmp10 = (z2 - z3) * W(7223);
    let tmp12 = (z1 - z2) * W(2578);
    let tmp11 = tmp10 + tmp12 + tmp13 - (z2 * W(15083));
    let tmp0 = z1 + z3;
    let z2 = z2 - (tmp0);
    let tmp0 = (tmp0 * W(10438)) + tmp13;
    let tmp10 = tmp10 + (tmp0 - (z3 * W(637)));
    let tmp12 = tmp12 + (tmp0 - (z1 * W(20239)));
    let tmp13 = tmp13 + (z2 * W(11585));
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let tmp1 = (z1 + z2) * W(7663);
    let tmp2 = (z1 - z2) * W(1395);
    let tmp0 = tmp1 - tmp2;
    let tmp1 = tmp1 + (tmp2);
    let tmp2 = (z2 + z3) * -W(11295);
    let tmp1 = tmp1 + (tmp2);
    let z2 = (z1 + z3) * W(5027);
    let tmp0 = tmp0 + (z2);
    let tmp2 = tmp2 + (z2 + (z3 * W(15326)));
    [
        ((tmp10 + tmp0) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp11 + tmp1) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp12 + tmp2) >> (CONST_BITS + pass1_bits + 3)),
        (tmp13 >> (CONST_BITS + pass1_bits + 3)),
        ((tmp12 - tmp2) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp11 - tmp1) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp10 - tmp0) >> (CONST_BITS + pass1_bits + 3)),
    ]
}

pub(super) fn column_9(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 9] {
    let tmp0 = input[0];
    let tmp0 = tmp0 << (CONST_BITS);
    let tmp0 = tmp0 + (W(1) << (CONST_BITS - pass1_bits - 1));
    let z1 = input[2];
    let z2 = input[4];
    let z3 = input[6];
    let tmp3 = z3 * W(5793);
    let tmp1 = tmp0 + tmp3;
    let tmp2 = tmp0 - tmp3 - tmp3;
    let tmp0 = (z1 - z2) * W(5793);
    let tmp11 = tmp2 + tmp0;
    let tmp14 = tmp2 - tmp0 - tmp0;
    let tmp0 = (z1 + z2) * W(10887);
    let tmp2 = z1 * W(8875);
    let tmp3 = z2 * W(2012);
    let tmp10 = tmp1 + tmp0 - tmp3;
    let tmp12 = tmp1 - tmp0 + tmp2;
    let tmp13 = tmp1 - tmp2 + tmp3;
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let z4 = input[7];
    let z2 = z2 * -W(10033);
    let tmp2 = (z1 + z3) * W(7447);
    let tmp3 = (z1 + z4) * W(3962);
    let tmp0 = tmp2 + tmp3 - z2;
    let tmp1 = (z3 - z4) * W(11409);
    let tmp2 = tmp2 + (z2 - tmp1);
    let tmp3 = tmp3 + (z2 + tmp1);
    let tmp1 = (z1 - z3 - z4) * W(10033);
    [
        ((tmp10 + tmp0) >> (CONST_BITS - pass1_bits)),
        ((tmp11 + tmp1) >> (CONST_BITS - pass1_bits)),
        ((tmp12 + tmp2) >> (CONST_BITS - pass1_bits)),
        ((tmp13 + tmp3) >> (CONST_BITS - pass1_bits)),
        (tmp14 >> (CONST_BITS - pass1_bits)),
        ((tmp13 - tmp3) >> (CONST_BITS - pass1_bits)),
        ((tmp12 - tmp2) >> (CONST_BITS - pass1_bits)),
        ((tmp11 - tmp1) >> (CONST_BITS - pass1_bits)),
        ((tmp10 - tmp0) >> (CONST_BITS - pass1_bits)),
    ]
}

pub(super) fn row_9(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 9] {
    let tmp0 = input[0] + (W(1) << (pass1_bits + 2));
    let tmp0 = tmp0 << (CONST_BITS);
    let z1 = input[2];
    let z2 = input[4];
    let z3 = input[6];
    let tmp3 = z3 * W(5793);
    let tmp1 = tmp0 + tmp3;
    let tmp2 = tmp0 - tmp3 - tmp3;
    let tmp0 = (z1 - z2) * W(5793);
    let tmp11 = tmp2 + tmp0;
    let tmp14 = tmp2 - tmp0 - tmp0;
    let tmp0 = (z1 + z2) * W(10887);
    let tmp2 = z1 * W(8875);
    let tmp3 = z2 * W(2012);
    let tmp10 = tmp1 + tmp0 - tmp3;
    let tmp12 = tmp1 - tmp0 + tmp2;
    let tmp13 = tmp1 - tmp2 + tmp3;
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let z4 = input[7];
    let z2 = z2 * -W(10033);
    let tmp2 = (z1 + z3) * W(7447);
    let tmp3 = (z1 + z4) * W(3962);
    let tmp0 = tmp2 + tmp3 - z2;
    let tmp1 = (z3 - z4) * W(11409);
    let tmp2 = tmp2 + (z2 - tmp1);
    let tmp3 = tmp3 + (z2 + tmp1);
    let tmp1 = (z1 - z3 - z4) * W(10033);
    [
        ((tmp10 + tmp0) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp11 + tmp1) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp12 + tmp2) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp13 + tmp3) >> (CONST_BITS + pass1_bits + 3)),
        (tmp14 >> (CONST_BITS + pass1_bits + 3)),
        ((tmp13 - tmp3) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp12 - tmp2) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp11 - tmp1) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp10 - tmp0) >> (CONST_BITS + pass1_bits + 3)),
    ]
}

pub(super) fn column_10(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 10] {
    let z3 = input[0];
    let z3 = z3 << (CONST_BITS);
    let z3 = z3 + (W(1) << (CONST_BITS - pass1_bits - 1));
    let z4 = input[4];
    let z1 = z4 * W(9373);
    let z2 = z4 * W(3580);
    let tmp10 = z3 + z1;
    let tmp11 = z3 - z2;
    let tmp22 = (z3 - ((z1 - z2) << (1))) >> (CONST_BITS - pass1_bits);
    let z2 = input[2];
    let z3 = input[6];
    let z1 = (z2 + z3) * W(6810);
    let tmp12 = z1 + (z2 * W(4209));
    let tmp13 = z1 - (z3 * W(17828));
    let tmp20 = tmp10 + tmp12;
    let tmp24 = tmp10 - tmp12;
    let tmp21 = tmp11 + tmp13;
    let tmp23 = tmp11 - tmp13;
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let z4 = input[7];
    let tmp11 = z2 + z4;
    let tmp13 = z2 - z4;
    let tmp12 = tmp13 * W(2531);
    let z5 = z3 << (CONST_BITS);
    let z2 = tmp11 * W(7791);
    let z4 = z5 + tmp12;
    let tmp10 = (z1 * W(11443)) + z2 + z4;
    let tmp14 = (z1 * W(1812)) - z2 + z4;
    let z2 = tmp11 * W(4815);
    let z4 = z5 - tmp12 - (tmp13 << (CONST_BITS - 1));
    let tmp12 = (z1 - tmp13 - z3) << (pass1_bits);
    let tmp11 = (z1 * W(10323)) - z2 - z4;
    let tmp13 = (z1 * W(5260)) - z2 + z4;
    [
        ((tmp20 + tmp10) >> (CONST_BITS - pass1_bits)),
        ((tmp21 + tmp11) >> (CONST_BITS - pass1_bits)),
        (tmp22 + tmp12),
        ((tmp23 + tmp13) >> (CONST_BITS - pass1_bits)),
        ((tmp24 + tmp14) >> (CONST_BITS - pass1_bits)),
        ((tmp24 - tmp14) >> (CONST_BITS - pass1_bits)),
        ((tmp23 - tmp13) >> (CONST_BITS - pass1_bits)),
        (tmp22 - tmp12),
        ((tmp21 - tmp11) >> (CONST_BITS - pass1_bits)),
        ((tmp20 - tmp10) >> (CONST_BITS - pass1_bits)),
    ]
}

pub(super) fn row_10(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 10] {
    let z3 = input[0] + (W(1) << (pass1_bits + 2));
    let z3 = z3 << (CONST_BITS);
    let z4 = input[4];
    let z1 = z4 * W(9373);
    let z2 = z4 * W(3580);
    let tmp10 = z3 + z1;
    let tmp11 = z3 - z2;
    let tmp22 = z3 - ((z1 - z2) << (1));
    let z2 = input[2];
    let z3 = input[6];
    let z1 = (z2 + z3) * W(6810);
    let tmp12 = z1 + (z2 * W(4209));
    let tmp13 = z1 - (z3 * W(17828));
    let tmp20 = tmp10 + tmp12;
    let tmp24 = tmp10 - tmp12;
    let tmp21 = tmp11 + tmp13;
    let tmp23 = tmp11 - tmp13;
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let z3 = z3 << (CONST_BITS);
    let z4 = input[7];
    let tmp11 = z2 + z4;
    let tmp13 = z2 - z4;
    let tmp12 = tmp13 * W(2531);
    let z2 = tmp11 * W(7791);
    let z4 = z3 + tmp12;
    let tmp10 = (z1 * W(11443)) + z2 + z4;
    let tmp14 = (z1 * W(1812)) - z2 + z4;
    let z2 = tmp11 * W(4815);
    let z4 = z3 - tmp12 - (tmp13 << (CONST_BITS - 1));
    let tmp12 = ((z1 - tmp13) << (CONST_BITS)) - z3;
    let tmp11 = (z1 * W(10323)) - z2 - z4;
    let tmp13 = (z1 * W(5260)) - z2 + z4;
    [
        ((tmp20 + tmp10) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp21 + tmp11) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp22 + tmp12) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp23 + tmp13) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp24 + tmp14) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp24 - tmp14) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp23 - tmp13) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp22 - tmp12) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp21 - tmp11) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp20 - tmp10) >> (CONST_BITS + pass1_bits + 3)),
    ]
}

pub(super) fn column_11(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 11] {
    let tmp10 = input[0];
    let tmp10 = tmp10 << (CONST_BITS);
    let tmp10 = tmp10 + (W(1) << (CONST_BITS - pass1_bits - 1));
    let z1 = input[2];
    let z2 = input[4];
    let z3 = input[6];
    let tmp20 = (z2 - z3) * W(20862);
    let tmp23 = (z2 - z1) * W(3529);
    let z4 = z1 + z3;
    let tmp24 = z4 * -W(9467);
    let z4 = z4 - (z2);
    let tmp25 = tmp10 + (z4 * W(11116));
    let tmp21 = tmp20 + tmp23 + tmp25 - (z2 * W(14924));
    let tmp20 = tmp20 + (tmp25 + (z3 * W(17333)));
    let tmp23 = tmp23 + (tmp25 - (z1 * W(12399)));
    let tmp24 = tmp24 + (tmp25);
    let tmp22 = tmp24 - (z3 * W(6461));
    let tmp24 = tmp24 + ((z2 * W(15929)) - (z1 * W(11395)));
    let tmp25 = tmp10 - (z4 * W(11585));
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let z4 = input[7];
    let tmp11 = z1 + z2;
    let tmp14 = (tmp11 + z3 + z4) * W(3264);
    let tmp11 = tmp11 * W(7274);
    let tmp12 = (z1 + z3) * W(5492);
    let tmp13 = tmp14 + ((z1 + z4) * W(3000));
    let tmp10 = tmp11 + tmp12 + tmp13 - (z1 * W(7562));
    let z1 = tmp14 - ((z2 + z3) * W(9527));
    let tmp11 = tmp11 + (z1 + (z2 * W(16984)));
    let tmp12 = tmp12 + (z1 - (z3 * W(9766)));
    let z1 = (z2 + z4) * -W(14731);
    let tmp11 = tmp11 + (z1);
    let tmp13 = tmp13 + (z1 + (z4 * W(17223)));
    let tmp14 = tmp14 + ((z2 * -W(12019)) + (z3 * W(8203)) - (z4 * W(13802)));
    [
        ((tmp20 + tmp10) >> (CONST_BITS - pass1_bits)),
        ((tmp21 + tmp11) >> (CONST_BITS - pass1_bits)),
        ((tmp22 + tmp12) >> (CONST_BITS - pass1_bits)),
        ((tmp23 + tmp13) >> (CONST_BITS - pass1_bits)),
        ((tmp24 + tmp14) >> (CONST_BITS - pass1_bits)),
        (tmp25 >> (CONST_BITS - pass1_bits)),
        ((tmp24 - tmp14) >> (CONST_BITS - pass1_bits)),
        ((tmp23 - tmp13) >> (CONST_BITS - pass1_bits)),
        ((tmp22 - tmp12) >> (CONST_BITS - pass1_bits)),
        ((tmp21 - tmp11) >> (CONST_BITS - pass1_bits)),
        ((tmp20 - tmp10) >> (CONST_BITS - pass1_bits)),
    ]
}

pub(super) fn row_11(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 11] {
    let tmp10 = input[0] + (W(1) << (pass1_bits + 2));
    let tmp10 = tmp10 << (CONST_BITS);
    let z1 = input[2];
    let z2 = input[4];
    let z3 = input[6];
    let tmp20 = (z2 - z3) * W(20862);
    let tmp23 = (z2 - z1) * W(3529);
    let z4 = z1 + z3;
    let tmp24 = z4 * -W(9467);
    let z4 = z4 - (z2);
    let tmp25 = tmp10 + (z4 * W(11116));
    let tmp21 = tmp20 + tmp23 + tmp25 - (z2 * W(14924));
    let tmp20 = tmp20 + (tmp25 + (z3 * W(17333)));
    let tmp23 = tmp23 + (tmp25 - (z1 * W(12399)));
    let tmp24 = tmp24 + (tmp25);
    let tmp22 = tmp24 - (z3 * W(6461));
    let tmp24 = tmp24 + ((z2 * W(15929)) - (z1 * W(11395)));
    let tmp25 = tmp10 - (z4 * W(11585));
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let z4 = input[7];
    let tmp11 = z1 + z2;
    let tmp14 = (tmp11 + z3 + z4) * W(3264);
    let tmp11 = tmp11 * W(7274);
    let tmp12 = (z1 + z3) * W(5492);
    let tmp13 = tmp14 + ((z1 + z4) * W(3000));
    let tmp10 = tmp11 + tmp12 + tmp13 - (z1 * W(7562));
    let z1 = tmp14 - ((z2 + z3) * W(9527));
    let tmp11 = tmp11 + (z1 + (z2 * W(16984)));
    let tmp12 = tmp12 + (z1 - (z3 * W(9766)));
    let z1 = (z2 + z4) * -W(14731);
    let tmp11 = tmp11 + (z1);
    let tmp13 = tmp13 + (z1 + (z4 * W(17223)));
    let tmp14 = tmp14 + ((z2 * -W(12019)) + (z3 * W(8203)) - (z4 * W(13802)));
    [
        ((tmp20 + tmp10) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp21 + tmp11) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp22 + tmp12) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp23 + tmp13) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp24 + tmp14) >> (CONST_BITS + pass1_bits + 3)),
        (tmp25 >> (CONST_BITS + pass1_bits + 3)),
        ((tmp24 - tmp14) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp23 - tmp13) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp22 - tmp12) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp21 - tmp11) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp20 - tmp10) >> (CONST_BITS + pass1_bits + 3)),
    ]
}

pub(super) fn column_12(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 12] {
    let z3 = input[0];
    let z3 = z3 << (CONST_BITS);
    let z3 = z3 + (W(1) << (CONST_BITS - pass1_bits - 1));
    let z4 = input[4];
    let z4 = z4 * W(10033);
    let tmp10 = z3 + z4;
    let tmp11 = z3 - z4;
    let z1 = input[2];
    let z4 = z1 * W(11190);
    let z1 = z1 << (CONST_BITS);
    let z2 = input[6];
    let z2 = z2 << (CONST_BITS);
    let tmp12 = z1 - z2;
    let tmp21 = z3 + tmp12;
    let tmp24 = z3 - tmp12;
    let tmp12 = z4 + z2;
    let tmp20 = tmp10 + tmp12;
    let tmp25 = tmp10 - tmp12;
    let tmp12 = z4 - z1 - z2;
    let tmp22 = tmp11 + tmp12;
    let tmp23 = tmp11 - tmp12;
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let z4 = input[7];
    let tmp11 = z2 * W(10703);
    let tmp14 = z2 * -W(4433);
    let tmp10 = z1 + z3;
    let tmp15 = (tmp10 + z4) * W(7053);
    let tmp12 = tmp15 + (tmp10 * W(2139));
    let tmp10 = tmp12 + tmp11 + (z1 * W(2295));
    let tmp13 = (z3 + z4) * -W(8565);
    let tmp12 = tmp12 + (tmp13 + tmp14 - (z3 * W(12112)));
    let tmp13 = tmp13 + (tmp15 - tmp11 + (z4 * W(12998)));
    let tmp15 = tmp15 + (tmp14 - (z1 * W(5540)) - (z4 * W(16244)));
    let z1 = z1 - (z4);
    let z2 = z2 - (z3);
    let z3 = (z1 + z2) * W(4433);
    let tmp11 = z3 + (z1 * W(6270));
    let tmp14 = z3 - (z2 * W(15137));
    [
        ((tmp20 + tmp10) >> (CONST_BITS - pass1_bits)),
        ((tmp21 + tmp11) >> (CONST_BITS - pass1_bits)),
        ((tmp22 + tmp12) >> (CONST_BITS - pass1_bits)),
        ((tmp23 + tmp13) >> (CONST_BITS - pass1_bits)),
        ((tmp24 + tmp14) >> (CONST_BITS - pass1_bits)),
        ((tmp25 + tmp15) >> (CONST_BITS - pass1_bits)),
        ((tmp25 - tmp15) >> (CONST_BITS - pass1_bits)),
        ((tmp24 - tmp14) >> (CONST_BITS - pass1_bits)),
        ((tmp23 - tmp13) >> (CONST_BITS - pass1_bits)),
        ((tmp22 - tmp12) >> (CONST_BITS - pass1_bits)),
        ((tmp21 - tmp11) >> (CONST_BITS - pass1_bits)),
        ((tmp20 - tmp10) >> (CONST_BITS - pass1_bits)),
    ]
}

pub(super) fn row_12(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 12] {
    let z3 = input[0] + (W(1) << (pass1_bits + 2));
    let z3 = z3 << (CONST_BITS);
    let z4 = input[4];
    let z4 = z4 * W(10033);
    let tmp10 = z3 + z4;
    let tmp11 = z3 - z4;
    let z1 = input[2];
    let z4 = z1 * W(11190);
    let z1 = z1 << (CONST_BITS);
    let z2 = input[6];
    let z2 = z2 << (CONST_BITS);
    let tmp12 = z1 - z2;
    let tmp21 = z3 + tmp12;
    let tmp24 = z3 - tmp12;
    let tmp12 = z4 + z2;
    let tmp20 = tmp10 + tmp12;
    let tmp25 = tmp10 - tmp12;
    let tmp12 = z4 - z1 - z2;
    let tmp22 = tmp11 + tmp12;
    let tmp23 = tmp11 - tmp12;
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let z4 = input[7];
    let tmp11 = z2 * W(10703);
    let tmp14 = z2 * -W(4433);
    let tmp10 = z1 + z3;
    let tmp15 = (tmp10 + z4) * W(7053);
    let tmp12 = tmp15 + (tmp10 * W(2139));
    let tmp10 = tmp12 + tmp11 + (z1 * W(2295));
    let tmp13 = (z3 + z4) * -W(8565);
    let tmp12 = tmp12 + (tmp13 + tmp14 - (z3 * W(12112)));
    let tmp13 = tmp13 + (tmp15 - tmp11 + (z4 * W(12998)));
    let tmp15 = tmp15 + (tmp14 - (z1 * W(5540)) - (z4 * W(16244)));
    let z1 = z1 - (z4);
    let z2 = z2 - (z3);
    let z3 = (z1 + z2) * W(4433);
    let tmp11 = z3 + (z1 * W(6270));
    let tmp14 = z3 - (z2 * W(15137));
    [
        ((tmp20 + tmp10) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp21 + tmp11) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp22 + tmp12) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp23 + tmp13) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp24 + tmp14) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp25 + tmp15) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp25 - tmp15) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp24 - tmp14) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp23 - tmp13) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp22 - tmp12) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp21 - tmp11) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp20 - tmp10) >> (CONST_BITS + pass1_bits + 3)),
    ]
}

pub(super) fn column_13(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 13] {
    let z1 = input[0];
    let z1 = z1 << (CONST_BITS);
    let z1 = z1 + (W(1) << (CONST_BITS - pass1_bits - 1));
    let z2 = input[2];
    let z3 = input[4];
    let z4 = input[6];
    let tmp10 = z3 + z4;
    let tmp11 = z3 - z4;
    let tmp12 = tmp10 * W(9465);
    let tmp13 = (tmp11 * W(793)) + z1;
    let tmp20 = (z2 * W(11249)) + tmp12 + tmp13;
    let tmp22 = (z2 * W(4108)) - tmp12 + tmp13;
    let tmp12 = tmp10 * W(2592);
    let tmp13 = (tmp11 * W(3989)) + z1;
    let tmp21 = (z2 * W(8672)) - tmp12 + tmp13;
    let tmp25 = (z2 * -W(10258)) + tmp12 + tmp13;
    let tmp12 = tmp10 * W(3570);
    let tmp13 = (tmp11 * W(7678)) - z1;
    let tmp23 = (z2 * -W(1396)) - tmp12 - tmp13;
    let tmp24 = (z2 * -W(6581)) + tmp12 - tmp13;
    let tmp26 = ((tmp11 - z2) * W(11585)) + z1;
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let z4 = input[7];
    let tmp11 = (z1 + z2) * W(10832);
    let tmp12 = (z1 + z3) * W(9534);
    let tmp15 = z1 + z4;
    let tmp13 = tmp15 * W(7682);
    let tmp10 = tmp11 + tmp12 + tmp13 - (z1 * W(16549));
    let tmp14 = (z2 + z3) * -W(2773);
    let tmp11 = tmp11 + (tmp14 + (z2 * W(6859)));
    let tmp12 = tmp12 + (tmp14 - (z3 * W(12879)));
    let tmp14 = (z2 + z4) * -W(9534);
    let tmp11 = tmp11 + (tmp14);
    let tmp13 = tmp13 + (tmp14 + (z4 * W(18068)));
    let tmp14 = (z3 + z4) * -W(5384);
    let tmp12 = tmp12 + (tmp14);
    let tmp13 = tmp13 + (tmp14);
    let tmp15 = tmp15 * W(2773);
    let tmp14 = tmp15 + (z1 * W(2611)) - (z2 * W(3818));
    let z1 = (z3 - z2) * W(7682);
    let tmp14 = tmp14 + (z1);
    let tmp15 = tmp15 + (z1 + (z3 * W(3150)) - (z4 * W(14273)));
    [
        ((tmp20 + tmp10) >> (CONST_BITS - pass1_bits)),
        ((tmp21 + tmp11) >> (CONST_BITS - pass1_bits)),
        ((tmp22 + tmp12) >> (CONST_BITS - pass1_bits)),
        ((tmp23 + tmp13) >> (CONST_BITS - pass1_bits)),
        ((tmp24 + tmp14) >> (CONST_BITS - pass1_bits)),
        ((tmp25 + tmp15) >> (CONST_BITS - pass1_bits)),
        (tmp26 >> (CONST_BITS - pass1_bits)),
        ((tmp25 - tmp15) >> (CONST_BITS - pass1_bits)),
        ((tmp24 - tmp14) >> (CONST_BITS - pass1_bits)),
        ((tmp23 - tmp13) >> (CONST_BITS - pass1_bits)),
        ((tmp22 - tmp12) >> (CONST_BITS - pass1_bits)),
        ((tmp21 - tmp11) >> (CONST_BITS - pass1_bits)),
        ((tmp20 - tmp10) >> (CONST_BITS - pass1_bits)),
    ]
}

pub(super) fn row_13(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 13] {
    let z1 = input[0] + (W(1) << (pass1_bits + 2));
    let z1 = z1 << (CONST_BITS);
    let z2 = input[2];
    let z3 = input[4];
    let z4 = input[6];
    let tmp10 = z3 + z4;
    let tmp11 = z3 - z4;
    let tmp12 = tmp10 * W(9465);
    let tmp13 = (tmp11 * W(793)) + z1;
    let tmp20 = (z2 * W(11249)) + tmp12 + tmp13;
    let tmp22 = (z2 * W(4108)) - tmp12 + tmp13;
    let tmp12 = tmp10 * W(2592);
    let tmp13 = (tmp11 * W(3989)) + z1;
    let tmp21 = (z2 * W(8672)) - tmp12 + tmp13;
    let tmp25 = (z2 * -W(10258)) + tmp12 + tmp13;
    let tmp12 = tmp10 * W(3570);
    let tmp13 = (tmp11 * W(7678)) - z1;
    let tmp23 = (z2 * -W(1396)) - tmp12 - tmp13;
    let tmp24 = (z2 * -W(6581)) + tmp12 - tmp13;
    let tmp26 = ((tmp11 - z2) * W(11585)) + z1;
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let z4 = input[7];
    let tmp11 = (z1 + z2) * W(10832);
    let tmp12 = (z1 + z3) * W(9534);
    let tmp15 = z1 + z4;
    let tmp13 = tmp15 * W(7682);
    let tmp10 = tmp11 + tmp12 + tmp13 - (z1 * W(16549));
    let tmp14 = (z2 + z3) * -W(2773);
    let tmp11 = tmp11 + (tmp14 + (z2 * W(6859)));
    let tmp12 = tmp12 + (tmp14 - (z3 * W(12879)));
    let tmp14 = (z2 + z4) * -W(9534);
    let tmp11 = tmp11 + (tmp14);
    let tmp13 = tmp13 + (tmp14 + (z4 * W(18068)));
    let tmp14 = (z3 + z4) * -W(5384);
    let tmp12 = tmp12 + (tmp14);
    let tmp13 = tmp13 + (tmp14);
    let tmp15 = tmp15 * W(2773);
    let tmp14 = tmp15 + (z1 * W(2611)) - (z2 * W(3818));
    let z1 = (z3 - z2) * W(7682);
    let tmp14 = tmp14 + (z1);
    let tmp15 = tmp15 + (z1 + (z3 * W(3150)) - (z4 * W(14273)));
    [
        ((tmp20 + tmp10) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp21 + tmp11) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp22 + tmp12) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp23 + tmp13) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp24 + tmp14) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp25 + tmp15) >> (CONST_BITS + pass1_bits + 3)),
        (tmp26 >> (CONST_BITS + pass1_bits + 3)),
        ((tmp25 - tmp15) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp24 - tmp14) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp23 - tmp13) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp22 - tmp12) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp21 - tmp11) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp20 - tmp10) >> (CONST_BITS + pass1_bits + 3)),
    ]
}

pub(super) fn column_14(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 14] {
    let z1 = input[0];
    let z1 = z1 << (CONST_BITS);
    let z1 = z1 + (W(1) << (CONST_BITS - pass1_bits - 1));
    let z4 = input[4];
    let z2 = z4 * W(10438);
    let z3 = z4 * W(2578);
    let z4 = z4 * W(7223);
    let tmp10 = z1 + z2;
    let tmp11 = z1 + z3;
    let tmp12 = z1 - z4;
    let tmp23 = (z1 - ((z2 + z3 - z4) << (1))) >> (CONST_BITS - pass1_bits);
    let z1 = input[2];
    let z2 = input[6];
    let z3 = (z1 + z2) * W(9058);
    let tmp13 = z3 + (z1 * W(2237));
    let tmp14 = z3 - (z2 * W(14084));
    let tmp15 = (z1 * W(5027)) - (z2 * W(11295));
    let tmp20 = tmp10 + tmp13;
    let tmp26 = tmp10 - tmp13;
    let tmp21 = tmp11 + tmp14;
    let tmp25 = tmp11 - tmp14;
    let tmp22 = tmp12 + tmp15;
    let tmp24 = tmp12 - tmp15;
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let z4 = input[7];
    let tmp13 = z4 << (CONST_BITS);
    let tmp14 = z1 + z3;
    let tmp11 = (z1 + z2) * W(10935);
    let tmp12 = tmp14 * W(9810);
    let tmp10 = tmp11 + tmp12 + tmp13 - (z1 * W(9232));
    let tmp14 = tmp14 * W(6164);
    let tmp16 = tmp14 - (z1 * W(8693));
    let z1 = z1 - (z2);
    let tmp15 = (z1 * W(3826)) - tmp13;
    let tmp16 = tmp16 + (tmp15);
    let z1 = z1 + (z4);
    let z4 = ((z2 + z3) * -W(1297)) - tmp13;
    let tmp11 = tmp11 + (z4 - (z2 * W(3474)));
    let tmp12 = tmp12 + (z4 - (z3 * W(19447)));
    let z4 = (z3 - z2) * W(11512);
    let tmp14 = tmp14 + (z4 + tmp13 - (z3 * W(13850)));
    let tmp15 = tmp15 + (z4 + (z2 * W(5529)));
    let tmp13 = (z1 - z3) << (pass1_bits);
    [
        ((tmp20 + tmp10) >> (CONST_BITS - pass1_bits)),
        ((tmp21 + tmp11) >> (CONST_BITS - pass1_bits)),
        ((tmp22 + tmp12) >> (CONST_BITS - pass1_bits)),
        (tmp23 + tmp13),
        ((tmp24 + tmp14) >> (CONST_BITS - pass1_bits)),
        ((tmp25 + tmp15) >> (CONST_BITS - pass1_bits)),
        ((tmp26 + tmp16) >> (CONST_BITS - pass1_bits)),
        ((tmp26 - tmp16) >> (CONST_BITS - pass1_bits)),
        ((tmp25 - tmp15) >> (CONST_BITS - pass1_bits)),
        ((tmp24 - tmp14) >> (CONST_BITS - pass1_bits)),
        (tmp23 - tmp13),
        ((tmp22 - tmp12) >> (CONST_BITS - pass1_bits)),
        ((tmp21 - tmp11) >> (CONST_BITS - pass1_bits)),
        ((tmp20 - tmp10) >> (CONST_BITS - pass1_bits)),
    ]
}

pub(super) fn row_14(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 14] {
    let z1 = input[0] + (W(1) << (pass1_bits + 2));
    let z1 = z1 << (CONST_BITS);
    let z4 = input[4];
    let z2 = z4 * W(10438);
    let z3 = z4 * W(2578);
    let z4 = z4 * W(7223);
    let tmp10 = z1 + z2;
    let tmp11 = z1 + z3;
    let tmp12 = z1 - z4;
    let tmp23 = z1 - ((z2 + z3 - z4) << (1));
    let z1 = input[2];
    let z2 = input[6];
    let z3 = (z1 + z2) * W(9058);
    let tmp13 = z3 + (z1 * W(2237));
    let tmp14 = z3 - (z2 * W(14084));
    let tmp15 = (z1 * W(5027)) - (z2 * W(11295));
    let tmp20 = tmp10 + tmp13;
    let tmp26 = tmp10 - tmp13;
    let tmp21 = tmp11 + tmp14;
    let tmp25 = tmp11 - tmp14;
    let tmp22 = tmp12 + tmp15;
    let tmp24 = tmp12 - tmp15;
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let z4 = input[7];
    let z4 = z4 << (CONST_BITS);
    let tmp14 = z1 + z3;
    let tmp11 = (z1 + z2) * W(10935);
    let tmp12 = tmp14 * W(9810);
    let tmp10 = tmp11 + tmp12 + z4 - (z1 * W(9232));
    let tmp14 = tmp14 * W(6164);
    let tmp16 = tmp14 - (z1 * W(8693));
    let z1 = z1 - (z2);
    let tmp15 = (z1 * W(3826)) - z4;
    let tmp16 = tmp16 + (tmp15);
    let tmp13 = ((z2 + z3) * -W(1297)) - z4;
    let tmp11 = tmp11 + (tmp13 - (z2 * W(3474)));
    let tmp12 = tmp12 + (tmp13 - (z3 * W(19447)));
    let tmp13 = (z3 - z2) * W(11512);
    let tmp14 = tmp14 + (tmp13 + z4 - (z3 * W(13850)));
    let tmp15 = tmp15 + (tmp13 + (z2 * W(5529)));
    let tmp13 = ((z1 - z3) << (CONST_BITS)) + z4;
    [
        ((tmp20 + tmp10) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp21 + tmp11) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp22 + tmp12) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp23 + tmp13) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp24 + tmp14) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp25 + tmp15) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp26 + tmp16) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp26 - tmp16) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp25 - tmp15) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp24 - tmp14) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp23 - tmp13) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp22 - tmp12) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp21 - tmp11) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp20 - tmp10) >> (CONST_BITS + pass1_bits + 3)),
    ]
}

pub(super) fn column_15(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 15] {
    let z1 = input[0];
    let z1 = z1 << (CONST_BITS);
    let z1 = z1 + (W(1) << (CONST_BITS - pass1_bits - 1));
    let z2 = input[2];
    let z3 = input[4];
    let z4 = input[6];
    let tmp10 = z4 * W(3580);
    let tmp11 = z4 * W(9373);
    let tmp12 = z1 - tmp10;
    let tmp13 = z1 + tmp11;
    let z1 = z1 - ((tmp11 - tmp10) << (1));
    let z4 = z2 - z3;
    let z3 = z3 + (z2);
    let tmp10 = z3 * W(10958);
    let tmp11 = z4 * W(374);
    let z2 = z2 * W(11795);
    let tmp20 = tmp13 + tmp10 + tmp11;
    let tmp23 = tmp12 - tmp10 + tmp11 + z2;
    let tmp10 = z3 * W(4482);
    let tmp11 = z4 * W(3271);
    let tmp25 = tmp13 - tmp10 - tmp11;
    let tmp26 = tmp12 + tmp10 - tmp11 - z2;
    let tmp10 = z3 * W(6476);
    let tmp11 = z4 * W(2896);
    let tmp21 = tmp12 + tmp10 + tmp11;
    let tmp24 = tmp13 - tmp10 + tmp11;
    let tmp11 = tmp11 + (tmp11);
    let tmp22 = z1 + tmp11;
    let tmp27 = z1 - tmp11 - tmp11;
    let z1 = input[1];
    let z2 = input[3];
    let z4 = input[5];
    let z3 = z4 * W(10033);
    let z4 = input[7];
    let tmp13 = z2 - z4;
    let tmp15 = (z1 + tmp13) * W(6810);
    let tmp11 = tmp15 + (z1 * W(4209));
    let tmp14 = tmp15 - (tmp13 * W(17828));
    let tmp13 = z2 * -W(6810);
    let tmp15 = z2 * -W(11018);
    let z2 = z1 - z4;
    let tmp12 = z3 + (z2 * W(11522));
    let tmp10 = tmp12 + (z4 * W(20131)) - tmp15;
    let tmp16 = tmp12 - (z1 * W(9113)) + tmp13;
    let tmp12 = (z2 * W(10033)) - z3;
    let z2 = (z1 + z4) * W(4712);
    let tmp13 = tmp13 + (z2 + (z1 * W(3897)) - z3);
    let tmp15 = tmp15 + (z2 - (z4 * W(7121)) + z3);
    [
        ((tmp20 + tmp10) >> (CONST_BITS - pass1_bits)),
        ((tmp21 + tmp11) >> (CONST_BITS - pass1_bits)),
        ((tmp22 + tmp12) >> (CONST_BITS - pass1_bits)),
        ((tmp23 + tmp13) >> (CONST_BITS - pass1_bits)),
        ((tmp24 + tmp14) >> (CONST_BITS - pass1_bits)),
        ((tmp25 + tmp15) >> (CONST_BITS - pass1_bits)),
        ((tmp26 + tmp16) >> (CONST_BITS - pass1_bits)),
        (tmp27 >> (CONST_BITS - pass1_bits)),
        ((tmp26 - tmp16) >> (CONST_BITS - pass1_bits)),
        ((tmp25 - tmp15) >> (CONST_BITS - pass1_bits)),
        ((tmp24 - tmp14) >> (CONST_BITS - pass1_bits)),
        ((tmp23 - tmp13) >> (CONST_BITS - pass1_bits)),
        ((tmp22 - tmp12) >> (CONST_BITS - pass1_bits)),
        ((tmp21 - tmp11) >> (CONST_BITS - pass1_bits)),
        ((tmp20 - tmp10) >> (CONST_BITS - pass1_bits)),
    ]
}

pub(super) fn row_15(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 15] {
    let z1 = input[0] + (W(1) << (pass1_bits + 2));
    let z1 = z1 << (CONST_BITS);
    let z2 = input[2];
    let z3 = input[4];
    let z4 = input[6];
    let tmp10 = z4 * W(3580);
    let tmp11 = z4 * W(9373);
    let tmp12 = z1 - tmp10;
    let tmp13 = z1 + tmp11;
    let z1 = z1 - ((tmp11 - tmp10) << (1));
    let z4 = z2 - z3;
    let z3 = z3 + (z2);
    let tmp10 = z3 * W(10958);
    let tmp11 = z4 * W(374);
    let z2 = z2 * W(11795);
    let tmp20 = tmp13 + tmp10 + tmp11;
    let tmp23 = tmp12 - tmp10 + tmp11 + z2;
    let tmp10 = z3 * W(4482);
    let tmp11 = z4 * W(3271);
    let tmp25 = tmp13 - tmp10 - tmp11;
    let tmp26 = tmp12 + tmp10 - tmp11 - z2;
    let tmp10 = z3 * W(6476);
    let tmp11 = z4 * W(2896);
    let tmp21 = tmp12 + tmp10 + tmp11;
    let tmp24 = tmp13 - tmp10 + tmp11;
    let tmp11 = tmp11 + (tmp11);
    let tmp22 = z1 + tmp11;
    let tmp27 = z1 - tmp11 - tmp11;
    let z1 = input[1];
    let z2 = input[3];
    let z4 = input[5];
    let z3 = z4 * W(10033);
    let z4 = input[7];
    let tmp13 = z2 - z4;
    let tmp15 = (z1 + tmp13) * W(6810);
    let tmp11 = tmp15 + (z1 * W(4209));
    let tmp14 = tmp15 - (tmp13 * W(17828));
    let tmp13 = z2 * -W(6810);
    let tmp15 = z2 * -W(11018);
    let z2 = z1 - z4;
    let tmp12 = z3 + (z2 * W(11522));
    let tmp10 = tmp12 + (z4 * W(20131)) - tmp15;
    let tmp16 = tmp12 - (z1 * W(9113)) + tmp13;
    let tmp12 = (z2 * W(10033)) - z3;
    let z2 = (z1 + z4) * W(4712);
    let tmp13 = tmp13 + (z2 + (z1 * W(3897)) - z3);
    let tmp15 = tmp15 + (z2 - (z4 * W(7121)) + z3);
    [
        ((tmp20 + tmp10) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp21 + tmp11) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp22 + tmp12) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp23 + tmp13) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp24 + tmp14) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp25 + tmp15) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp26 + tmp16) >> (CONST_BITS + pass1_bits + 3)),
        (tmp27 >> (CONST_BITS + pass1_bits + 3)),
        ((tmp26 - tmp16) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp25 - tmp15) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp24 - tmp14) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp23 - tmp13) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp22 - tmp12) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp21 - tmp11) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp20 - tmp10) >> (CONST_BITS + pass1_bits + 3)),
    ]
}

pub(super) fn column_16(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 16] {
    let tmp0 = input[0];
    let tmp0 = tmp0 << (CONST_BITS);
    let tmp0 = tmp0 + (W(1) << (CONST_BITS - pass1_bits - 1));
    let z1 = input[4];
    let tmp1 = z1 * W(10703);
    let tmp2 = z1 * W(4433);
    let tmp10 = tmp0 + tmp1;
    let tmp11 = tmp0 - tmp1;
    let tmp12 = tmp0 + tmp2;
    let tmp13 = tmp0 - tmp2;
    let z1 = input[2];
    let z2 = input[6];
    let z3 = z1 - z2;
    let z4 = z3 * W(2260);
    let z3 = z3 * W(11363);
    let tmp0 = z3 + (z2 * W(20995));
    let tmp1 = z4 + (z1 * W(7373));
    let tmp2 = z3 - (z1 * W(4926));
    let tmp3 = z4 - (z2 * W(4176));
    let tmp20 = tmp10 + tmp0;
    let tmp27 = tmp10 - tmp0;
    let tmp21 = tmp12 + tmp1;
    let tmp26 = tmp12 - tmp1;
    let tmp22 = tmp13 + tmp2;
    let tmp25 = tmp13 - tmp2;
    let tmp23 = tmp11 + tmp3;
    let tmp24 = tmp11 - tmp3;
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let z4 = input[7];
    let tmp11 = z1 + z3;
    let tmp1 = (z1 + z2) * W(11086);
    let tmp2 = tmp11 * W(10217);
    let tmp3 = (z1 + z4) * W(8956);
    let tmp10 = (z1 - z4) * W(7350);
    let tmp11 = tmp11 * W(5461);
    let tmp12 = (z1 - z2) * W(3363);
    let tmp0 = tmp1 + tmp2 + tmp3 - (z1 * W(18730));
    let tmp13 = tmp10 + tmp11 + tmp12 - (z1 * W(15038));
    let z1 = (z2 + z3) * W(1136);
    let tmp1 = tmp1 + (z1 + (z2 * W(589)));
    let tmp2 = tmp2 + (z1 - (z3 * W(9222)));
    let z1 = (z3 - z2) * W(11529);
    let tmp11 = tmp11 + (z1 - (z3 * W(6278)));
    let tmp12 = tmp12 + (z1 + (z2 * W(16154)));
    let z2 = z2 + (z4);
    let z1 = z2 * -W(5461);
    let tmp1 = tmp1 + (z1);
    let tmp3 = tmp3 + (z1 + (z4 * W(8728)));
    let z2 = z2 * -W(10217);
    let tmp10 = tmp10 + (z2 + (z4 * W(25733)));
    let tmp12 = tmp12 + (z2);
    let z2 = (z3 + z4) * -W(11086);
    let tmp2 = tmp2 + (z2);
    let tmp3 = tmp3 + (z2);
    let z2 = (z4 - z3) * W(3363);
    let tmp10 = tmp10 + (z2);
    let tmp11 = tmp11 + (z2);
    [
        ((tmp20 + tmp0) >> (CONST_BITS - pass1_bits)),
        ((tmp21 + tmp1) >> (CONST_BITS - pass1_bits)),
        ((tmp22 + tmp2) >> (CONST_BITS - pass1_bits)),
        ((tmp23 + tmp3) >> (CONST_BITS - pass1_bits)),
        ((tmp24 + tmp10) >> (CONST_BITS - pass1_bits)),
        ((tmp25 + tmp11) >> (CONST_BITS - pass1_bits)),
        ((tmp26 + tmp12) >> (CONST_BITS - pass1_bits)),
        ((tmp27 + tmp13) >> (CONST_BITS - pass1_bits)),
        ((tmp27 - tmp13) >> (CONST_BITS - pass1_bits)),
        ((tmp26 - tmp12) >> (CONST_BITS - pass1_bits)),
        ((tmp25 - tmp11) >> (CONST_BITS - pass1_bits)),
        ((tmp24 - tmp10) >> (CONST_BITS - pass1_bits)),
        ((tmp23 - tmp3) >> (CONST_BITS - pass1_bits)),
        ((tmp22 - tmp2) >> (CONST_BITS - pass1_bits)),
        ((tmp21 - tmp1) >> (CONST_BITS - pass1_bits)),
        ((tmp20 - tmp0) >> (CONST_BITS - pass1_bits)),
    ]
}

pub(super) fn row_16(input: [W<i32>; 8], pass1_bits: usize) -> [W<i32>; 16] {
    let tmp0 = input[0] + (W(1) << (pass1_bits + 2));
    let tmp0 = tmp0 << (CONST_BITS);
    let z1 = input[4];
    let tmp1 = z1 * W(10703);
    let tmp2 = z1 * W(4433);
    let tmp10 = tmp0 + tmp1;
    let tmp11 = tmp0 - tmp1;
    let tmp12 = tmp0 + tmp2;
    let tmp13 = tmp0 - tmp2;
    let z1 = input[2];
    let z2 = input[6];
    let z3 = z1 - z2;
    let z4 = z3 * W(2260);
    let z3 = z3 * W(11363);
    let tmp0 = z3 + (z2 * W(20995));
    let tmp1 = z4 + (z1 * W(7373));
    let tmp2 = z3 - (z1 * W(4926));
    let tmp3 = z4 - (z2 * W(4176));
    let tmp20 = tmp10 + tmp0;
    let tmp27 = tmp10 - tmp0;
    let tmp21 = tmp12 + tmp1;
    let tmp26 = tmp12 - tmp1;
    let tmp22 = tmp13 + tmp2;
    let tmp25 = tmp13 - tmp2;
    let tmp23 = tmp11 + tmp3;
    let tmp24 = tmp11 - tmp3;
    let z1 = input[1];
    let z2 = input[3];
    let z3 = input[5];
    let z4 = input[7];
    let tmp11 = z1 + z3;
    let tmp1 = (z1 + z2) * W(11086);
    let tmp2 = tmp11 * W(10217);
    let tmp3 = (z1 + z4) * W(8956);
    let tmp10 = (z1 - z4) * W(7350);
    let tmp11 = tmp11 * W(5461);
    let tmp12 = (z1 - z2) * W(3363);
    let tmp0 = tmp1 + tmp2 + tmp3 - (z1 * W(18730));
    let tmp13 = tmp10 + tmp11 + tmp12 - (z1 * W(15038));
    let z1 = (z2 + z3) * W(1136);
    let tmp1 = tmp1 + (z1 + (z2 * W(589)));
    let tmp2 = tmp2 + (z1 - (z3 * W(9222)));
    let z1 = (z3 - z2) * W(11529);
    let tmp11 = tmp11 + (z1 - (z3 * W(6278)));
    let tmp12 = tmp12 + (z1 + (z2 * W(16154)));
    let z2 = z2 + (z4);
    let z1 = z2 * -W(5461);
    let tmp1 = tmp1 + (z1);
    let tmp3 = tmp3 + (z1 + (z4 * W(8728)));
    let z2 = z2 * -W(10217);
    let tmp10 = tmp10 + (z2 + (z4 * W(25733)));
    let tmp12 = tmp12 + (z2);
    let z2 = (z3 + z4) * -W(11086);
    let tmp2 = tmp2 + (z2);
    let tmp3 = tmp3 + (z2);
    let z2 = (z4 - z3) * W(3363);
    let tmp10 = tmp10 + (z2);
    let tmp11 = tmp11 + (z2);
    [
        ((tmp20 + tmp0) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp21 + tmp1) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp22 + tmp2) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp23 + tmp3) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp24 + tmp10) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp25 + tmp11) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp26 + tmp12) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp27 + tmp13) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp27 - tmp13) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp26 - tmp12) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp25 - tmp11) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp24 - tmp10) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp23 - tmp3) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp22 - tmp2) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp21 - tmp1) >> (CONST_BITS + pass1_bits + 3)),
        ((tmp20 - tmp0) >> (CONST_BITS + pass1_bits + 3)),
    ]
}
