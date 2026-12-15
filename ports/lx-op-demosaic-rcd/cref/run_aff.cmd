@echo off
rem Run one benchmark under a CPU affinity mask:  run_aff.cmd <hex-mask> <exe> [args...]
rem Used by cref/aff51.py to separate the P-cores from the E-cores on a hybrid CPU.
start "" /affinity %1 /wait /b %2 %3 %4 %5 %6 %7 %8 %9
