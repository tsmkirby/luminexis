// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/metadata/identify.cpp, src/metadata/normalize_model.cpp, and src/tables/colordata.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

pub(super) const SENSOR_GEOMETRY: &[[u16; 11]] = &[
    [1944, 1416, 0, 0, 48, 0, 0, 0, 0, 0, 0],
    [2144, 1560, 4, 8, 52, 2, 0, 0, 0, 25, 0],
    [2224, 1456, 48, 6, 0, 2, 0, 0, 0, 0, 0],
    [2376, 1728, 12, 6, 52, 2, 0, 0, 0, 0, 0],
    [2672, 1968, 12, 6, 44, 2, 0, 0, 0, 0, 0],
    [3152, 2068, 64, 12, 0, 0, 16, 0, 0, 0, 0],
    [3160, 2344, 44, 12, 4, 4, 0, 0, 0, 0, 0],
    [3344, 2484, 4, 6, 52, 6, 0, 0, 0, 0, 0],
    [3516, 2328, 42, 14, 0, 0, 0, 0, 0, 0, 0],
    [3596, 2360, 74, 12, 0, 0, 0, 0, 0, 0, 0],
    [3744, 2784, 52, 12, 8, 12, 0, 0, 0, 0, 0],
    [3944, 2622, 30, 18, 6, 2, 0, 0, 0, 0, 0],
    [3948, 2622, 42, 18, 0, 2, 0, 0, 0, 0, 0],
    [3984, 2622, 76, 20, 0, 2, 14, 0, 0, 0, 0],
    [4032, 2656, 112, 44, 10, 0, 0, 0, 0, 0, 0],
    [4104, 3048, 48, 12, 24, 12, 0, 0, 0, 0, 0],
    [4116, 2178, 4, 2, 0, 0, 0, 0, 0, 0, 0],
    [4152, 2772, 192, 12, 0, 0, 0, 0, 0, 0, 0],
    [4160, 3124, 104, 11, 8, 65, 0, 0, 0, 0, 0],
    [4176, 3062, 96, 17, 8, 0, 0, 16, 0, 7, 0x49],
    [4192, 3062, 96, 17, 24, 0, 0, 16, 0, 0, 0x49],
    [4312, 2876, 22, 18, 0, 2, 0, 0, 0, 0, 0],
    [4352, 2850, 144, 46, 0, 0, 0, 0, 0, 0, 0],
    [4352, 2874, 62, 18, 0, 0, 0, 0, 0, 0, 0],
    [4476, 2954, 90, 34, 0, 0, 0, 0, 0, 0, 0],
    [4480, 3348, 12, 10, 36, 12, 0, 0, 0, 18, 0x49],
    [4480, 3366, 80, 50, 0, 0, 0, 0, 0, 0, 0],
    [4496, 3366, 80, 50, 12, 0, 0, 0, 0, 0, 0],
    [4768, 3516, 96, 16, 0, 0, 0, 16, 0, 0, 0],
    [4832, 3204, 62, 26, 0, 0, 0, 0, 0, 0, 0],
    [4832, 3228, 62, 51, 0, 0, 0, 0, 0, 0, 0],
    [5108, 3349, 98, 13, 0, 0, 0, 0, 0, 0, 0],
    [5120, 3318, 142, 45, 62, 0, 0, 0, 0, 0, 0],
    [5280, 3528, 72, 52, 0, 0, 0, 0, 0, 0, 0],
    [5344, 3516, 142, 51, 0, 0, 0, 0, 0, 0, 0],
    [5344, 3584, 126, 100, 0, 2, 0, 0, 0, 0, 0],
    [5344, 3950, 98, 18, 0, 0, 0, 24, 0, 0, 0],
    [5360, 3516, 158, 51, 0, 0, 0, 0, 0, 0, 0],
    [5568, 3708, 72, 38, 0, 0, 0, 0, 0, 0, 0],
    [5632, 3710, 96, 17, 0, 0, 0, 16, 0, 0, 0x49],
    [5712, 3774, 62, 20, 10, 2, 0, 0, 0, 0, 0],
    [5792, 3804, 158, 51, 0, 0, 0, 0, 0, 0, 0],
    [5920, 3950, 122, 80, 2, 0, 0, 0, 0, 0, 0],
    [6096, 4051, 76, 35, 0, 0, 0, 0, 0, 0, 0],
    [6096, 4056, 72, 34, 0, 0, 0, 0, 0, 0, 0],
    [6288, 4056, 264, 36, 0, 0, 0, 0, 0, 0, 0],
    [6384, 4224, 120, 44, 0, 0, 0, 0, 0, 0, 0],
    [6880, 4544, 136, 42, 0, 0, 0, 0, 0, 0, 0],
    [6888, 4546, 146, 48, 0, 0, 0, 0, 0, 0, 0],
    [7128, 4732, 144, 72, 0, 0, 0, 0, 0, 0, 0],
    [8896, 5920, 160, 64, 0, 0, 0, 0, 0, 0, 0],
    [6192, 4152, 160, 120, 0, 0, 0, 0, 0, 0, 0],
    [6192, 4060, 168, 52, 24, 8, 16, 48, 32, 0, 0],
    [6188, 4120, 154, 96, 12, 0, 16, 48, 32, 0, 0],
    [8480, 5650, 258, 162, 0, 0, 128, 2, 128, 0, 0],
    [5376, 3574, 258, 162, 0, 0, 128, 2, 128, 0, 0],
    [6160, 4144, 128, 120, 0, 0, 0, 0, 0, 0, 0],
];

pub(super) const MODEL_IDS: &[(u32, &str)] = &[
    (0x00000412, "EOS M50"),
    (0x00000811, "EOS M6 Mark II"),
    (0x00000812, "EOS M200"),
    (0x01140000, "EOS D30"),
    (0x01668000, "EOS D60"),
    (0x03740000, "EOS M3"),
    (0x03840000, "EOS M10"),
    (0x03940000, "EOS M5"),
    (0x03980000, "EOS M100"),
    (0x04070000, "EOS M6"),
    (0x40000218, "EOS R5 C"),
    (0x80000001, "EOS-1D"),
    (0x80000167, "EOS-1Ds"),
    (0x80000168, "EOS 10D"),
    (0x80000169, "EOS-1D Mark III"),
    (0x80000170, "EOS 300D"),
    (0x80000174, "EOS-1D Mark II"),
    (0x80000175, "EOS 20D"),
    (0x80000176, "EOS 450D"),
    (0x80000188, "EOS-1Ds Mark II"),
    (0x80000189, "EOS 350D"),
    (0x80000190, "EOS 40D"),
    (0x80000213, "EOS 5D"),
    (0x80000215, "EOS-1Ds Mark III"),
    (0x80000218, "EOS 5D Mark II"),
    (0x80000232, "EOS-1D Mark II N"),
    (0x80000234, "EOS 30D"),
    (0x80000236, "EOS 400D"),
    (0x80000250, "EOS 7D"),
    (0x80000252, "EOS 500D"),
    (0x80000254, "EOS 1000D"),
    (0x80000261, "EOS 50D"),
    (0x80000269, "EOS-1D X"),
    (0x80000270, "EOS 550D"),
    (0x80000281, "EOS-1D Mark IV"),
    (0x80000285, "EOS 5D Mark III"),
    (0x80000286, "EOS 600D"),
    (0x80000287, "EOS 60D"),
    (0x80000288, "EOS 1100D"),
    (0x80000289, "EOS 7D Mark II"),
    (0x80000301, "EOS 650D"),
    (0x80000302, "EOS 6D"),
    (0x80000324, "EOS-1D C"),
    (0x80000325, "EOS 70D"),
    (0x80000326, "EOS 700D"),
    (0x80000327, "EOS 1200D"),
    (0x80000328, "EOS-1D X Mark II"),
    (0x80000331, "EOS M"),
    (0x80000346, "EOS 100D"),
    (0x80000347, "EOS 760D"),
    (0x80000349, "EOS 5D Mark IV"),
    (0x80000350, "EOS 80D"),
    (0x80000355, "EOS M2"),
    (0x80000382, "EOS 5DS"),
    (0x80000393, "EOS 750D"),
    (0x80000401, "EOS 5DS R"),
    (0x80000404, "EOS 1300D"),
    (0x80000405, "EOS 800D"),
    (0x80000406, "EOS 6D Mark II"),
    (0x80000408, "EOS 77D"),
    (0x80000417, "EOS 200D"),
    (0x80000421, "EOS R5"),
    (0x80000422, "EOS 3000D"),
    (0x80000424, "EOS R"),
    (0x80000428, "EOS-1D X Mark III"),
    (0x80000432, "EOS 1500D"),
    (0x80000433, "EOS RP"),
    (0x80000435, "EOS 850D"),
    (0x80000436, "EOS 250D"),
    (0x80000437, "EOS 90D"),
    (0x80000450, "EOS R3"),
    (0x80000453, "EOS R6"),
    (0x80000464, "EOS R7"),
    (0x80000465, "EOS R10"),
    (0x80000468, "EOS M50 Mark II"),
    (0x80000480, "EOS R50"),
    (0x80000481, "EOS R6 Mark II"),
    (0x80000487, "EOS R8"),
    (0x80000495, "EOS R1"),
    (0x80000496, "EOS R5 Mark II"),
    (0x80000497, "PowerShot V1"),
    (0x80000498, "EOS R100"),
    (0x80000516, "EOS R50 V"),
    (0x80000518, "EOS R6 Mark III"),
];

pub(super) struct Calibration {
    pub prefix: &'static str,
    pub black: i32,
    pub maximum: u32,
    pub matrix: [i32; 12],
}

pub(super) const CALIBRATIONS: &[Calibration] = &[
    Calibration {
        prefix: "EOS D30",
        black: 0,
        maximum: 0,
        matrix: [
            9900, -2771, -1324, -7072, 14229, 3140, -2790, 3344, 8861, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS D60",
        black: 0,
        maximum: 0xfa0,
        matrix: [
            6211, -1358, -896, -8557, 15766, 3012, -3001, 3507, 8567, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 5D Mark IV",
        black: 0,
        maximum: 0,
        matrix: [
            6446, -366, -864, -4436, 12204, 2513, -952, 2496, 6348, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 5D Mark III",
        black: 0,
        maximum: 0x3c80,
        matrix: [
            6722, -635, -963, -4287, 12460, 2028, -908, 2162, 5668, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 5D Mark II",
        black: 0,
        maximum: 0x3cf0,
        matrix: [
            4716, 603, -830, -7798, 15474, 2480, -1496, 1937, 6651, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 5D",
        black: 0,
        maximum: 0xe6c,
        matrix: [
            6347, -479, -972, -8297, 15954, 2480, -1968, 2131, 7649, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 6D Mark II",
        black: 0,
        maximum: 0x38de,
        matrix: [
            6875, -970, -932, -4691, 12459, 2501, -874, 1953, 5809, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 6D",
        black: 0,
        maximum: 0x3c82,
        matrix: [
            7034, -804, -1014, -4420, 12564, 2058, -851, 1994, 5758, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 77D",
        black: 0,
        maximum: 0,
        matrix: [
            7377, -742, -998, -4235, 11981, 2549, -673, 1918, 5538, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 7D Mark II",
        black: 0,
        maximum: 0x3510,
        matrix: [
            7268, -1082, -969, -4186, 11839, 2663, -825, 2029, 5839, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 7D",
        black: 0,
        maximum: 0x3510,
        matrix: [
            6844, -996, -856, -3876, 11761, 2396, -593, 1772, 6198, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 850D",
        black: 0,
        maximum: 0,
        matrix: [
            9079, -1923, -1236, -4677, 12454, 2492, -922, 2319, 5565, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 800D",
        black: 0,
        maximum: 0,
        matrix: [
            6970, -512, -968, -4425, 12161, 2553, -739, 1982, 5601, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 80D",
        black: 0,
        maximum: 0,
        matrix: [
            7457, -671, -937, -4849, 12495, 2643, -1213, 2354, 5492, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 10D",
        black: 0,
        maximum: 0xfa0,
        matrix: [
            8250, -2044, -1127, -8092, 15606, 2664, -2893, 3453, 8348, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 250D",
        black: 0,
        maximum: 0,
        matrix: [
            9079, -1923, -1236, -4677, 12454, 2492, -922, 2319, 5565, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 200D",
        black: 0,
        maximum: 0,
        matrix: [
            7377, -742, -998, -4235, 11981, 2549, -673, 1918, 5538, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 20Da",
        black: 0,
        maximum: 0,
        matrix: [
            14155, -5065, -1382, -6550, 14633, 2039, -1623, 1824, 6561, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 20D",
        black: 0,
        maximum: 0xfff,
        matrix: [
            6599, -537, -891, -8071, 15783, 2424, -1983, 2234, 7462, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 30D",
        black: 0,
        maximum: 0,
        matrix: [
            6257, -303, -1000, -7880, 15621, 2396, -1714, 1904, 7046, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 40D",
        black: 0,
        maximum: 0x3f60,
        matrix: [
            6071, -747, -856, -7653, 15365, 2441, -2025, 2553, 7315, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 50D",
        black: 0,
        maximum: 0x3d93,
        matrix: [
            4920, 616, -593, -6493, 13964, 2784, -1774, 3178, 7005, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 60Da",
        black: 0,
        maximum: 0x2ff7,
        matrix: [
            17492, -7240, -2023, -1791, 10323, 1701, -186, 1329, 5406, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 60D",
        black: 0,
        maximum: 0x2ff7,
        matrix: [
            6719, -994, -925, -4408, 12426, 2211, -887, 2129, 6051, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 70D",
        black: 0,
        maximum: 0x3bc7,
        matrix: [
            7034, -804, -1014, -4420, 12564, 2058, -851, 1994, 5758, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 100D",
        black: 0,
        maximum: 0x350f,
        matrix: [
            6602, -841, -939, -4472, 12458, 2247, -975, 2039, 6148, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 300D",
        black: 0,
        maximum: 0xfa0,
        matrix: [
            8250, -2044, -1127, -8092, 15606, 2664, -2893, 3453, 8348, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 350D",
        black: 0,
        maximum: 0xfff,
        matrix: [
            6018, -617, -965, -8645, 15881, 2975, -1530, 1719, 7642, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 3000D",
        black: 0,
        maximum: 0,
        matrix: [
            6939, -1016, -866, -4428, 12473, 2177, -1175, 2178, 6162, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 400D",
        black: 0,
        maximum: 0xe8e,
        matrix: [
            7054, -1501, -990, -8156, 15544, 2812, -1278, 1414, 7796, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 450D",
        black: 0,
        maximum: 0x390d,
        matrix: [
            5784, -262, -821, -7539, 15064, 2672, -1982, 2681, 7427, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 500D",
        black: 0,
        maximum: 0x3479,
        matrix: [
            4763, 712, -646, -6821, 14399, 2640, -1921, 3276, 6561, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 550D",
        black: 0,
        maximum: 0x3dd7,
        matrix: [
            6941, -1164, -857, -3825, 11597, 2534, -416, 1540, 6039, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 600D",
        black: 0,
        maximum: 0x3510,
        matrix: [
            6461, -907, -882, -4300, 12184, 2378, -819, 1944, 5931, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 650D",
        black: 0,
        maximum: 0x354d,
        matrix: [
            6602, -841, -939, -4472, 12458, 2247, -975, 2039, 6148, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 750D",
        black: 0,
        maximum: 0x3c00,
        matrix: [
            6362, -823, -847, -4426, 12109, 2616, -743, 1857, 5635, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 760D",
        black: 0,
        maximum: 0x3c00,
        matrix: [
            6362, -823, -847, -4426, 12109, 2616, -743, 1857, 5635, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 700D",
        black: 0,
        maximum: 0x3c00,
        matrix: [
            6602, -841, -939, -4472, 12458, 2247, -975, 2039, 6148, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 90D",
        black: 0,
        maximum: 0,
        matrix: [
            11498, -3759, -1516, -5073, 12954, 2349, -892, 1867, 6118, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 1000D",
        black: 0,
        maximum: 0xe43,
        matrix: [
            6771, -1139, -977, -7818, 15123, 2928, -1244, 1437, 7533, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 1100D",
        black: 0,
        maximum: 0x3510,
        matrix: [
            6444, -904, -893, -4563, 12308, 2535, -903, 2016, 6728, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 1200D",
        black: 0,
        maximum: 0x37c2,
        matrix: [
            6461, -907, -882, -4300, 12184, 2378, -819, 1944, 5931, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 1300D",
        black: 0,
        maximum: 0x37c2,
        matrix: [
            6939, -1016, -866, -4428, 12473, 2177, -1175, 2178, 6162, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS 1500D",
        black: 0,
        maximum: 0,
        matrix: [
            8300, -2110, -1120, -4917, 12694, 2482, -938, 2141, 5666, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS RP",
        black: 0,
        maximum: 0,
        matrix: [
            8608, -2097, -1178, -5425, 13265, 2383, -1149, 2238, 5680, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS R3",
        black: 0,
        maximum: 0,
        matrix: [
            9423, -2839, -1195, -4532, 12377, 2415, -483, 1374, 5276, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS R50",
        black: 0,
        maximum: 0,
        matrix: [
            9269, -2012, -1107, -3990, 11762, 2527, -569, 2093, 4913, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS R100",
        black: 0,
        maximum: 0,
        matrix: [
            8230, -1515, -1032, -4179, 12005, 2454, -649, 2076, 4711, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS R5 Mark II",
        black: 0,
        maximum: 0,
        matrix: [
            9396, -2598, -1207, -4408, 12296, 2369, -505, 1575, 6077, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS R5",
        black: 0,
        maximum: 0,
        matrix: [
            9766, -2953, -1254, -4276, 12116, 2433, -437, 1336, 5131, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS R6 Mark III",
        black: 0,
        maximum: 0,
        matrix: [
            8309, -1786, -1095, -4851, 12736, 2353, -956, 1911, 5534, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS R6 Mark II",
        black: 0,
        maximum: 0,
        matrix: [
            9539, -2795, -1224, -4175, 11998, 2458, -465, 1755, 6048, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS R6",
        black: 0,
        maximum: 0,
        matrix: [
            8293, -1611, -1132, -4759, 12711, 2275, -1013, 2415, 5509, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS R7",
        black: 0,
        maximum: 0,
        matrix: [
            10424, -3138, -1300, -4221, 11938, 2584, -547, 1658, 6183, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS R8",
        black: 0,
        maximum: 0,
        matrix: [
            9539, -2795, -1224, -4175, 11998, 2458, -465, 1755, 6048, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS R10",
        black: 0,
        maximum: 0,
        matrix: [
            9269, -2012, -1107, -3990, 11762, 2527, -569, 2093, 4913, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS R1",
        black: 0,
        maximum: 0,
        matrix: [
            9020, -2275, -1209, -4916, 12856, 2284, -923, 1953, 5928, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS Ra",
        black: 0,
        maximum: 0,
        matrix: [
            22880, -11531, -2223, -2034, 10469, 1809, 316, 1401, 5769, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS R",
        black: 0,
        maximum: 0,
        matrix: [
            8293, -1789, -1094, -5025, 12925, 2327, -1199, 2769, 6108, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS M6 Mark II",
        black: 0,
        maximum: 0,
        matrix: [
            11498, -3759, -1516, -5073, 12954, 2349, -892, 1867, 6118, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS M6",
        black: 0,
        maximum: 0,
        matrix: [
            8532, -701, -1167, -4095, 11879, 2508, -797, 2424, 7010, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS M50 Mark II",
        black: 0,
        maximum: 0,
        matrix: [
            10463, -2173, -1437, -4856, 12635, 2482, -1216, 2915, 7237, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS M50",
        black: 0,
        maximum: 0,
        matrix: [
            8532, -701, -1167, -4095, 11879, 2508, -797, 2424, 7010, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS M5",
        black: 0,
        maximum: 0,
        matrix: [
            8532, -701, -1167, -4095, 11879, 2508, -797, 2424, 7010, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS M3",
        black: 0,
        maximum: 0,
        matrix: [
            6362, -823, -847, -4426, 12109, 2616, -743, 1857, 5635, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS M200",
        black: 0,
        maximum: 0,
        matrix: [
            10463, -2173, -1437, -4856, 12635, 2482, -1216, 2915, 7237, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS M2",
        black: 0,
        maximum: 0,
        matrix: [
            6400, -480, -888, -5294, 13416, 2047, -1296, 2203, 6137, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS M100",
        black: 0,
        maximum: 0,
        matrix: [
            8532, -701, -1167, -4095, 11879, 2508, -797, 2424, 7010, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS M10",
        black: 0,
        maximum: 0,
        matrix: [
            6400, -480, -888, -5294, 13416, 2047, -1296, 2203, 6137, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS M",
        black: 0,
        maximum: 0,
        matrix: [
            6602, -841, -939, -4472, 12458, 2247, -975, 2039, 6148, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS-1Ds Mark III",
        black: 0,
        maximum: 0x3bb0,
        matrix: [
            5859, -211, -930, -8255, 16017, 2353, -1732, 1887, 7448, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS-1Ds Mark II",
        black: 0,
        maximum: 0xe80,
        matrix: [
            6517, -602, -867, -8180, 15926, 2378, -1618, 1771, 7633, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS-1D Mark IV",
        black: 0,
        maximum: 0x3bb0,
        matrix: [
            6014, -220, -795, -4109, 12014, 2361, -561, 1824, 5787, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS-1D Mark III",
        black: 0,
        maximum: 0x3bb0,
        matrix: [
            6291, -540, -976, -8350, 16145, 2311, -1714, 1858, 7326, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS-1D Mark II N",
        black: 0,
        maximum: 0xe80,
        matrix: [
            6240, -466, -822, -8180, 15825, 2500, -1801, 1938, 8042, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS-1D Mark II",
        black: 0,
        maximum: 0xe80,
        matrix: [
            6264, -582, -724, -8312, 15948, 2504, -1744, 1919, 8664, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS-1Ds",
        black: 0,
        maximum: 0xe20,
        matrix: [
            3925, 4060, -1739, -8973, 16552, 2545, -3287, 3945, 8243, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS-1D C",
        black: 0,
        maximum: 0x3c4e,
        matrix: [
            6847, -614, -1014, -4669, 12737, 2139, -1197, 2488, 6846, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS-1D X Mark III",
        black: 0,
        maximum: 0,
        matrix: [
            8971, -2022, -1242, -5405, 13249, 2380, -1280, 2483, 6072, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS-1D X Mark II",
        black: 0,
        maximum: 0x3c4e,
        matrix: [
            7596, -978, -967, -4808, 12571, 2503, -1398, 2567, 5752, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS-1D X",
        black: 0,
        maximum: 0x3c4e,
        matrix: [
            6847, -614, -1014, -4669, 12737, 2139, -1197, 2488, 6846, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS-1D",
        black: 0,
        maximum: 0xe20,
        matrix: [
            6806, -179, -1020, -8097, 16415, 1687, -3267, 4236, 7690, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "EOS C500",
        black: 853,
        maximum: 0,
        matrix: [
            17851, -10604, 922, -7425, 16662, 763, -3660, 3636, 22278, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "IXUS 160",
        black: 0,
        maximum: 0,
        matrix: [
            11657, -3781, -1136, -3544, 11262, 2283, -160, 1219, 4700, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot 600",
        black: 0,
        maximum: 0,
        matrix: [
            -3822, 10019, 1311, 4085, -157, 3386, -5341, 10829, 4812, -1969, 10969, 1126,
        ],
    },
    Calibration {
        prefix: "PowerShot A3300 IS",
        black: 0,
        maximum: 0,
        matrix: [
            10826, -3654, -1023, -3215, 11310, 1906, 0, 999, 4960, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot A460",
        black: 0,
        maximum: 0,
        matrix: [
            6493, -2338, -885, -1589, 5934, 697, -445, 1368, 2543, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot A470",
        black: 0,
        maximum: 0,
        matrix: [
            12513, -4407, -1242, -2680, 10276, 2405, -878, 2215, 4734, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot A530",
        black: 0,
        maximum: 0,
        matrix: [
            7252, -2405, -1223, -2102, 6560, 523, -112, 704, 3007, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot A50",
        black: 0,
        maximum: 0,
        matrix: [
            -6233, 10706, 1825, 3260, 821, 3980, -6512, 10745, 6287, -2539, 12232, 262,
        ],
    },
    Calibration {
        prefix: "PowerShot A5",
        black: 0,
        maximum: 0,
        matrix: [
            -5707, 10308, 2002, 2662, 1829, 4139, -6265, 11063, 6033, -2659, 11911, 593,
        ],
    },
    Calibration {
        prefix: "PowerShot A610",
        black: 0,
        maximum: 0,
        matrix: [
            15591, -6402, -1592, -5365, 13198, 2168, -1300, 1824, 5075, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot A620",
        black: 0,
        maximum: 0,
        matrix: [
            15265, -6193, -1558, -4125, 12116, 2010, -888, 1639, 5220, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot A630",
        black: 0,
        maximum: 0,
        matrix: [
            14201, -5308, -1757, -6087, 14472, 1617, -2191, 3105, 5348, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot A640",
        black: 0,
        maximum: 0,
        matrix: [
            13124, -5329, -1390, -3602, 11658, 1944, -1612, 2863, 4885, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot A650 IS",
        black: 0,
        maximum: 0,
        matrix: [
            9427, -3036, -959, -2581, 10671, 1911, -1039, 1982, 4430, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot A720 IS",
        black: 0,
        maximum: 0,
        matrix: [
            14573, -5482, -1546, -1266, 9799, 1468, -1040, 1912, 3810, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot D10",
        black: 127,
        maximum: 0,
        matrix: [
            14052, -5229, -1156, -1325, 9420, 2252, -498, 1957, 4116, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G10",
        black: 0,
        maximum: 0,
        matrix: [
            11093, -3906, -1028, -5047, 12492, 2879, -1003, 1750, 5561, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G11",
        black: 0,
        maximum: 0,
        matrix: [
            12177, -4817, -1069, -1612, 9864, 2049, -98, 850, 4471, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G12",
        black: 0,
        maximum: 0,
        matrix: [
            13244, -5501, -1248, -1508, 9858, 1935, -270, 1083, 4366, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G15",
        black: 0,
        maximum: 0,
        matrix: [
            7474, -2301, -567, -4056, 11456, 2975, -222, 716, 4181, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G16",
        black: 0,
        maximum: 0,
        matrix: [
            8020, -2687, -682, -3704, 11879, 2052, -965, 1921, 5556, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G1 X Mark III",
        black: 0,
        maximum: 0,
        matrix: [
            8532, -701, -1167, -4095, 11879, 2508, -797, 2424, 7010, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G1 X Mark II",
        black: 0,
        maximum: 0,
        matrix: [
            7378, -1255, -1043, -4088, 12251, 2048, -876, 1946, 5805, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G1 X",
        black: 0,
        maximum: 0,
        matrix: [
            7378, -1255, -1043, -4088, 12251, 2048, -876, 1946, 5805, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G1",
        black: 0,
        maximum: 0,
        matrix: [
            -5686, 10300, 2223, 4725, -1157, 4383, -6128, 10783, 6163, -2688, 12093, 604,
        ],
    },
    Calibration {
        prefix: "PowerShot G2",
        black: 0,
        maximum: 0,
        matrix: [
            9194, -2787, -1059, -8098, 15657, 2608, -2610, 3064, 7867, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G3 X",
        black: 0,
        maximum: 0,
        matrix: [
            9701, -3857, -921, -3149, 11537, 1817, -786, 1817, 5147, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G3",
        black: 0,
        maximum: 0,
        matrix: [
            9326, -2882, -1084, -7940, 15447, 2677, -2620, 3090, 7740, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G5 X Mark II",
        black: 0,
        maximum: 0,
        matrix: [
            11629, -5713, -914, -2706, 11090, 1842, -206, 1225, 5515, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G5 X",
        black: 0,
        maximum: 0,
        matrix: [
            9602, -3823, -937, -2984, 11495, 1675, -407, 1415, 5049, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G5",
        black: 0,
        maximum: 0,
        matrix: [
            9869, -2972, -942, -7314, 15098, 2369, -1898, 2536, 7282, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G6",
        black: 0,
        maximum: 0,
        matrix: [
            9876, -3774, -871, -7613, 14807, 3071, -1448, 1305, 7485, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G7 X Mark III",
        black: 0,
        maximum: 0,
        matrix: [
            11629, -5713, -914, -2706, 11090, 1842, -206, 1225, 5515, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G7 X Mark II",
        black: 0,
        maximum: 0,
        matrix: [
            9602, -3823, -937, -2984, 11495, 1675, -407, 1415, 5049, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G7 X",
        black: 0,
        maximum: 0,
        matrix: [
            9602, -3823, -937, -2984, 11495, 1675, -407, 1415, 5049, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G9 X Mark II",
        black: 0,
        maximum: 0,
        matrix: [
            10056, -4131, -944, -2576, 11143, 1625, -238, 1294, 5179, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G9 X",
        black: 0,
        maximum: 0,
        matrix: [
            9602, -3823, -937, -2984, 11495, 1675, -407, 1415, 5049, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot G9",
        black: 0,
        maximum: 0,
        matrix: [
            7368, -2141, -598, -5621, 13254, 2625, -1418, 1696, 5743, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot S2 IS",
        black: 0,
        maximum: 0,
        matrix: [5477, -1435, -992, -1868, 6639, 510, -58, 792, 2670, 0, 0, 0],
    },
    Calibration {
        prefix: "PowerShot S3 IS",
        black: 0,
        maximum: 0,
        matrix: [
            14062, -5199, -1446, -4712, 12470, 2243, -1286, 2028, 4836, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot S30",
        black: 0,
        maximum: 0,
        matrix: [
            10744, -3813, -1142, -7962, 15966, 2075, -2492, 2805, 7744, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot S40",
        black: 0,
        maximum: 0,
        matrix: [
            8606, -2573, -949, -8237, 15489, 2974, -2649, 3076, 9100, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot S50",
        black: 0,
        maximum: 0,
        matrix: [
            8979, -2658, -871, -7721, 15500, 2357, -1773, 2366, 6634, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot S60",
        black: 0,
        maximum: 0,
        matrix: [
            8794, -2482, -797, -7804, 15403, 2572, -1422, 1996, 7083, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot S70",
        black: 0,
        maximum: 0,
        matrix: [
            9976, -3810, -832, -7115, 14463, 2906, -901, 989, 7889, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot S90",
        black: 0,
        maximum: 0,
        matrix: [
            12374, -5016, -1049, -1677, 9902, 2078, -83, 852, 4683, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot S95",
        black: 0,
        maximum: 0,
        matrix: [
            13440, -5896, -1279, -1236, 9598, 1931, -180, 1001, 4651, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot S120",
        black: 0,
        maximum: 0,
        matrix: [
            6961, -1685, -695, -4625, 12945, 1836, -1114, 2152, 5518, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot S110",
        black: 0,
        maximum: 0,
        matrix: [
            8039, -2643, -654, -3783, 11230, 2930, -206, 690, 4194, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot S100",
        black: 0,
        maximum: 0,
        matrix: [
            7968, -2565, -636, -2873, 10697, 2513, 180, 667, 4211, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot SD300",
        black: 0,
        maximum: 0,
        matrix: [
            6526, -1720, -1075, -1390, 5945, 602, -90, 820, 2380, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot SX1 IS",
        black: 0,
        maximum: 0,
        matrix: [
            6578, -259, -502, -5974, 13030, 3309, -308, 1058, 4970, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot SX20 IS",
        black: 0,
        maximum: 0,
        matrix: [8275, -2904, -1260, -128, 5305, 505, 51, 481, 2450, 0, 0, 0],
    },
    Calibration {
        prefix: "PowerShot SX30 IS",
        black: 0,
        maximum: 0,
        matrix: [
            13014, -4698, -1026, -2001, 9615, 2386, -164, 1423, 3759, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot SX40 HS",
        black: 0,
        maximum: 0,
        matrix: [
            54480, -17404, -8039, -7505, 44044, 1136, -580, 7158, 11891, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot SX50 HS",
        black: 0,
        maximum: 0,
        matrix: [
            12432, -4753, -1247, -2110, 10691, 1629, -412, 1623, 4926, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot SX60 HS",
        black: 0,
        maximum: 0,
        matrix: [
            13161, -5451, -1344, -1989, 10654, 1531, -47, 1271, 4955, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot SX70 HS",
        black: 0,
        maximum: 0,
        matrix: [
            18285, -8907, -1951, -1845, 10688, 1323, 364, 1101, 5139, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot SX110 IS",
        black: 0,
        maximum: 0,
        matrix: [
            14134, -5576, -1527, -1991, 10719, 1273, -1158, 1929, 3581, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot SX120 IS",
        black: 0,
        maximum: 0,
        matrix: [7286, -2242, -1047, 41, 4401, 457, 269, 684, 1864, 0, 0, 0],
    },
    Calibration {
        prefix: "PowerShot SX220 HS",
        black: 0,
        maximum: 0,
        matrix: [
            13898, -5076, -1447, -1405, 10109, 1297, -244, 1860, 3687, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot SX710 HS",
        black: 0,
        maximum: 0,
        matrix: [
            13161, -5451, -1344, -1989, 10654, 1531, -47, 1271, 4955, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot V1",
        black: 0,
        maximum: 0,
        matrix: [
            12600, -4747, -2027, -6110, 15868, -29, 110, 479, 6011, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot Pro1",
        black: 0,
        maximum: 0,
        matrix: [
            10062, -3522, -1000, -7643, 15117, 2730, -765, 817, 7322, 0, 0, 0,
        ],
    },
    Calibration {
        prefix: "PowerShot Pro70",
        black: 34,
        maximum: 0,
        matrix: [
            -5106, 10695, 1576, 3820, 53, 4566, -6497, 10736, 6701, -3336, 11887, 1394,
        ],
    },
    Calibration {
        prefix: "PowerShot Pro90",
        black: 0,
        maximum: 0,
        matrix: [
            -5912, 10768, 2288, 4612, -989, 4333, -6153, 10897, 5944, -2907, 12288, 624,
        ],
    },
];
