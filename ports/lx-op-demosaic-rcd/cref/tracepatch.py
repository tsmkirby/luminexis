"""Insert intermediate dumps into a copy of darktable's `rcd.c`, for stage-by-stage parity.

`rcd_demosaic` keeps six tile planes; the port reproduces the algorithm but not (yet) the
shipped build's arithmetic. Comparing the plates rather than the output says *which statement*
first diverges, which is the only way to transcribe ~44 reassociated expressions in order.

    python cref/tracepatch.py <in.c> <out.c>

The copy is included by `cref/harness_trace.c`, which sets `prefix` from `RCD_TRACE` and
`tv`/`th` from `RCD_TILE` so exactly one tile is dumped.
"""

import sys

ANCHORS = [
    ('vh', '        // STEP 2: Calculate the low pass filter',
     '        rcd_trace_tile(tile_vertical, tile_horizontal, "vh", VH_Dir, DT_RCD_TILESIZE * DT_RCD_TILESIZE);'),
    # NOTE: do not instrument `rcd.c:205`'s loop. A call in that body removes the SLP
    # vectorisation that its lane-keyed lowering is a property of, so the instrumented build's
    # `bufferH` is uniformly `hp7` and measures nothing (`cref/probe/hsolve.py`). The lane map is
    # decided by score instead (`cref/probe/hmap2.py`).
    ('lpf', '        // STEP 3: Populate the green channel at blue and red CFA positions',
     '        rcd_trace_tile(tile_vertical, tile_horizontal, "lpf", lpf, DT_RCD_TILESIZE * DT_RCD_TILESIZE / 2);'),
    ('g', '        // STEP 4: Populate the red and blue channels',
     '        rcd_trace_tile(tile_vertical, tile_horizontal, "g", rgb[1], DT_RCD_TILESIZE * DT_RCD_TILESIZE);'),
    ('pq0', '        // Step 4.1: Obtain the P/Q diagonals directional discrimination strength',
     '        rcd_trace_tile(tile_vertical, tile_horizontal, "pcd", P_CDiff_Hpf, DT_RCD_TILESIZE * DT_RCD_TILESIZE / 2);\n'
     '        rcd_trace_tile(tile_vertical, tile_horizontal, "qcd", Q_CDiff_Hpf, DT_RCD_TILESIZE * DT_RCD_TILESIZE / 2);'),
    ('pq1', '        // Step 4.2: Populate the red and blue channels at blue and red CFA positions',
     '        rcd_trace_tile(tile_vertical, tile_horizontal, "pq", PQ_Dir, DT_RCD_TILESIZE * DT_RCD_TILESIZE / 2);'),
    ('rb_rb', '        // Step 4.3: Populate the red and blue channels at green CFA positions',
     '        rcd_trace_tile(tile_vertical, tile_horizontal, "r0a", rgb[0], DT_RCD_TILESIZE * DT_RCD_TILESIZE);\n'
     '        rcd_trace_tile(tile_vertical, tile_horizontal, "r2a", rgb[2], DT_RCD_TILESIZE * DT_RCD_TILESIZE);'),
    ('rgb', '        // For the outermost tiles in all directions we can use a smaller border margin',
     '        rcd_trace_tile(tile_vertical, tile_horizontal, "r0", rgb[0], DT_RCD_TILESIZE * DT_RCD_TILESIZE);\n'
     '        rcd_trace_tile(tile_vertical, tile_horizontal, "r1", rgb[1], DT_RCD_TILESIZE * DT_RCD_TILESIZE);\n'
     '        rcd_trace_tile(tile_vertical, tile_horizontal, "r2", rgb[2], DT_RCD_TILESIZE * DT_RCD_TILESIZE);\n'
     '        rcd_trace_tile(tile_vertical, tile_horizontal, "cfa", cfa, DT_RCD_TILESIZE * DT_RCD_TILESIZE);'),
]


def main():
    src, dst = sys.argv[1], sys.argv[2]
    text = open(src, 'rb').read().decode('utf-8')
    crlf = '\r\n' in text
    text = text.replace('\r\n', '\n')
    for name, anchor, insert in ANCHORS:
        if text.count(anchor) != 1:
            raise SystemExit('anchor for %s appears %d times' % (name, text.count(anchor)))
        text = text.replace(anchor, insert + '\n' + anchor, 1)
    if crlf:
        text = text.replace('\n', '\r\n')
    open(dst, 'wb').write(text.encode('utf-8'))
    print('wrote', dst)


main()
