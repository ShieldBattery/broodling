# Compares two engine commits over a replay corpus without the real game: each commit's
# `broodling digests` listing (the state digest of every replay every 500 frames and at its last
# frame), then the replays whose digests part, with the frame window they part in.
#
#   tools\digests.ps1 [-Base main] [-Head HEAD] [-Corpus <dir>] [-Out <dir>] [-Threads 4]
#       [-Jobs 4]
#
# A commit other than the work tree's HEAD is built in a detached worktree beside the repository,
# removed after; HEAD is built here and must have no uncommitted changes to the crates. Both
# commits must have `broodling digests` and the replay manifest (`crates/broodling-cli/src/
# manifest.rs`), which keeps a replay's index when replays join the folder; the manifest is
# assets\replay-manifests, shared by both builds. Listings are kept in -Out (default
# assets\oracle\corpus-audit) as digests-<commit>.tsv, each with the fingerprint of the corpus it
# was made over in digests-<commit>.corpus (the replay count and a hash over the sorted paths below
# the folder and sizes; no name is stored). A listing is reused only over the same corpus, and two
# listings over different corpora are not compared. Replays are named by index only.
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
# One manifest for both builds: a worktree beside the repository has no assets of its own.
$env:BROODLING_REPLAY_MANIFESTS = Join-Path $repo "assets\replay-manifests"

# The corpus a listing is made over: the replay count and a SHA-256 over each replay's path below
# the folder (lower case) and size, sorted ordinally.
function Get-CorpusFingerprint {
    $root = (Resolve-Path -LiteralPath $Corpus).Path.TrimEnd("\")
    [string[]]$items = @(Get-ChildItem -LiteralPath $root -Recurse -File -Filter "*.rep" |
        ForEach-Object { "$($_.FullName.Substring($root.Length).ToLowerInvariant())|$($_.Length)" })
    [Array]::Sort($items, [StringComparer]::Ordinal)
    $sha = [System.Security.Cryptography.SHA256]::Create()
    $hash = $sha.ComputeHash([System.Text.Encoding]::UTF8.GetBytes(($items -join "`n")))
    "$($items.Count) $(($hash | ForEach-Object { $_.ToString("x2") }) -join '')"
}
$fingerprint = Get-CorpusFingerprint

function Get-Listing([string]$ref) {
    $sha = "$(& git -C $repo rev-parse --short=12 $ref)".Trim()
    if ($LASTEXITCODE -ne 0 -or -not $sha) { throw "no commit $ref" }
    & git -C $repo cat-file -e "${sha}:crates/broodling-cli/src/manifest.rs" 2>$null
    if ($LASTEXITCODE -ne 0) {
        throw "$ref ($sha) has no replay manifest: its indices are positions in the sorted listing and do not compare"
    }
    $file = Join-Path $Out "digests-$sha.tsv"
    $print = Join-Path $Out "digests-$sha.corpus"
    if ((Test-Path -LiteralPath $file) -and (Test-Path -LiteralPath $print) -and
        "$(Get-Content -LiteralPath $print -TotalCount 1)" -eq $fingerprint) {
        Write-Host "$ref ($sha): reusing $file"
        return $file
    }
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
            Set-Content -LiteralPath $print -Value $fingerprint -Encoding ascii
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

$fa = Get-Listing $Base
$fb = Get-Listing $Head
$pa = "$(Get-Content -LiteralPath ($fa -replace '\.tsv$', '.corpus') -TotalCount 1)"
$pb = "$(Get-Content -LiteralPath ($fb -replace '\.tsv$', '.corpus') -TotalCount 1)"
if ($pa -ne $pb -or $pa -ne $fingerprint) {
    throw "the two listings were made over different corpora; not compared"
}
$a = Read-Digests $fa
$b = Read-Digests $fb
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
