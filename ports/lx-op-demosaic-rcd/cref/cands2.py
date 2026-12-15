"""`H_Stat` is lane-dependent: its SLP epilogue groups the three terms differently.

`cref/probe/forest.py --raw --bb 127` is step 1.2's four-wide vector body:

```text
vect__857 = h[+0B]   vect__859 = h[+4B]   _860 = _859 + _857      h1 + h0
vect__862 = h[+8B]                        _863 = _862 + _860      h2 + (h1 + h0)
vect_H_Stat = MAX_EXPR <_863, epssq>
```

and `--bb 131` is the two-wide epilogue that follows it:

```text
vect__1926 = h[+0B]  vect__1924 = h[+4B]  vect__1921 = h[+8B]
_914  = _1921 + _1924                                                h2 + h1
_1920 = _914  + _1926                                                (h2 + h1) + h0
vect_H_Stat = MAX_EXPR <_1920, epssq>
```

Three-term addition is not associative, so those are two different expressions. The scalar tail
(`--bb 133`) is right-nested again, like the body, so only the epilogue's columns differ, and the
port writes the body's shape for every column.

`V_Stat` has no such split: `bb 127` and `bb 131` both compute `V2 + (V1 + V0)`.

This scores the correction. The epilogue's width is a parameter because the dump's trip counts
(`bb 130`: `_1854 = tileCols - _1896`, `if (_1854 == 9)`) do not reduce to a constant without
knowing the vectorised iteration count.
"""

CUR = """            let h_stat = EPSSQ.max(buffer_h[col - 2] + (buffer_h[col - 3] + buffer_h[col - 4]));"""

LEFT = """            let h_stat = if col >= tile_cols.saturating_sub(4 + %d) {
                EPSSQ.max((buffer_h[col - 2] + buffer_h[col - 3]) + buffer_h[col - 4])
            } else {
                EPSSQ.max(buffer_h[col - 2] + (buffer_h[col - 3] + buffer_h[col - 4]))
            };"""

CANDIDATES = [('1.2 H_Stat left-nested, last %d columns' % w, CUR, LEFT % w)
              for w in (2, 4, 6, 8, 12, 16)]
