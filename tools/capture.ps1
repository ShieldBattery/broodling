# Captures full-state dumps from the real game by playing a replay under brooddump.
#
#   tools\capture.ps1 -Replay <file.rep> -OutDir assets\oracle\<name> [-Frames "1-50,100"]
#       [-Boundaries "init,early,objects"] [-ExitFrame 120] [-Static init] [-SbPlayback]
#       [-Client 64]
#
# -SbPlayback plays the replay as ShieldBattery does (`docs/spec/live-vs-replay.md` 3) rather than
# as the stock client does. The capture's `mode` file records which: `stock` or `sb-playback`.
#
# -Client 64 plays it on the 64-bit client, under brooddump's x86_64 build
# (`target\x86_64-pc-windows-msvc\debug`), and writes an `arch` file holding `64`, which is how the
# oracle tells the capture's client (`captures.rs`). The default, 32, writes no `arch` file: a
# capture without one is 32-bit.
#
# Captures run side by side, up to -MaxParallel games at once across the whole machine; start as
# many as you like and the rest wait their turn. -TimeoutSec counts only the game's own run.
#
# The game runs in the background (no focus, no cursor capture, muted) at -ReplayMultiplier times
# replay speed, 16 by default, with the client's speed setting at Fastest. Under stock playback
# trigger waits count down by that speed (`docs/spec/map-settings.md` 6), so the capture's `speed`
# file records it: the speed setting and the multiplier, which the oracle plays a stock capture's
# replay at. ShieldBattery playback counts them as the game was played at every speed. Dumps land in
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
    [switch]$SbPlayback,
    [ValidateSet(1, 2, 4, 8, 16)][int]$ReplayMultiplier = 16,
    [ValidateSet(32, 64)][int]$Client = 32,
    # Each game takes under a core and about 1.5 GB. Raise it on an idle machine; brooddump has
    # 20 log slots, so 20 games in all is the ceiling.
    [int]$MaxParallel = 8
)
$ErrorActionPreference = "Stop"

$Replay = (Resolve-Path -LiteralPath $Replay).Path
# Resolved here, not as a parameter default: $PSScriptRoot is empty there when run with -File.
if (-not $Brooddump) { $Brooddump = Join-Path (Split-Path -Parent $PSCommandPath) "..\..\brooddump" }
$Brooddump = (Resolve-Path -LiteralPath $Brooddump).Path
$launcherExe = Join-Path $Brooddump $(if ($Client -eq 64) { "target\x86_64-pc-windows-msvc\debug\launcher.exe" } else { "target\debug\launcher.exe" })
if (-not (Test-Path -LiteralPath $launcherExe)) { throw "build brooddump first: $launcherExe is missing" }
New-Item -ItemType Directory -Force $OutDir | Out-Null
$OutDir = (Resolve-Path -LiteralPath $OutDir).Path
$dumpDir = Join-Path $OutDir "dumps"

# A machine-wide cap the owner can set without touching any agent: a number in
# assets\capture-limit lowers $MaxParallel for every capture that starts after it is written.
$limitFile = Join-Path (Split-Path -Parent $PSCommandPath) "..\assets\capture-limit"
if (Test-Path -LiteralPath $limitFile) {
    $limit = 0
    if ([int]::TryParse((Get-Content -LiteralPath $limitFile -TotalCount 1), [ref]$limit) -and $limit -ge 1) {
        $MaxParallel = [Math]::Min($MaxParallel, $limit)
    }
}

# Several captures may run at once, each watching only the game its own launcher started. A
# machine-wide semaphore keeps the number of games running together to $MaxParallel. Its name
# carries the count, so captures started with different counts do not hold each other up.
$slots = New-Object System.Threading.Semaphore($MaxParallel, $MaxParallel, "Global\broodling-capture-slots-$MaxParallel")
[void]$slots.WaitOne()

foreach ($k in @(Get-ChildItem Env: | Where-Object { $_.Name -like "BROODDUMP_*" })) {
    Remove-Item "Env:$($k.Name)"
}
$env:BROODDUMP_BACKGROUND = "1"
$env:BROODDUMP_REPLAY_MULTIPLIER = "$ReplayMultiplier"
$env:BROODDUMP_LOG_LEVEL = "warn"
$env:BROODDUMP_NO_CRASH_DIALOG = "1"
$env:BROODDUMP_FULL_DUMP_DIR = $dumpDir
$env:BROODDUMP_FULL_DUMP_BOUNDARIES = $Boundaries
$env:BROODDUMP_FULL_DUMP_STATIC = $Static
if ($Frames) { $env:BROODDUMP_FULL_DUMP_FRAMES = $Frames }
if ($SbPlayback) { $env:BROODDUMP_SB_PLAYBACK = "1" }
# The playback mode the dumps are of, read by the oracle tests.
Set-Content -LiteralPath (Join-Path $OutDir "mode") -Value $(if ($SbPlayback) { "sb-playback" } else { "stock" }) -Encoding ascii
# The replay speed the dumps are of: the client's speed setting (6, Fastest) and the multiplier.
Set-Content -LiteralPath (Join-Path $OutDir "speed") -Value "6 $ReplayMultiplier" -Encoding ascii
# The client the dumps are of: a 64-bit capture says so; a folder without the file is 32-bit.
if ($Client -eq 64) { Set-Content -LiteralPath (Join-Path $OutDir "arch") -Value "64" -Encoding ascii }

$t0 = Get-Date
try {
    $launcher = Start-Process -FilePath $launcherExe `
        -ArgumentList @("--replay", "`"$Replay`"", "--exit-frame", "$ExitFrame") `
        -WorkingDirectory $Brooddump -PassThru -NoNewWindow `
        -RedirectStandardOutput (Join-Path $OutDir "launcher.out") `
        -RedirectStandardError (Join-Path $OutDir "launcher.err")
    # The game is the launcher's child, and stays recorded as such after the launcher exits.
    $mine = "Name='StarCraft.exe' AND ParentProcessId=$($launcher.Id)"
    while ($true) {
        Start-Sleep -Milliseconds 500
        $elapsed = ((Get-Date) - $t0).TotalSeconds
        $scr = @(Get-CimInstance Win32_Process -Filter $mine -ErrorAction SilentlyContinue)
        if ($launcher.HasExited -and $scr.Count -eq 0 -and $elapsed -gt 5) { break }
        if ($elapsed -gt $TimeoutSec) {
            $scr | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
            if (-not $launcher.HasExited) { $launcher | Stop-Process -Force -ErrorAction SilentlyContinue }
            throw "timed out after $TimeoutSec s"
        }
    }
} finally {
    [void]$slots.Release()
}

# Keep the replay beside its dumps, unless it was played from there already.
if ((Split-Path -Parent $Replay) -ne $OutDir) { Copy-Item -LiteralPath $Replay -Destination $OutDir -Force }
$count = @(Get-ChildItem -LiteralPath $dumpDir -Filter "*.bin" -ErrorAction SilentlyContinue).Count
"captured $count dump files into $dumpDir in $([int]((Get-Date) - $t0).TotalSeconds)s"
