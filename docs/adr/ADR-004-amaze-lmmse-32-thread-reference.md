# ADR-004: AMaZE/LMMSE reference = darktable 5.6.2 at 32 OpenMP threads

Status: accepted (owner, 2026-12-22).

## Decision

AMaZE and LMMSE parity is the shipped darktable 5.6.2 multi-threaded result at a
fixed 32 OpenMP threads, with OpenCL disabled. The recorded rule is:

**AMaZE/LMMSE reference = darktable 5.6.2 at 32 OpenMP threads, static schedule.**

darktable's default thread count on the owner's i9-13900K is 32. `amaze.cc` uses
`schedule(static) collapse(2)`. `lmmse.c` uses `schedule(simd:static) collapse(2)`.
Each OpenMP thread allocates its own scratch, zeroes it once, and walks a
contiguous block of the collapsed tile index. On GCC 16.2 / libgomp, default
`simd:static` uses the same remainder split as plain `schedule(static)`.

LUMINEXIS therefore always emulates 32 virtual workers. The real pool width may
change; the output may not. GPU twins use the same per-worker scratch and the
same static partition.

## Why the one-worker reference changed

AMaZE and LMMSE reuse per-thread scratch across tiles. One worker therefore
carries leftover halo values through the whole frame. Thirty-two workers start
each block from zeroed scratch and only carry leftovers inside that block. The
two schedules are both deterministic, and they are not the same image on mosaics
large enough to produce more tiles than one.

The previous one-worker gate kept the CPU serial and the GPU on one scratch
buffer. That blocked the speed work. Matching the 32-thread schedule makes the
native result the same function of the input as darktable's default run, and it
lets independent workers proceed in parallel.
