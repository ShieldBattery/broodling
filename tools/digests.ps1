# Compares two engine commits over a replay corpus without the real game: each commit's
# `broodling digests` listing (the state digest of every replay every 500 frames and at its last
# frame), then the replays whose digests part, with the frame window they part in.
#
#   tools\digests.ps1 [-Base main] [-Head HEAD] [-Corpus <dir>] [-Out <dir>] [-Threads 4]
#       [-Jobs 4]
#
# A commit other than the work tree's HEAD is built in a detached worktree beside the repository,
# removed after; HEAD is built here and must have no uncommitted changes to the crates. Both
# commits must have `broodling digests`. Listings are kept in -Out (default
# assets\oracle\corpus-audit) as digests-<commit>.tsv and reused when present. Replays are named
# by soak index only.
#
# The report counts the replays that part, human-only and with a computer player apart, and lists
# each human-only one with its first differing entry: the window is from the last equal entry's
# frame to that frame. A replay one commit leaves the contract on (`frame!inexact`) shows there.
param(
    [string]$Base = "main",
    [string]$Head = "HEAD",
    [string]$Corpus = (Join-Path ([Environment]::GetFolderPath("MyDocuments")) "StarCraft\Maps\Replays"),
    [string]$Out = "",
    [int]$Threads = 4,
    [int]$Jobs = 4
)
# Native commands (git, cargo) are judged by their exit codes alone: under Windows PowerShell 5.1
# a native stderr line (git's "Preparing worktree") becomes an error record when the script's
# output is redirected, and "Stop" would make it terminate the run. Cmdlets that must stop the
# run say so with -ErrorAction Stop or a throw.
$ErrorActionPreference = "Continue"
$repo = (Resolve-Path (Join-Path (Split-Path -Parent $PSCommandPath) "..")).Path
if (-not $Out) { $Out = Join-Path $repo "assets\oracle\corpus-audit" }
New-Item -ItemType Directory -Force $Out | Out-Null

function Get-Listing([string]$ref) {
    $sha = "$(& git -C $repo rev-parse --short=12 $ref)".Trim()
    if ($LASTEXITCODE -ne 0 -or -not $sha) { throw "no commit $ref" }
    $file = Join-Path $Out "digests-$sha.tsv"
    if (Test-Path -LiteralPath $file) { Write-Host "$ref ($sha): reusing $file"; return $file }
    $head = "$(& git -C $repo rev-parse --short=12 HEAD)".Trim()
    $dirty = "$(& git -C $repo status --porcelain --untracked-files=no -- crates Cargo.toml Cargo.lock)"
    $dir = $repo
    # The worktree this call made or reused, removed in the finally by this exact path.
    $temp = $null
    try {
        if ($sha -ne $head -or $dirty) {
            if ($sha -eq $head) { throw "commit the crates first: HEAD's listing must be HEAD's tree" }
            $path = Join-Path (Split-Path -Parent $repo) "broodling-digest-$sha"
            if (Test-Path -LiteralPath $path) {
                # A worktree a stopped run left: reused when it holds this commit, else left alone.
                $at = "$(& git -C $path rev-parse --short=12 HEAD 2>$null)".Trim()
                if ($LASTEXITCODE -ne 0 -or $at -ne $sha) {
                    throw "$path exists and is not a worktree at $sha; it is left as it is"
                }
                Write-Host "$ref ($sha): reusing the worktree $path"
            } else {
                & git -C $repo worktree add --detach $path $sha 2>&1 | ForEach-Object { Write-Host "$_" }
                if ($LASTEXITCODE -ne 0) { throw "git worktree add failed for $sha" }
            }
            $temp = $path
            $dir = $path
        }
        Push-Location $dir
        try {
            & cargo build -q -j $Jobs --profile soak -p broodling-cli --bin broodling 2>&1 | ForEach-Object { Write-Host "$_" }
            if ($LASTEXITCODE -ne 0) { throw "broodling does not build at $ref" }
            Write-Host "$ref ($sha): listing"
            # Through cmd, so the listing keeps its bytes.
            & cmd /c "`"$(Join-Path $dir "target\soak\broodling.exe")`" digests `"$Corpus`" --threads $Threads > `"$file`""
            if ($LASTEXITCODE -ne 0) {
                Remove-Item -LiteralPath $file -ErrorAction SilentlyContinue
                throw "the listing failed at $ref"
            }
        } finally { Pop-Location }
    } finally {
        if ($temp) {
            & git -C $repo worktree remove --force $temp 2>&1 | ForEach-Object { Write-Host "$_" }
            if ($LASTEXITCODE -ne 0) { Write-Warning "could not remove the worktree $temp" }
        }
    }
    $file
}

function Read-Digests([string]$file) {
    $rows = @{}
    foreach ($line in [System.IO.File]::ReadAllLines($file)) {
        $f = $line.Split("`t")
        $rows[[int]$f[0]] = $f
    }
    $rows
}

$a = Read-Digests (Get-Listing $Base)
$b = Read-Digests (Get-Listing $Head)
$parted = @{ human = 0; computer = 0 }
$human = @()
# A replay only one commit lists (one of them refuses it, or starts it where the other does not)
# has nothing to compare, and is reported and not passed over.
$onlyBase = @($a.Keys | Where-Object { -not $b.ContainsKey($_) } | Sort-Object)
$onlyHead = @($b.Keys | Where-Object { -not $a.ContainsKey($_) } | Sort-Object)
foreach ($i in ($a.Keys | Sort-Object)) {
    $x = $a[$i]; $y = $b[$i]
    if ($null -eq $y -or ($x -join "`t") -eq ($y -join "`t")) { continue }
    $kind = $y[1]
    if ($kind -ne "computer") { $kind = "human" }
    $parted[$kind]++
    if ($kind -ne "human") { continue }
    $k = 2
    while ($k -lt [Math]::Min($x.Count, $y.Count) -and $x[$k] -eq $y[$k]) { $k++ }
    $from = if ($k -gt 2) { $x[$k - 1].Split("=")[0] } else { "0" }
    $ex = if ($k -lt $x.Count) { $x[$k] } else { "(end)" }
    $ey = if ($k -lt $y.Count) { $y[$k] } else { "(end)" }
    $human += "#$i parts after frame $from`: $Base $ex, $Head $ey"
}
"replays that part: $($parted.human) human-only, $($parted.computer) with a computer player"
$human
if ($onlyBase.Count -gt 0) { "listed only at ${Base}: " + (($onlyBase | ForEach-Object { "#$_" }) -join " ") }
if ($onlyHead.Count -gt 0) { "listed only at ${Head}: " + (($onlyHead | ForEach-Object { "#$_" }) -join " ") }
