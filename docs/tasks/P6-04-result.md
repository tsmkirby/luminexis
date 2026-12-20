# P6-04 — headless access violation

**Partial.** Two lifetime defects reproduced and fixed. The original Magick-reported AV remains open.

Release builds offline, CARGO_BUILD_JOBS=6, LX_THREADS=6,
LX_QUIET_CRASH=1. No ProcDump, CDB, WinDbg, GDB or LLDB found on PATH.
A local debugger used Windows debug events to observe first-chance AVs before the process-wide
handler, including descendant processes. The loop checked output and exit status separately.

## Initial controls

* Five full rounds of screenshot, panels and library (serial/default alternating,
  starting serial) passed, 0/15 binary invocations. Each panels invocation runs
  edit, restart and reset in fresh children. No new ignores or filters.
* A local C probe using the staged shim on a dedicated thread completed 60/60
  init/shutdown/FreeLibrary cycles in fresh processes. Adding dtb_load on a D750
  copy and dtb_render at 1100 x 820 passed 100/100. No Slint, swaps or GPU in the probe.
* For faster capture a temporary diagnostic DLL registers a vectored handler,
  records a stack on AV, and returns EXCEPTION_CONTINUE_SEARCH. The in-process dump writer was disabled after the stalls below.

## Proven separate fault — overlapping starts

The three app tests do not require two engines. The screenshot binary also
passed 100 consecutive instrumented runs (50 per threading mode). A separate
integration test, lx-dtbridge/tests/ownership.rs, releases two Engine::start
callers from a barrier with independent directories and keeps both results alive.

Unprotected baseline, ten fresh release processes alternating serial and default
libtest scheduling, **10/10 native failures** (8 x 0xc0000409, 2 x 0xc0000374).
In a separate debug run a first-chance 0xc0000005 read at address zero was
captured in `luminexis/target/p604/av-9988-1.dmp`. Windows StackWalk64 and PE exports:

    libdarktable.dll + 0x39676  dt_init + 0x2f6
    dtbridge.dll     + 0x027c2  dtb_init + 0x222
    ownership.exe    + 0x67b20 (Rust release image, no private symbols)
    ...
    kernel32!BaseThreadInitThunk
    ntdll!RtlUserThreadStart

The faulting instruction reads the first byte of the argument pointer in r12
(movzbl (%r12),%r15d). Both callers can pass the g_inited check, write the same
static args and path buffers, then parse shared argv and initialize the same
darktable global state. The C shim sets g_inited only after dt_init returns.
Two instrumented processes stalled in the in-process dump writer and were
terminated early. The external debugger captured the dump independently.

The engine thread now claims a process-static mutex without blocking before
DLL search setup. Its guard outlives state and Bridge, including shutdown and
FreeLibrary. Concurrent callers receive a specific error and can share the
existing Engine through Clone. A panic poisons ownership. The app test failures
cannot yet be attributed to this race. No GraphicsMagick frame or banner was
observed in the ownership baseline.

## Headless lifetime

A separate, deterministic app regression takes a Weak reference to the
controller, drops Headless and immediately checks the reference. It failed
10/10 before the fix (exit 101, assertion, **not** an AV). Slint keeps a shown
component alive. Its callbacks hold `Rc<Controller>`, which owns Worker. The
offscreen platform holds the window and there is no event loop to close it.
Without hide the worker is still live when the harness goes out of scope.
The original screenshot runs left no darktablerc in config. In contrast, the
native probe that explicitly shuts down writes darktablerc and darktablerc-common.

Both offscreen harnesses now hide the component in Drop. Releasing callbacks
lets the existing worker quit and join path run, including joining detail work
and dropping the Engine. Hybrid also joins a pending GPU preparation thread
on drop. A rejected GPU split can leave that handle unconsumed by ensure_pipe.
No UI window, render fallback, process exception filter or test expectation was
changed. The temporary VEH instrumentation was removed from the bridge.

## Measured results

| Fresh release binary | Before | After |
| --- | --- | --- |
| screenshot | 0 crashes / 165 | 0 / 6 |
| panels (three children per invocation) | 0 / 17 | 0 / 6 |
| library | 0 / 17 | 0 / 6 |
| concurrent_starts_have_one_owner | 10 native failures / 10 | 0 / 100 |
| offscreen_window_releases_its_worker | 10 retained controllers / 10 | 0 / 100 |

The app baseline includes five uninstrumented rounds and 184 runs of saved
pre-fix release binaries with first-chance recording (100 screenshots with
--nocapture, 60 with normal capture, 12 each of panels and library with
normal capture). Both scheduling modes were used in every series. Panel
children use the test's own invocation. No matching banner or app AV stack.
All 18 post-fix invocations used --nocapture and alternated modes. There
were 60 unswap lines (sharpen and exposure for each of 30 engine lifetimes)
versus zero in the initial 15 invocations. Both darktable config files now
exist after screenshot exit. An additional CPU probe exiting with a D750
render loop in flight produced no AV in 60 attempts.

Both targeted regressions passed ten times their respective baseline run
counts. The app crash rate was zero in the baseline, so there is no measured
10x improvement for the reported symptom.

From luminexis, with the environment above, run

~~~powershell
cargo test --offline --release -p lx-dtbridge --test ownership
cargo test --offline --release -p lx-app --test headless_shutdown
cargo test --offline --release -p lx-app -p lx-library --no-fail-fast
~~~

For repeated runs use the executable paths printed by Cargo with --no-run.
Alternate --test-threads=1 and no threading argument, starting a fresh
process each time. The full final run used a separate LX_DATA directory
under target/p604. **74 passed, 0 failed, 10 existing ignores**, including
the new app regression. No test was filtered or edited. The four corpus
SHA-256 values matched before and after. Local logs and diagnostic tools
are under luminexis/target/p604, outside the source changes.

## Open

GraphicsMagick installs a process-wide exception filter. Its banner alone
does not identify a decoder, fault site or thread. Neither proven defect
establishes the cause of the historical app AV. A first-chance stack from
an affected app process is still needed. Keep P6-04 open. No runtime
files, global dump settings or test tolerances were changed.
