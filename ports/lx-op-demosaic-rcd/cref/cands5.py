"""Score `rcpss`-plus-Newton at the remaining division call sites, one statement at a time.

The two ratio statements are converted (`cands4.py`, applied). These are the other eight divisions
in `rcd_demosaic`: step 3's four cardinal estimates and its two V/H estimates, step 4.2's two P/Q
estimates, and step 4.3's two V/H estimates. Each lives in a different loop, so each is scored on
its own - the object vectorises some of these loops and not others, and which ones is exactly what
the score answers.

    python cref/cands5.py            # scored by cref/ab1.py --file
"""

CANDIDATES = [
    # ---- step 3 (rcd.c:248-256)
    ('3 N_Est', '            let n_est = div(s.cfa[indx - W1] * two_lpfi, lpf_plus_eps + s.pq[lpindx - W1]);',
     '            let n_est = div_rcp(s.cfa[indx - W1] * two_lpfi, lpf_plus_eps + s.pq[lpindx - W1]);'),
    ('3 S_Est', '            let s_est = div(s.cfa[indx + W1] * two_lpfi, s.pq[lpindx + W1] + lpf_plus_eps);',
     '            let s_est = div_rcp(s.cfa[indx + W1] * two_lpfi, s.pq[lpindx + W1] + lpf_plus_eps);'),
    ('3 W_Est', '            let w_est = div(s.cfa[indx - 1] * two_lpfi, s.pq[lpindx - 1] + lpf_plus_eps);',
     '            let w_est = div_rcp(s.cfa[indx - 1] * two_lpfi, s.pq[lpindx - 1] + lpf_plus_eps);'),
    ('3 E_Est', '            let e_est = div(s.cfa[indx + 1] * two_lpfi, s.pq[lpindx + 1] + lpf_plus_eps);',
     '            let e_est = div_rcp(s.cfa[indx + 1] * two_lpfi, s.pq[lpindx + 1] + lpf_plus_eps);'),
    ('3 V_Est + H_Est',
     '            let v_est = div(s_grad * n_est + n_grad * s_est, n_grad + s_grad);\n'
     '            let h_est = div(w_grad * e_est + e_grad * w_est, e_grad + w_grad);',
     '            let v_est = div_rcp(s_grad * n_est + n_grad * s_est, n_grad + s_grad);\n'
     '            let h_est = div_rcp(w_grad * e_est + e_grad * w_est, e_grad + w_grad);'),
    # ---- step 4.2 (rcd.c:313-314)
    ('4.2 P_Est + Q_Est',
     '            let p_est = div(nw_grad * se_est + se_grad * nw_est, nw_grad + se_grad);\n'
     '            let q_est = div(ne_grad * sw_est + sw_grad * ne_est, ne_grad + sw_grad);',
     '            let p_est = div_rcp(nw_grad * se_est + se_grad * nw_est, nw_grad + se_grad);\n'
     '            let q_est = div_rcp(ne_grad * sw_est + sw_grad * ne_est, ne_grad + sw_grad);'),
    # ---- step 4.3 (rcd.c:359-360)
    ('4.3 V_Est + H_Est',
     '                let v_est = div(n_grad * s_est + s_grad * n_est, n_grad + s_grad);\n'
     '                let h_est = div(e_grad * w_est + w_grad * e_est, e_grad + w_grad);',
     '                let v_est = div_rcp(n_grad * s_est + s_grad * n_est, n_grad + s_grad);\n'
     '                let h_est = div_rcp(e_grad * w_est + w_grad * e_est, e_grad + w_grad);'),
]
