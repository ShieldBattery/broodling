# Audits a replay corpus against the real game: every replay the soak starts is captured sparsely
# under brooddump (tools\capture.ps1) and compared state for state by the oracle's `audit` command.
#
#   tools\audit.ps1 [-Corpus <dir>] [-Root <dir>] [-Workers 8] [-MaxParallel 8] [-Limit <n>]
#       [-Only "12,345"] [-KeepLimitGB 30] [-Relist] [-RetryCapfail]
#
# Build first: `cargo build --release -p broodling-oracle --bin audit` and
# `cargo build --profile soak -p broodling-cli --bin broodling`. Both are copied into
# <Root>\bin at the start of a run, so building again while it runs is safe.
#
# A replay is named by its soak index (`broodling corpus`, the soak's sorted listing), never by
# its file. Each is captured with `init,early,objects` at frames 500 to 30000 every 500, every
# 1000 after that, and the last frame (the replay's frame count less one), in its loader-default
# playback mode (`-SbPlayback` for a replay with `Sbat`). The exit frame is the frame count plus
# one: brooddump's frame count includes the two early steps, so it ends the game right after the
# last dump (a finished replay otherwise waits two minutes for the watchdog). A capture short of
# any expected dump (the watchdog can end a game early with exit code 0) is taken again once,
# then recorded as `capfail`; so is one whose dumps do not decode. A replay that matches to its end has its capture deleted; any other
# outcome keeps it in <Root>\c<index>. The run stops starting captures once the kept ones pass
# -KeepLimitGB.
#
# Results: <Root>\results.tsv, one line per replay by index, appended as each finishes. A run
# skips every index already in it, every index docs\audit.md names (`#<n>`) and every index of
# a driver capture under assets\oracle (`audit-<n>`, `audit<n>-...`), so it resumes where it
# stopped. Replays are taken in a fixed shuffled order so that a partial run is a fair sample.
# -Only audits the listed indices (skipping still applies), -Limit stops after that many, and
# -RetryCapfail drops the `capfail` lines first so those replays are taken again.
#
# Worker mode, used by the run itself: -Index <n> audits one replay into <Root>\res\<n>.tsv.
param(
    [string]$Corpus = (Join-Path ([Environment]::GetFolderPath("MyDocuments")) "StarCraft\Maps\Replays"),
    [string]$Root = "",
    [int]$Workers = 8,
    [int]$MaxParallel = 8,
    [int]$Limit = 0,
    [string]$Only = "",
    [double]$KeepLimitGB = 30,
    [switch]$Relist,
    [switch]$RetryCapfail,
    [int]$Index = -1,
    [string]$Engine = ""
)
$ErrorActionPreference = "Stop"
$repo = (Resolve-Path (Join-Path (Split-Path -Parent $PSCommandPath) "..")).Path
if (-not $Root) { $Root = Join-Path $repo "assets\oracle\corpus-audit" }
New-Item -ItemType Directory -Force $Root | Out-Null
$Root = (Resolve-Path -LiteralPath $Root).Path
$bin = Join-Path $Root "bin"
$listFile = Join-Path $Root "list.tsv"
$resultsFile = Join-Path $Root "results.tsv"
$resDir = Join-Path $Root "res"
$logDir = Join-Path $Root "logs"
$columns = "index`tmode`tformat`tbuild`tframes`toutcome`tmatched_through`tfirst_diff`tclasses`tinexact_frame`tdumps`tdiffering`tlast_equal`tattempts`tseconds`tengine"

function Read-Listing {
    $rows = @{}
    foreach ($line in [System.IO.File]::ReadAllLines($listFile)) {
        $f = $line.Split("`t")
        if ($f.Count -lt 7) { continue }
        $rows[[int]$f[0]] = [pscustomobject]@{
            Index = [int]$f[0]; Status = $f[1]; Mode = $f[2]; Format = $f[3]
            Build = [int]$f[4]; Frames = [int]$f[5]; Path = $f[6]
        }
    }
    $rows
}

# The dump frames of a replay of $frames frames: every 500 to 30000, every 1000 after, the last.
function Get-DumpFrames([int]$frames) {
    $last = $frames - 1
    $out = New-Object System.Collections.Generic.List[int]
    for ($f = 500; $f -le [Math]::Min($last, 30000); $f += 500) { $out.Add($f) }
    for ($f = 31000; $f -le $last; $f += 1000) { $out.Add($f) }
    if ($last -ge 1 -and -not $out.Contains($last)) { $out.Add($last) }
    , $out
}

# The expected dumps missing from a capture: init, the two early steps and each frame's objects.
function Get-Missing([string]$dumps, $frames) {
    $have = @{}
    foreach ($f in @(Get-ChildItem -LiteralPath $dumps -Filter "state-*.csv" -ErrorAction SilentlyContinue)) {
        $stem = $f.BaseName
        if (Test-Path -LiteralPath (Join-Path $dumps "$stem.bin")) {
            if ($stem -match '^state-f(\d+)-s(\d+)-b\d-(\w+)$') { $have["$([int]$Matches[2])/$($Matches[3])"] = $true }
        }
    }
    $missing = 0
    foreach ($k in @("0/init", "1/objects", "2/objects")) { if (-not $have[$k]) { $missing++ } }
    foreach ($f in $frames) { if (-not $have["$($f + 2)/objects"]) { $missing++ } }
    $missing
}

if ($Index -ge 0) {
    # Worker: one replay, captured, checked, compared and recorded.
    $row = (Read-Listing)[$Index]
    $dir = Join-Path $Root "c$Index"
    $dumps = Join-Path $dir "dumps"
    $log = Join-Path $logDir "$Index.txt"
    $frames = Get-DumpFrames $row.Frames
    $capArgs = @{
        Replay = (Join-Path $dir "audit.rep"); OutDir = $dir
        Boundaries = "init,early,objects"; ExitFrame = [Math]::Max($row.Frames + 1, 2)
        TimeoutSec = 600 + [int]($row.Frames / 100); MaxParallel = $MaxParallel
    }
    if ($frames.Count -gt 0) { $capArgs.Frames = ($frames -join ",") }
    if ($row.Mode -eq "sb") { $capArgs.SbPlayback = $true }
    $t0 = Get-Date
    $outcome = "capfail"; $fields = @{}
    $attempt = 0
    while ($attempt -lt 2) {
        $attempt++
        if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force }
        New-Item -ItemType Directory -Force $dir | Out-Null
        Copy-Item -LiteralPath $row.Path -Destination (Join-Path $dir "audit.rep")
        try { & (Join-Path $repo "tools\capture.ps1") @capArgs } catch { "capture attempt ${attempt}: $_" }
        $missing = Get-Missing $dumps $frames
        if ($missing -gt 0) { "capture attempt ${attempt}: $missing dumps missing"; $outcome = "capfail"; continue }
        # Stderr (a panic's message) is kept in the log; under "Stop" it would throw here.
        $ErrorActionPreference = "Continue"
        $text = & (Join-Path $bin "audit.exe") $dir 2>&1 | ForEach-Object { "$_" }
        $code = $LASTEXITCODE
        $ErrorActionPreference = "Stop"
        Set-Content -LiteralPath $log -Value $text -Encoding utf8
        $result = @($text | Where-Object { $_ -like "result *" }) | Select-Object -Last 1
        if (-not $result) { $outcome = "panic"; break }
        $parts = $result.Split(" ")
        $outcome = $parts[1]
        foreach ($p in @($parts | Select-Object -Skip 2)) {
            $kv = $p.Split("=", 2)
            if ($kv.Count -eq 2) { $fields[$kv[0]] = $kv[1] }
        }
        # A dump the game was cut off writing does not decode: take it again once.
        if ($outcome -eq "error" -and $attempt -lt 2) { "audit error, code $code"; continue }
        break
    }
    if ($outcome -eq "matched") {
        Remove-Item -LiteralPath $dir -Recurse -Force
    } elseif ($outcome -eq "capfail") {
        Remove-Item -LiteralPath $dumps -Recurse -Force -ErrorAction SilentlyContinue
    }
    $get = { param($k) if ($fields.ContainsKey($k)) { $fields[$k] } else { "-" } }
    $line = @(
        $Index, $row.Mode, $row.Format, $row.Build, $row.Frames, $outcome,
        (& $get "matched_through"), (& $get "first_diff"), (& $get "classes"), (& $get "inexact_frame"),
        (& $get "dumps"), (& $get "differing"), (& $get "last_equal"),
        $attempt, [int]((Get-Date) - $t0).TotalSeconds, $Engine
    ) -join "`t"
    New-Item -ItemType Directory -Force $resDir | Out-Null
    Set-Content -LiteralPath (Join-Path $resDir "$Index.tsv") -Value $line -Encoding ascii
    exit 0
}

# The run.
foreach ($exe in @(@("target\release\audit.exe", "audit.exe"), @("target\soak\broodling.exe", "broodling.exe"))) {
    $src = Join-Path $repo $exe[0]
    if (-not (Test-Path -LiteralPath $src)) { throw "build first: $src is missing" }
    New-Item -ItemType Directory -Force $bin | Out-Null
    Copy-Item -LiteralPath $src -Destination (Join-Path $bin $exe[1]) -Force
}
if ($Relist -or -not (Test-Path -LiteralPath $listFile)) {
    # Through cmd, so the paths keep their bytes (PowerShell would re-encode them).
    & cmd /c "`"$(Join-Path $bin "broodling.exe")`" corpus `"$Corpus`" > `"$listFile`""
}
$rows = Read-Listing
New-Item -ItemType Directory -Force $resDir, $logDir | Out-Null
if (-not (Test-Path -LiteralPath $resultsFile)) { Set-Content -LiteralPath $resultsFile -Value $columns -Encoding ascii }
$engine = (& git -C $repo rev-parse --short HEAD).Trim()
if (& git -C $repo status --porcelain --untracked-files=no) { $engine += "+" }

# Appends to the results, retrying while a reader holds the file.
function Add-Result($lines) {
    for ($try = 1; ; $try++) {
        try { Add-Content -LiteralPath $resultsFile -Value $lines -Encoding ascii; return }
        catch { if ($try -ge 30) { throw }; Start-Sleep -Seconds 1 }
    }
}

function Merge-Results {
    foreach ($f in @(Get-ChildItem -LiteralPath $resDir -Filter "*.tsv")) {
        Add-Result (Get-Content -LiteralPath $f.FullName)
        Remove-Item -LiteralPath $f.FullName
    }
}
Merge-Results
if ($RetryCapfail) {
    $kept = @([System.IO.File]::ReadAllLines($resultsFile) | Where-Object { $_.Split("`t")[5] -ne "capfail" })
    Set-Content -LiteralPath $resultsFile -Value $kept -Encoding ascii
}

$done = @{}
foreach ($line in [System.IO.File]::ReadAllLines($resultsFile) | Select-Object -Skip 1) {
    $done[[int]$line.Split("`t")[0]] = $true
}
$skip = @{}
foreach ($m in [regex]::Matches((Get-Content -Raw (Join-Path $repo "docs\audit.md")), '#(\d+)')) { $skip[[int]$m.Groups[1].Value] = $true }
foreach ($d in @(Get-ChildItem -LiteralPath (Split-Path -Parent $Root) -Directory)) {
    if ($d.Name -match '^audit-?(\d+)(-|$)') { $skip[[int]$Matches[1]] = $true }
}
# Captures left by a stopped run, never recorded: this run's own, so they are taken again.
foreach ($d in @(Get-ChildItem -LiteralPath $Root -Directory)) {
    if ($d.Name -match '^c(\d+)$' -and -not $done[[int]$Matches[1]]) { Remove-Item -LiteralPath $d.FullName -Recurse -Force }
}

$todo = @($rows.Values | Where-Object { $_.Status -eq "start" -and -not $done[$_.Index] -and -not $skip[$_.Index] })
if ($Only) {
    $want = @{}; foreach ($i in $Only.Split(",")) { $want[[int]$i] = $true }
    $todo = @($todo | Where-Object { $want[$_.Index] })
}
# A fixed shuffle (Knuth's multiplicative hash), so any prefix of the run is a fair sample.
$todo = @($todo | Sort-Object { ([uint64]$_.Index * 2654435761) % 4294967296 })
if ($Limit -gt 0) { $todo = @($todo | Select-Object -First $Limit) }
"$($todo.Count) to audit ($($done.Count) recorded, $($skip.Count) indices named by the driver), engine $engine"

function Get-KeptGB {
    $sum = 0
    foreach ($d in @(Get-ChildItem -LiteralPath $Root -Directory | Where-Object { $_.Name -match '^c\d+$' })) {
        # A worker may delete its capture meanwhile.
        $files = @(Get-ChildItem -LiteralPath $d.FullName -Recurse -File -ErrorAction SilentlyContinue)
        $sum += ($files | Measure-Object Length -Sum).Sum
    }
    $sum / 1GB
}

$running = @{}
$finished = 0
$stopped = ""
$queue = New-Object System.Collections.Queue (, $todo)
while ($queue.Count -gt 0 -or $running.Count -gt 0) {
    while (-not $stopped -and $queue.Count -gt 0 -and $running.Count -lt $Workers) {
        $kept = Get-KeptGB
        if ($kept -gt $KeepLimitGB) { $stopped = "kept captures hold $([Math]::Round($kept, 1)) GB, over $KeepLimitGB"; break }
        $row = $queue.Dequeue()
        $p = Start-Process -FilePath "powershell.exe" -PassThru -NoNewWindow `
            -RedirectStandardOutput (Join-Path $logDir "$($row.Index).worker.txt") `
            -RedirectStandardError (Join-Path $logDir "$($row.Index).worker.err") `
            -ArgumentList @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$PSCommandPath`"",
                "-Root", "`"$Root`"", "-Index", "$($row.Index)", "-MaxParallel", "$MaxParallel", "-Engine", $engine)
        $running[$row.Index] = $p
    }
    if ($stopped -and $queue.Count -gt 0) { "stopping: $stopped"; $queue.Clear() }
    Start-Sleep -Seconds 2
    foreach ($i in @($running.Keys)) {
        if (-not $running[$i].HasExited) { continue }
        $running.Remove($i)
        $res = Join-Path $resDir "$i.tsv"
        if (Test-Path -LiteralPath $res) {
            $line = Get-Content -LiteralPath $res
            Add-Result $line
            Remove-Item -LiteralPath $res
        } else {
            $line = "$i`tworker failed"
        }
        $finished++
        "[$finished/$($todo.Count)] $(Get-Date -Format HH:mm:ss) $line"
    }
}
"done: $finished audited$(if ($stopped) { "; stopped early: $stopped" })"
