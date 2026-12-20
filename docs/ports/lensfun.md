# Lensfun 0.3.4

The Rust port lives in [ports/lx-lensfun](../../ports/lx-lensfun). It uses Lensfun v0.3.4 with the three patches from MSYS2 UCRT64 package 0.3.4-8 as the source baseline. Ported code keeps upstream attribution and the LGPL-3.0 license. Database inputs are licensed under CC BY-SA 3.0 and are read in place.

## Rust API

`Database` owns mount, camera and lens records. `DatabaseSources` specifies the installed, system update and user database paths. Lookups return borrowed objects and scores, so searches can share the database without overwriting scores from another call. `LocalizedString` accepts an explicit language and uses the same English fallback. The generated Unicode tables preserve the case folding, lowercasing and whitespace classification of the GLib shipped with the oracle.

`Lens` owns its six calibration collections and exposes add, replace, remove and interpolate operations. Model and projection enums expose the original description and parameter metadata. Rust ownership supplies the equivalent of the C allocation, copy and destruction functions.

`Modifier` accepts the original correction flags and has registration methods for built-in and custom callbacks. Applications can use geometry output, RGB subpixel output, combined geometry and subpixel output, or a typed mutable color buffer. The color row stride is in elements of the selected pixel format. Row processing is sequential, and concurrent callers can share a configured modifier with separate output buffers.

## Oracle and dispatch

The C++ executables link against the installed 0.3.4 header and import library. The runner checks the SHA-256 of the darktable 5.6.2 oracle, `B37CCC155B402647E7B4E2D30AC993F82EE482354321976A1B2C0E45939C4699`, and the Rust tests verify the DLL path reported by each executable.

Lensfun reported CPU feature flags `0x5c7` on this host. The comparison exercises SSE for forward poly3 and forward or reverse PTLens on aligned coordinate rows. It also exercises scalar processing for unaligned coordinate rows and tails. Forward PA vignetting removal uses SSE arithmetic for aligned F32 rows with four components and SSE2 arithmetic for the corresponding U16 rows. The Rust port matches the DLL's approximate reciprocal in the U16 and PTLens paths. Scalar color operations cover U8, U32, F64, reverse operation, and other row layouts. The tests compare raw output bits and integers, including the alpha component behavior of the four-component fast paths.

## Verification and timings

Run the full suite from the worktree root. The specified database is the readable interim dataset on this host. Pass an accessible copy of the darktable database to exercise the 56-file gate.

```powershell
& ports/lx-lensfun/oracle/run.ps1 -Database C:/msys64/ucrt64/share/lensfun/version_1 -Timings
```

The timing test uses an aligned 1920 x 1080 buffer, forward PTLens and poly3 TCA for coordinates, and forward F32 RGBA vignetting removal for color. Row numbers average 2,000 calls of one 1,920-pixel row. Frame numbers average 20 calls. Allocation, setup and warm-up are outside the timed intervals.

- Geometry averaged 6.57 microseconds per row and 7.21 ms per frame in the DLL. Rust averaged 6.41 microseconds and 7.34 ms.
- Subpixel averaged 22.04 microseconds per row and 23.54 ms per frame in the DLL. Rust averaged 11.42 microseconds and 12.91 ms.
- Combined geometry and subpixel averaged 24.04 microseconds per row and 27.34 ms per frame in the DLL. Rust averaged 12.95 microseconds and 14.89 ms.
- F32 RGBA color averaged 4.87 microseconds per row and 4.15 ms per frame in the DLL. Rust averaged 2.26 microseconds and 3.02 ms.

See [P4-83-result.md](../tasks/P4-83-result.md) for verification counts and the outstanding database and parser checks.
