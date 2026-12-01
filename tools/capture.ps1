# Captures full-state dumps from the real game by playing a replay under brooddump.
#
#   tools\capture.ps1 -Replay <file.rep> -OutDir assets\oracle\<name> [-Frames "1-50,100"]
#       [-Boundaries "init,early,objects"] [-ExitFrame 120] [-Static init] [-SbPlayback]
#
# -SbPlayback plays the replay as ShieldBattery does (`docs/spec/live-vs-replay.md` 3) rather than
# as the stock client does. The capture's `mode` file records which: `stock` or `sb-playback`.
#
# The game runs in the background (no focus, no cursor capture, muted) at 16x replay speed. Dumps land in
# <OutDir>\dumps; see brooddump's full_dump config for the meaning of the options. Nothing from
# brooddump is copied here: this only launches it.
param(
    [Parameter(Mandatory = $true)][string]$Replay,
    [Parameter(Mandatory = $true)][string]$OutDir,
    [string]$Frames = "",
    [string]$Boundaries = "init,early",
    [int]$ExitFrame = 10,
    [string]$Static = "init",
    [string]$Brooddump = "",
    [int]$TimeoutSec = 600,
    [switch]$SbPlayback
)
$ErrorActionPreference = "Stop"

$Replay = (Resolve-Path -LiteralPath $Replay).Path
# Resolved here, not as a parameter default: $PSScriptRoot is empty there when run with -File.
if (-not $Brooddump) { $Brooddump = Join-Path (Split-Path -Parent $PSCommandPath) "..\..\brooddump" }
$Brooddump = (Resolve-Path -LiteralPath $Brooddump).Path
$launcherExe = Join-Path $Brooddump "target\debug\launcher.exe"
if (-not (Test-Path -LiteralPath $launcherExe)) { throw "build brooddump first: $launcherExe is missing" }
New-Item -ItemType Directory -Force $OutDir | Out-Null
$OutDir = (Resolve-Path -LiteralPath $OutDir).Path
$dumpDir = Join-Path $OutDir "dumps"

# One capture at a time on this machine: the wait below takes every new StarCraft process for
# its own, so two captures running together would wait on, or time out and kill, each other's.
$lock = New-Object System.Threading.Mutex($false, "Global\broodling-capture")
try { [void]$lock.WaitOne() } catch {
    # A capture that died holding the lock leaves it abandoned, which still grants it here.
    if ($_.Exception.GetBaseException() -isnot [System.Threading.AbandonedMutexException]) { throw }
}

$before = @(Get-Process StarCraft -ErrorAction SilentlyContinue | ForEach-Object Id)

foreach ($k in @(Get-ChildItem Env: | Where-Object { $_.Name -like "BROODDUMP_*" })) {
    Remove-Item "Env:$($k.Name)"
}
$env:BROODDUMP_BACKGROUND = "1"
$env:BROODDUMP_REPLAY_MULTIPLIER = "16"
$env:BROODDUMP_LOG_LEVEL = "warn"
$env:BROODDUMP_NO_CRASH_DIALOG = "1"
$env:BROODDUMP_FULL_DUMP_DIR = $dumpDir
$env:BROODDUMP_FULL_DUMP_BOUNDARIES = $Boundaries
$env:BROODDUMP_FULL_DUMP_STATIC = $Static
if ($Frames) { $env:BROODDUMP_FULL_DUMP_FRAMES = $Frames }
if ($SbPlayback) { $env:BROODDUMP_SB_PLAYBACK = "1" }
# The playback mode the dumps are of, read by the oracle tests.
Set-Content -LiteralPath (Join-Path $OutDir "mode") -Value $(if ($SbPlayback) { "sb-playback" } else { "stock" }) -Encoding ascii

$launcher = Start-Process -FilePath $launcherExe `
    -ArgumentList @("--replay", "`"$Replay`"", "--exit-frame", "$ExitFrame") `
    -WorkingDirectory $Brooddump -PassThru -NoNewWindow `
    -RedirectStandardOutput (Join-Path $OutDir "launcher.out") `
    -RedirectStandardError (Join-Path $OutDir "launcher.err")

$t0 = Get-Date
while ($true) {
    Start-Sleep -Milliseconds 500
    $elapsed = ((Get-Date) - $t0).TotalSeconds
    $scr = @(Get-Process StarCraft -ErrorAction SilentlyContinue | Where-Object { $before -notcontains $_.Id })
    if ($launcher.HasExited -and $scr.Count -eq 0 -and $elapsed -gt 5) { break }
    if ($elapsed -gt $TimeoutSec) {
        $scr | Stop-Process -Force -ErrorAction SilentlyContinue
        if (-not $launcher.HasExited) { $launcher | Stop-Process -Force -ErrorAction SilentlyContinue }
        $lock.ReleaseMutex()
        throw "timed out after $TimeoutSec s"
    }
}
$lock.ReleaseMutex()

# Keep the replay beside its dumps, unless it was played from there already.
if ((Split-Path -Parent $Replay) -ne $OutDir) { Copy-Item -LiteralPath $Replay -Destination $OutDir -Force }
$count = @(Get-ChildItem -LiteralPath $dumpDir -Filter "*.bin" -ErrorAction SilentlyContinue).Count
"captured $count dump files into $dumpDir in $([int]((Get-Date) - $t0).TotalSeconds)s"
