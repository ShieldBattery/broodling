# Audits a replay corpus against the real game: every replay the soak starts, and each malformed
# one it refuses (which the game still plays), is captured sparsely under brooddump
# (tools\capture.ps1) and compared state for state by the oracle's `audit` command.
#
#   tools\audit.ps1 [-Corpus <dir>] [-Root <dir>] [-Workers 8] [-MaxParallel 8] [-Jobs 4]
#       [-Limit <n>] [-Only "12,345"] [-KeepLimitGB 30] [-Relist] [-RetryCapfail] [-Recompare]
#
# The run builds `audit` (broodling-oracle) and `broodling` (broodling-cli) from the tree at HEAD
# with -Jobs cargo jobs, refusing a tree with uncommitted changes to the crates, and copies them
# into <Root>\bin, so building again while it runs is safe. Every result row names the commit
# its comparison was made with. A run refuses to go on while a row that is not a match was made
# with a commit HEAD does not contain: such rows need -Recompare first. (A match is a match
# whatever the binary; a divergence may be one a later commit fixed.) -Recompare compares the
# kept capture of every row that is not a match and was not made with HEAD's engine again, with
# the binary of HEAD, rewrites the row, and stops. A row's engine is the last commit to the
# crates, so a commit to tools or docs alone changes no row.
#
# -Workers is also held to the number in assets\capture-limit, as capture.ps1 holds its games.
#
# A replay is named by its stable index (`broodling corpus`, `manifest.rs`), never by
# its file. Each is captured with `init,early,objects` at frames 500 to 30000 every 500, every
# 1000 after that, and the last frame (the replay's frame count less one), in its loader-default
# playback mode (`-SbPlayback` for a replay with `Sbat`). The exit frame is the frame count plus
# one: brooddump's frame count includes the two early steps, so it ends the game right after the
# last dump (a finished replay otherwise waits two minutes for the watchdog). A capture short of
# any expected dump (the watchdog can end a game early with exit code 0) is taken again once,
# then recorded as `capfail`; so is one whose dumps do not decode. A replay that matches to its
# end has its capture deleted; any other outcome keeps it in <Root>\c<index>. The run stops
# starting captures once the kept captures of divergences pass -KeepLimitGB.
#
# Outcomes: `matched`, `diverged` (a dump differs while the engine is still exact), `unbuilt`
# (the engine reached a path it does not build yet before any difference), `malformed` (a
# replay the loader finds malformed, compared as the game plays it and counted apart),
# `noterrain` (every dump equal but no init and static dump to check the terrain against),
# `capfail`, `error`, `panic` and `empty`. Only a match deletes its capture.
#
# Captures play at -ReplayMultiplier (capture.ps1's, 16 by default). The comparison loads each
# capture at the speed its `speed` file records, since trigger waits count down by it, and every
# row names that multiplier; a capture whose file disagrees with the one asked for is an error.
#
# Results: <Root>\results.tsv, one line per replay by index, appended as each finishes. A run
# skips every index already in it, every index docs\audit.md names (`#<n>`) and every index of
# a driver capture under assets\oracle (`audit-<n>`, `audit<n>-...`), so it resumes where it
# stopped. Replays are taken in a fixed shuffled order so that a partial run is a fair sample.
# -Only audits the listed indices (skipping still applies), -Limit stops after that many, and
# -RetryCapfail drops the `capfail` lines first so those replays are taken again.
# -IncludeNamed audits the indices docs\audit.md or a driver capture names too.
# -RecompareKept, with -Recompare, compares every kept capture again, matches and rows already
# made with HEAD's engine included: for when the comparison itself has grown.
# -Redo, with -Only, captures and compares the listed indices afresh, replacing their rows (for a
# grown comparison whose earlier captures were deleted on a match).
#
# -Client 64 captures on the 64-bit client (`capture.ps1 -Client 64`) into its own root,
# assets\oracle\corpus-audit-x64 unless -Root is given, with its own listing and results; the
# comparison plays each capture under the client its `arch` file names.
#
# Worker mode, used by the run itself: -Index <n> audits one replay into <Root>\res\<n>.tsv.
param(
    # The current user's StarCraft replay folder when not given.
    [string]$Corpus = (Join-Path ([Environment]::GetFolderPath("MyDocuments")) "StarCraft\Maps\Replays"),
    [string]$Root = "",
    [int]$Workers = 8,
    [int]$MaxParallel = 8,
    [int]$Limit = 0,
    [string]$Only = "",
    [double]$KeepLimitGB = 30,
    [switch]$Relist,
    [switch]$RetryCapfail,
    [switch]$Recompare,
    [switch]$IncludeNamed,
    [switch]$RecompareKept,
    [switch]$Redo,
    [int]$Jobs = 4,
    [int]$Index = -1,
    [string]$Engine = "",
    [ValidateSet(1, 2, 4, 8, 16)][int]$ReplayMultiplier = 16,
    [ValidateSet(32, 64)][int]$Client = 32
)
$ErrorActionPreference = "Stop"
$repo = (Resolve-Path (Join-Path (Split-Path -Parent $PSCommandPath) "..")).Path
if (-not $Root) { $Root = Join-Path $repo $(if ($Client -eq 64) { "assets\oracle\corpus-audit-x64" } else { "assets\oracle\corpus-audit" }) }
New-Item -ItemType Directory -Force $Root | Out-Null
$Root = (Resolve-Path -LiteralPath $Root).Path
$bin = Join-Path $Root "bin"
$listFile = Join-Path $Root "list.tsv"
$resultsFile = Join-Path $Root "results.tsv"
$resDir = Join-Path $Root "res"
$logDir = Join-Path $Root "logs"
$columns = "index`tmode`tformat`tbuild`tframes`toutcome`tmatched_through`tfirst_diff`tclasses`tinexact_frame`tdumps`tdiffering`tlast_equal`tattempts`tseconds`tengine`tmultiplier"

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

# The multiplier a capture played at, from the `speed` file capture.ps1 writes ("6 16"); a
# capture from before the file played at 16x, as the oracle reads it too. The folder is gone
# once a match is deleted, so read it before that.
function Get-Multiplier([string]$dir) {
    $file = Join-Path $dir "speed"
    if (Test-Path -LiteralPath $file) { return [int]((Get-Content -LiteralPath $file -TotalCount 1).Split(" ")[1]) }
    16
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
        ReplayMultiplier = $ReplayMultiplier; Client = $Client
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
        if ($row.Status -eq "malformed") { $outcome = "malformed" }
        break
    }
    $recorded = Get-Multiplier $dir
    if ($outcome -ne "capfail" -and $recorded -ne $ReplayMultiplier) {
        "the capture's speed file says ${recorded}x, not the ${ReplayMultiplier}x asked for"
        $outcome = "error"
    }
    if ($outcome -eq "matched") {
        # The launcher's output files can stay open a moment after the game exits; a match is
        # recorded whether or not its capture could be removed yet.
        for ($try = 1; $try -le 30 -and (Test-Path -LiteralPath $dir); $try++) {
            try { Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction Stop }
            catch { if ($try -eq 30) { "the matched capture could not be removed: $_" } else { Start-Sleep -Seconds 1 } }
        }
    } elseif ($outcome -eq "capfail") {
        Remove-Item -LiteralPath $dumps -Recurse -Force -ErrorAction SilentlyContinue
    }
    $get = { param($k) if ($fields.ContainsKey($k)) { $fields[$k] } else { "-" } }
    $line = @(
        $Index, $row.Mode, $row.Format, $row.Build, $row.Frames, $outcome,
        (& $get "matched_through"), (& $get "first_diff"), (& $get "classes"), (& $get "inexact_frame"),
        (& $get "dumps"), (& $get "differing"), (& $get "last_equal"),
        $attempt, [int]((Get-Date) - $t0).TotalSeconds, $Engine, $recorded
    ) -join "`t"
    New-Item -ItemType Directory -Force $resDir | Out-Null
    Set-Content -LiteralPath (Join-Path $resDir "$Index.tsv") -Value $line -Encoding ascii
    exit 0
}

# The run: the binaries, built from HEAD.
if (& git -C $repo status --porcelain --untracked-files=no -- crates Cargo.toml Cargo.lock) {
    throw "commit the crates first: the binaries must be the tree at HEAD"
}
# The engine a row names is the last commit that changed what the binaries are built from, so
# a commit to tools or docs alone does not make the rows before it stale.
$engine = (& git -C $repo log -1 --format=%h --abbrev=12 HEAD -- crates Cargo.toml Cargo.lock).Trim()
Push-Location $repo
try {
    & cargo build -q -j $Jobs --release -p broodling-oracle --bin audit
    if ($LASTEXITCODE -ne 0) { throw "the audit binary does not build" }
    & cargo build -q -j $Jobs --profile soak -p broodling-cli --bin broodling
    if ($LASTEXITCODE -ne 0) { throw "the broodling binary does not build" }
} finally { Pop-Location }
New-Item -ItemType Directory -Force $bin | Out-Null
foreach ($exe in @(@("target\release\audit.exe", "audit.exe"), @("target\soak\broodling.exe", "broodling.exe"))) {
    Copy-Item -LiteralPath (Join-Path $repo $exe[0]) -Destination (Join-Path $bin $exe[1]) -Force
}
$limitFile = Join-Path $repo "assets\capture-limit"
if (Test-Path -LiteralPath $limitFile) {
    $capLimit = 0
    if ([int]::TryParse((Get-Content -LiteralPath $limitFile -TotalCount 1), [ref]$capLimit) -and $capLimit -ge 1) {
        $Workers = [Math]::Min($Workers, $capLimit)
    }
}
if ($Relist -or -not (Test-Path -LiteralPath $listFile)) {
    # Through cmd, so the paths keep their bytes (PowerShell would re-encode them).
    & cmd /c "`"$(Join-Path $bin "broodling.exe")`" corpus `"$Corpus`" > `"$listFile`""
}
$rows = Read-Listing
New-Item -ItemType Directory -Force $resDir, $logDir | Out-Null
if (-not (Test-Path -LiteralPath $resultsFile)) { Set-Content -LiteralPath $resultsFile -Value $columns -Encoding ascii }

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
# Rows from before the multiplier column were all captured at 16x.
$all = [System.IO.File]::ReadAllLines($resultsFile)
if ($all[0] -ne $columns) {
    $all[0] = $columns
    for ($n = 1; $n -lt $all.Count; $n++) {
        if ($all[$n].Split("`t").Count -eq 16) { $all[$n] += "`t16" }
    }
    Set-Content -LiteralPath $resultsFile -Value $all -Encoding ascii
}
if ($Redo -and $Only) {
    $again = @{}; foreach ($i in $Only.Split(",")) { $again[$i.Trim()] = $true }
    $kept = @([System.IO.File]::ReadAllLines($resultsFile) | Where-Object { -not $again[$_.Split("`t")[0]] })
    Set-Content -LiteralPath $resultsFile -Value $kept -Encoding ascii
    foreach ($i in $again.Keys) {
        $d = Join-Path $Root "c$i"
        if (Test-Path -LiteralPath $d) { Remove-Item -LiteralPath $d -Recurse -Force }
    }
}
if ($RetryCapfail) {
    $kept = @([System.IO.File]::ReadAllLines($resultsFile) | Where-Object { $_.Split("`t")[5] -ne "capfail" })
    Set-Content -LiteralPath $resultsFile -Value $kept -Encoding ascii
}

# Rows that are not matches, made with a commit HEAD does not contain (or a dirty tree, "+").
$contained = @{}
$stale = @()
foreach ($line in [System.IO.File]::ReadAllLines($resultsFile) | Select-Object -Skip 1) {
    $f = $line.Split("`t")
    if ($f[5] -eq "matched" -or $f[5] -eq "capfail") { continue }
    if (-not $contained.ContainsKey($f[15])) {
        $ErrorActionPreference = "Continue"
        & git -C $repo merge-base --is-ancestor $f[15].TrimEnd("+") HEAD 2>$null
        $contained[$f[15]] = ($LASTEXITCODE -eq 0) -and -not $f[15].EndsWith("+")
        $ErrorActionPreference = "Stop"
    }
    if (-not $contained[$f[15]]) { $stale += [int]$f[0] }
}
if ($Recompare) {
    $lines = [System.Collections.Generic.List[string]]([System.IO.File]::ReadAllLines($resultsFile))
    for ($n = 1; $n -lt $lines.Count; $n++) {
        $f = $lines[$n].Split("`t")
        if ($f[5] -eq "capfail") { continue }
        if (-not $RecompareKept -and ($f[5] -eq "matched" -or $f[15] -eq $engine)) { continue }
        $dir = Join-Path $Root "c$($f[0])"
        if (-not (Test-Path -LiteralPath $dir)) { "#$($f[0]): no capture kept, left as it was"; continue }
        $ErrorActionPreference = "Continue"
        $text = & (Join-Path $bin "audit.exe") $dir 2>&1 | ForEach-Object { "$_" }
        $ErrorActionPreference = "Stop"
        Set-Content -LiteralPath (Join-Path $logDir "$($f[0]).txt") -Value $text -Encoding utf8
        $result = @($text | Where-Object { $_ -like "result *" }) | Select-Object -Last 1
        $fields = @{}
        $outcome = "panic"
        if ($result) {
            $parts = $result.Split(" ")
            $outcome = $parts[1]
            foreach ($p in @($parts | Select-Object -Skip 2)) {
                $kv = $p.Split("=", 2)
                if ($kv.Count -eq 2) { $fields[$kv[0]] = $kv[1] }
            }
        }
        if ($rows[[int]$f[0]].Status -eq "malformed") { $outcome = "malformed" }
        $get = { param($k) if ($fields.ContainsKey($k)) { $fields[$k] } else { "-" } }
        $was = $f[5]
        $f[5] = $outcome
        $f[6] = & $get "matched_through"; $f[7] = & $get "first_diff"; $f[8] = & $get "classes"
        $f[9] = & $get "inexact_frame"; $f[10] = & $get "dumps"; $f[11] = & $get "differing"
        $f[12] = & $get "last_equal"; $f[15] = $engine; $f[16] = Get-Multiplier $dir
        $lines[$n] = $f -join "`t"
        "#$($f[0]): $was -> $outcome"
    }
    Set-Content -LiteralPath $resultsFile -Value $lines -Encoding ascii
    exit 0
}
if ($stale.Count -gt 0) {
    throw "$($stale.Count) rows that are not matches were compared with a commit HEAD does not contain; run with -Recompare first"
}

$done = @{}
$diverged = @{}
foreach ($line in [System.IO.File]::ReadAllLines($resultsFile) | Select-Object -Skip 1) {
    $f = $line.Split("`t")
    $done[[int]$f[0]] = $true
    if (@("diverged", "error", "panic", "empty") -contains $f[5]) { $diverged[[int]$f[0]] = $true }
}
$skip = @{}
if (-not $IncludeNamed) {
    foreach ($m in [regex]::Matches((Get-Content -Raw (Join-Path $repo "docs\audit.md")), '#(\d+)')) { $skip[[int]$m.Groups[1].Value] = $true }
    foreach ($d in @(Get-ChildItem -LiteralPath (Split-Path -Parent $Root) -Directory)) {
        if ($d.Name -match '^audit-?(\d+)(-|$)') { $skip[[int]$Matches[1]] = $true }
    }
}
# Captures left by a stopped run, never recorded: this run's own, so they are taken again.
foreach ($d in @(Get-ChildItem -LiteralPath $Root -Directory)) {
    if ($d.Name -match '^c(\d+)$' -and -not $done[[int]$Matches[1]]) { Remove-Item -LiteralPath $d.FullName -Recurse -Force }
}

$todo = @($rows.Values | Where-Object { ($_.Status -eq "start" -or $_.Status -eq "malformed") -and -not $done[$_.Index] -and -not $skip[$_.Index] })
if ($Only) {
    $want = @{}; foreach ($i in $Only.Split(",")) { $want[[int]$i] = $true }
    $todo = @($todo | Where-Object { $want[$_.Index] })
}
# A fixed shuffle (Knuth's multiplicative hash), so any prefix of the run is a fair sample.
$todo = @($todo | Sort-Object { ([uint64]$_.Index * 2654435761) % 4294967296 })
if ($Limit -gt 0) { $todo = @($todo | Select-Object -First $Limit) }
"$($todo.Count) to audit ($($done.Count) recorded, $($skip.Count) indices named by the driver), engine $engine"

# The kept captures of replays that diverged (or failed to compare): an unbuilt or malformed
# replay's capture is kept for when its path is built, and does not count.
function Get-KeptGB {
    $sum = 0
    foreach ($d in @(Get-ChildItem -LiteralPath $Root -Directory | Where-Object { $_.Name -match '^c(\d+)$' -and $diverged[[int]$Matches[1]] })) {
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
                "-Root", "`"$Root`"", "-Index", "$($row.Index)", "-MaxParallel", "$MaxParallel", "-Engine", $engine, "-ReplayMultiplier", "$ReplayMultiplier", "-Client", "$Client")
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
            $f = "$line".Split("`t")
            if (@("diverged", "error", "panic", "empty") -contains $f[5]) { $diverged[[int]$f[0]] = $true }
            Remove-Item -LiteralPath $res
        } else {
            $line = "$i`tworker failed"
        }
        $finished++
        "[$finished/$($todo.Count)] $(Get-Date -Format HH:mm:ss) $line"
    }
}
"done: $finished audited$(if ($stopped) { "; stopped early: $stopped" })"
