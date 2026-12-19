/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "p460_layout.h"
#if defined(P460_CHECK_CB)
typedef dt_iop_colorbalancergb_data_t piece_t;
P460_ABI(piece_t, P460_CB_SIZE, 16);
P460_ABI(dt_iop_colorbalancergb_params_t, 132, 4);
P460_OFFSET(piece_t, global, 0);
P460_OFFSET(piece_t, grey_fulcrum, 160);
P460_OFFSET(piece_t, gamut_LUT, P460_CB_LUT);
P460_OFFSET(piece_t, max_chroma, P460_CB_MAX_CHROMA);
P460_OFFSET(piece_t, checker_color_1, P460_CB_CHECKER);
P460_OFFSET(piece_t, checker_color_2, P460_CB_CHECKER + 16);
P460_OFFSET(piece_t, saturation_formula, P460_CB_FORMULA);
P460_OFFSET(piece_t, checker_size, P460_CB_CHECKER_SIZE);
P460_OFFSET(piece_t, lut_inited, P460_CB_VALID);
P460_OFFSET(piece_t, work_profile, P460_CB_PROFILE);
#elif defined(P460_CHECK_RGB)
typedef dt_iop_rgbcurve_data_t piece_t;
P460_ABI(piece_t, P460_RGB_SIZE, 8);
P460_ABI(dt_iop_rgbcurve_params_t, 516, 4);
P460_OFFSET(piece_t, table, 0);
P460_OFFSET(piece_t, params, P460_RGB_PARAMS);
P460_OFFSET(piece_t, curve, P460_RGB_CURVES);
P460_OFFSET(piece_t, unbounded_coeffs, P460_RGB_COEFFS);
P460_OFFSET(piece_t, curve_changed, P460_RGB_FLAGS);
P460_OFFSET(piece_t, type_work, P460_RGB_PROFILE);
P460_OFFSET(piece_t, filename_work, P460_RGB_FILENAME);
#endif
