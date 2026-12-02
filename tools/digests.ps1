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
$ErrorActionPreference = "Stop"
$repo = (Resolve-Path (Join-Path (Split-Path -Parent $PSCommandPath) "..")).Path
if (-not $Out) { $Out = Join-Path $repo "assets\oracle\corpus-audit" }
New-Item -ItemType Directory -Force $Out | Out-Null

function Get-Listing([string]$ref) {
    $sha = (& git -C $repo rev-parse --short=12 $ref).Trim()
    $file = Join-Path $Out "digests-$sha.tsv"
    if (Test-Path -LiteralPath $file) { "$ref ($sha): reusing $file" | Write-Host; return $file }
    $head = (& git -C $repo rev-parse --short=12 HEAD).Trim()
    $dir = $repo
    $temp = $null
    if ($sha -ne $head -or (& git -C $repo status --porcelain --untracked-files=no -- crates Cargo.toml Cargo.lock)) {
        if ($sha -eq $head) { throw "commit the crates first: HEAD's listing must be HEAD's tree" }
        $temp = Join-Path (Split-Path -Parent $repo) "broodling-digest-$sha"
        & git -C $repo worktree add --detach $temp $sha | Out-Null
        $dir = $temp
    }
    try {
        Push-Location $dir
        try {
            & cargo build -q -j $Jobs --profile soak -p broodling-cli --bin broodling
            if ($LASTEXITCODE -ne 0) { throw "broodling does not build at $ref" }
            "$ref ($sha): listing" | Write-Host
            # Through cmd, so the listing keeps its bytes.
            & cmd /c "`"$(Join-Path $dir "target\soak\broodling.exe")`" digests `"$Corpus`" --threads $Threads > `"$file`""
            if ($LASTEXITCODE -ne 0) { Remove-Item -LiteralPath $file -ErrorAction SilentlyContinue; throw "the listing failed at $ref" }
        } finally { Pop-Location }
    } finally {
        if ($temp) { & git -C $repo worktree remove --force $temp | Out-Null }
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
