"""Is the ratio's division the `rcpps`-plus-Newton sequence the object actually contains?

`objdump` on the shipped translation unit shows the vectorised bodies dividing as

```text
181a4  rcpps xmm2,xmm0        r = estimate(1/d)
181a7  mulps xmm0,xmm2        d*r
181ad  addps xmm3,xmm2        t = 2r
181b0  mulps xmm0,xmm2        d*r*r
181b6  subps xmm2,xmm3        2r - d*r*r        <- r*(2 - d*r), one Newton step
      (then mulps by the numerator)
```

`cref/probe/vhdiv2.py` measured this on `VH_Dir` from the shipped build's own `cfa` and shipped
`vh`: division differs on 318 of 10,816 lanes, `rcpps` + one Newton step on 146, and two steps on
89. Nothing else moved that number at all (`cref/probe/vhsearch.py`), so it is the best remaining
lead and it is a *transcription of the emitted instruction sequence*, which is what P4-43 is.

`rcpps`'s estimate is x86's 12-significant-bit reciprocal, which is modelled here by truncating
the exact reciprocal to 12 mantissa bits - the hardware's own table is exact for those 12 bits.

    python cref/cands3.py            # scored by cref/ab1.py --file
"""

# The candidate body replaces the source's `a / b` in `div` with the emitted sequence. It is
# applied to every call site at once, because the shipped object vectorises all four.
DIV_NEW = """pub(crate) fn div(a: f32, b: f32) -> f32 {
    // The emitted sequence: `rcpps`, then one Newton-Raphson refinement.
    let r = {
        let exact = 1.0f32 / b;
        f32::from_bits(f32::to_bits(exact) & 0xffff_f000)
    };
    let r = r * (2.0 - b * r);
    a * r
}"""

DIV_OLD = """pub(crate) fn div(a: f32, b: f32) -> f32 {
    #[cfg(feature = "recip")]
    {
        a * (1.0f32 / b)
    }
    #[cfg(not(feature = "recip"))]
    {
        a / b
    }
}"""

DIV_OLD2 = """pub(crate) fn div(a: f32, b: f32) -> f32 {
    #[cfg(feature = "recip")]
    {
        a * (1.0f32 / b)
    }
    #[cfg(not(feature = "recip"))]
    {
        a / b
    }
}
"""

CANDIDATES = [
    ('div = rcpps + 1 Newton step everywhere', DIV_OLD, DIV_NEW),
]
