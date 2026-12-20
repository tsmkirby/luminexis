# Dot-source before launching an agent or build:
#
#   . C:\Dev\LUMINEXIS\tools\agent\quiet-run.ps1
#   codex exec ...
#
# Suppresses Windows crash dialogs for this PowerShell process. The error mode is inherited by
# every process it starts (codex, cargo, rustc, tests), so a crash fails quietly instead of
# opening "memory could not be read/written" popups. Also caps build/test parallelism for
# machine stability (docs/MIGRATION.md).

if (-not ("LxQuiet.Native" -as [type])) {
    Add-Type -Namespace LxQuiet -Name Native -MemberDefinition @'
[DllImport("kernel32.dll")] public static extern uint SetErrorMode(uint mode);
[DllImport("kernel32.dll")] public static extern int WerSetFlags(uint flags);
'@
}
# SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX
$lxOldMode = [LxQuiet.Native]::SetErrorMode(0)
[void][LxQuiet.Native]::SetErrorMode($lxOldMode -bor 0x0001 -bor 0x0002 -bor 0x8000)
[void][LxQuiet.Native]::WerSetFlags(0x20)   # WER_FAULT_REPORTING_NO_UI

$env:LX_QUIET_CRASH = "1"
if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = "16" }
if (-not $env:LX_THREADS) { $env:LX_THREADS = "16" }
