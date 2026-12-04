# Generated scenarios against the real game (`docs/scenarios.md` 4): each seed's scenario
# (`scenario-gen`, crates/broodling-scenario/src/generate.rs) is written, built into a replay,
# captured sparsely under brooddump (eight dumps spread evenly to the scenario's `end`: every 50
# frames to 400, every 87 to 696 for a 700-frame seed; or the frames its `# Frames:` line lists)
# and compared by the oracle's `audit` command, the engine played from the start.
#
#   tools\scenario-pilot.ps1 [-First 1] [-Count 200] [-Root assets\scenarios\gen] [-Jobs 4]
#
# Outcomes are `audit`'s: `matched`, `diverged` (a dump differs while the engine is exact), and
# `unbuilt` (the engine marked itself inexact first), with `capfail` for a capture short of a
# dump and `error` or `panic`. Only a divergence keeps its capture, in <Root>\c<seed>; every
# outcome keeps its scenario, replay and audit log. One line per seed is appended to
# <Root>\results.tsv (seed, outcome, matched through, first difference, inexact, seconds, MB,
# kind, playback, and `cpu` for a scenario with a computer player, else `-`), and a seed already
# there is skipped, so a run resumes. The kind is the scenario's `# Kind:` line (`terrain`,
# `triggers`, `melee` and the like), or `v2` for seeds to 600, which have none. A scenario
# with a `shieldbattery` line is captured under ShieldBattery playback
# (`capture.ps1 -SbPlayback`) and its playback recorded as `sb`, any other as `stock`. The
# binaries are built once from the tree (-Jobs cargo jobs) and copied to <Root>\bin.
param(
    [int]$First = 1,
    [int]$Count = 200,
    [string]$Root = "",
    [int]$Jobs = 4
)
$ErrorActionPreference = "Stop"
$repo = (Resolve-Path (Join-Path (Split-Path -Parent $PSCommandPath) "..")).Path
if (-not $Root) { $Root = Join-Path $repo "assets\scenarios\gen" }
$bin = Join-Path $Root "bin"
New-Item -ItemType Directory -Force $bin | Out-Null

Push-Location $repo
try {
    & cargo build --release -q -j $Jobs -p broodling-scenario -p broodling-oracle --bin scenario-gen --bin broodling-scenario --bin audit
    if ($LASTEXITCODE -ne 0) { throw "build failed" }
} finally { Pop-Location }
foreach ($exe in "scenario-gen.exe", "broodling-scenario.exe", "audit.exe") {
    Copy-Item -LiteralPath (Join-Path $repo "target\release\$exe") -Destination $bin -Force
}

$results = Join-Path $Root "results.tsv"
# Appends a result line, retrying while another process (a progress watcher) holds the file.
function Add-Result([string]$line) {
    for ($try = 1; ; $try++) {
        try { Add-Content -LiteralPath $results -Value $line -Encoding utf8; return }
        catch { if ($try -ge 50) { throw }; Start-Sleep -Milliseconds 200 }
    }
}
$done = @{}
if (Test-Path -LiteralPath $results) {
    foreach ($l in Get-Content -LiteralPath $results) { $done[[int]($l.Split("`t")[0])] = $true }
}
foreach ($seed in $First..($First + $Count - 1)) {
    if ($done[$seed]) { continue }
    $t0 = Get-Date
    $dir = Join-Path $Root "c$seed"
    if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force }
    New-Item -ItemType Directory -Force $dir | Out-Null
    & (Join-Path $bin "scenario-gen.exe") $seed 1 $Root
    $txt = Join-Path $Root "g$seed.txt"
    $rep = Join-Path $Root "g$seed.rep"
    $log = Join-Path $Root "g$seed.log"
    $lines = Get-Content -LiteralPath $txt
    $end = [int](($lines | Select-String -Pattern '^end (\d+)' | Select-Object -First 1).Matches[0].Groups[1].Value)
    $k = $lines | Select-String -Pattern '^# Kind: (\w+)' | Select-Object -First 1
    $kind = if ($k) { $k.Matches[0].Groups[1].Value } else { "v2" }
    $sb = [bool]($lines | Select-String -Pattern '^shieldbattery(\s|$)' -Quiet)
    $playback = if ($sb) { "sb" } else { "stock" }
    $cpu = if ($lines | Select-String -Pattern '^player \d+ \w+ .*computer' -Quiet) { "cpu" } else { "-" }
    $f = $lines | Select-String -Pattern '^# Frames: ([\d,]+)' | Select-Object -First 1
    if ($f) {
        $frames = $f.Matches[0].Groups[1].Value
    } else {
        $step = [math]::Floor($end / 8)
        $frames = (1..8 | ForEach-Object { $_ * $step }) -join ","
    }
    $want = $frames.Split(",").Count
    $ErrorActionPreference = "Continue"
    $build = & (Join-Path $bin "broodling-scenario.exe") $txt $rep 2>&1 | ForEach-Object { "$_" }
    $ErrorActionPreference = "Stop"
    if ($LASTEXITCODE -ne 0) {
        Set-Content -LiteralPath $log -Value $build -Encoding utf8
        Add-Result "$seed`tbuildfail`t-`t-`t-`t0`t0`t$kind`t$playback`t$cpu"
        Remove-Item -LiteralPath $dir -Recurse -Force
        continue
    }
    $outcome = "capfail"; $through = "-"; $diff = "-"; $inexact = "-"
    try {
        & (Join-Path $repo "tools\capture.ps1") -Replay $rep -OutDir $dir -Boundaries "init,early,objects" `
            -Frames $frames -ExitFrame ($end + 2) -TimeoutSec (300 + [int]($end / 50)) -SbPlayback:$sb | Out-Null
    } catch { "seed ${seed}: capture: $_" }
    $dumps = @(Get-ChildItem -LiteralPath (Join-Path $dir "dumps") -Filter "state-*-objects.bin" -ErrorAction SilentlyContinue)
    if ($dumps.Count -ge $want) {
        $ErrorActionPreference = "Continue"
        $text = & (Join-Path $bin "audit.exe") $dir 2>&1 | ForEach-Object { "$_" }
        $ErrorActionPreference = "Stop"
        Set-Content -LiteralPath $log -Value $text -Encoding utf8
        $result = @($text | Where-Object { $_ -like "result *" }) | Select-Object -Last 1
        if (-not $result) { $outcome = "panic" } else { $outcome = $result.Split(" ")[1] }
        $m = @($text | Where-Object { $_ -like "matched through:*" }) | Select-Object -First 1
        if ($m) { $through = $m.Substring(16).Trim() }
        $d = @($text | Where-Object { $_ -like "first difference:*" }) | Select-Object -First 1
        if ($d) { $diff = $d.Substring(17).Trim() -replace "`t", " " }
        $i = @($text | Where-Object { $_ -like "inexact:*" }) | Select-Object -First 1
        if ($i) { $inexact = $i.Substring(8).Trim() -replace "`t", " " }
    }
    $mb = [int]((Get-ChildItem -LiteralPath $dir -Recurse -File | Measure-Object Length -Sum).Sum / 1MB)
    if ($outcome -ne "diverged") { Remove-Item -LiteralPath $dir -Recurse -Force }
    $secs = [int]((Get-Date) - $t0).TotalSeconds
    Add-Result "$seed`t$outcome`t$through`t$diff`t$inexact`t$secs`t$mb`t$kind`t$playback`t$cpu"
    "seed ${seed} ($kind, $playback, $cpu): $outcome ($secs s, $mb MB)"
}
