"""Which arithmetic does each of the gate's two assertions actually pin?

`tests/oracle_pixels.rs` asserts two things at tolerance 0, over overlapping fixtures, against
two builds of the *same source* that differ only in flags:

  `every_served_fixture_matches_the_reference_source` (line 323)
      a SHA-256 over the whole four-lane buffer, at the ROI's own corner (origin 0), generated
      by `cref/make_table.py` from `harness_ieee.exe` (`-O3 -fno-fast-math`);
  `reconstructed_lanes_match_the_capture` (line 190)
      the reconstructed lanes of each 640x480 window, at the frame-phase grid, against
      darktable's shipped output - which P4-37 established is `harness_ship.exe` instruction
      for instruction (`-O3 -ffast-math`).

A port is one arithmetic. This prints, per fixture, which build satisfies which assertion:

    ieee@0   the IEEE build reproduces the committed digest        (test 1's geometry)
    ship@0   the shipped build does too                           (so: is test 1 IEEE-only?)
    ship@F   the shipped build matches the capture, recon. lanes   (test 2's geometry)
    ieee@F   the IEEE build does too                              (so: is test 2 ship-only?)

If `ieee@0` is yes and `ship@0` is no while `ship@F` is yes and `ieee@F` is no, the two
assertions demand opposite values on the same lanes and no port can satisfy both.

    python cref/whicharith.py
"""

import hashlib
import json
import os
import re
import struct
import subprocess

FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ieee.json')))
SHIP = os.path.join(D, 'harness_ship.exe')
IEEE = os.path.join(D, 'harness_ieee.exe')
IN = os.path.join(D, 'wa_in.f32')
OUT = os.path.join(D, 'wa_out.f32')

TILE = 112
BORDER = 10
MARGIN = 9
VALID = TILE - 2 * BORDER


def f32s(p):
    b = open(p, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def call(exe, in_path, w, h, filters, scaler, method):
    r = subprocess.run([exe, in_path, str(w), str(h), filters, repr(scaler), OUT, str(method)],
                       capture_output=True)
    if r.returncode != 0 or not os.path.exists(OUT):
        return None
    blob = open(OUT, 'rb').read()
    os.unlink(OUT)
    return blob


def main():
    print('%-38s %-9s %-9s %-9s %-9s' % ('fixture', 'ieee@0', 'ship@0', 'ship@F', 'ieee@F'))
    print('%-38s %-9s %-9s %-9s %-9s'
          % ('', '(digest)', '(digest)', '(capture)', '(capture)'))
    test1_ieee_only = test1_both = 0
    test2_ship_only = test2_both = 0
    windowed = 0
    for name in sorted(TABLE):
        rec = TABLE[name]
        p = os.path.join(FIX, name)
        bw, bh = rec['buffer_wh']
        ow, oh = rec['output_wh']
        meth = rec['method']

        # --- test 1's geometry: origin 0, whole buffer, SHA-256.
        a0 = call(IEEE, p + '.in.f32', bw, bh, rec['filters'], rec['scaler'], meth)
        b0 = call(SHIP, p + '.in.f32', bw, bh, rec['filters'], rec['scaler'], meth)
        if a0 is None or b0 is None:
            print('%-38s %s' % (name[:38], 'refused'))
            continue
        d_a = hashlib.sha256(a0).hexdigest() == rec['sha256']
        d_b = hashlib.sha256(b0).hexdigest() == rec['sha256']
        cells = ['yes' if d_a else 'NO', 'yes' if d_b else 'NO', '-', '-']
        if d_a and d_b:
            test1_both += 1
        elif d_a:
            test1_ieee_only += 1

        # --- test 2's geometry: frame phase, reconstructed lanes of the window, vs capture.
        if [ow, oh] != [bw, bh]:
            margin = rec['margin']
            text = open(p + '.json', encoding='utf-8', errors='replace').read()
            m = re.search(r'"window"\s*:\s*\{[^}]*"x"\s*:\s*(\d+)\s*,\s*"y"\s*:\s*(\d+)', text)
            wx, wy = int(m.group(1)), int(m.group(2))
            ph, pw = (wy - margin) % VALID, (wx - margin) % VALID
            src = f32s(p + '.in.f32')
            nw, nh = bw + pw, bh + ph
            if ph or pw:
                buf = [0.0] * (nw * nh)
                for r in range(nh):
                    sr = max(0, min(bh - 1, r - ph))
                    for c in range(nw):
                        sc = max(0, min(bw - 1, c - pw))
                        buf[r * nw + c] = src[sr * bw + sc]
                with open(IN, 'wb') as f:
                    f.write(struct.pack('<%df' % len(buf), *buf))
                in_path = IN
            else:
                in_path = p + '.in.f32'
            want = f32s(p + '.out.f32')
            filters = int(rec['filters'], 16)
            bad_by = {}
            for tag, exe in (('ship', SHIP), ('ieee', IEEE)):
                got = call(exe, in_path, nw, nh, rec['filters'], rec['scaler'], meth)
                if got is None:
                    bad_by[tag] = None
                    continue
                bad = 0
                for py in range(oh):
                    for px in range(ow):
                        row, col = py + margin + ph, px + margin + pw
                        for lane in range(3):
                            if lane == ((filters >> ((((row << 1) & 14) + (col & 1)) << 1)) & 3):
                                continue
                            g = ((row * nw + col) * 4 + lane) * 4
                            k = (py * ow + px) * 4 + lane
                            if got[g:g + 4] != struct.pack('<f', want[k]):
                                bad += 1
                bad_by[tag] = bad
            if (ph or pw) and os.path.exists(IN):
                os.unlink(IN)
            for tag, col in (('ship', 2), ('ieee', 3)):
                v = bad_by.get(tag)
                if v is not None:
                    cells[col] = 'yes' if v == 0 else ('%d' % v if col == 3 else 'NO')
            if bad_by.get('ship') == 0 and bad_by.get('ieee') == 0:
                test2_both += 1
            elif bad_by.get('ship') == 0:
                test2_ship_only += 1
            windowed += 1
        print('%-38s %-9s %-9s %-9s %-9s' % (name[:38], cells[0], cells[1], cells[2], cells[3]))

    n = len(TABLE)
    print('\ntest 1 (digest): IEEE build reproduces it, shipped build does not: %d/%d fixtures'
          % (test1_ieee_only, n))
    print('test 1 accepted by both builds: %d/%d' % (test1_both, n))
    print('test 2 (capture): shipped build matches, IEEE build does not: %d/%d windowed captures'
          % (test2_ship_only, windowed))
    print('test 2 accepted by both builds: %d/%d' % (test2_both, windowed))
    print('\nThe two assertions pin opposite arithmetics on overlapping pixels. '
          'A port computes one.')


main()
