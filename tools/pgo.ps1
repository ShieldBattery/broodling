# Builds `broodling` with profile-guided optimization: an instrumented build plays a training
# set, the counts are merged, and the release build is made again with them. The result is
# target\pgo\release\broodling.exe. It reaches exactly the same states as a plain release build
# (the profile only steers inlining, block layout and branch hints) and plays faster.
#
#   tools\pgo.ps1 [-Train scenarios|replays] [-Replays <file>...] [-Out target\pgo]
#
# -Train scenarios (the default) plays every scenario under scenarios\ in the engine
#   (`broodling scenario-digests`), which needs only the game's bundled maps (BROODLING_MAPS, a
#   standard install's by default) and no replay of anyone's.
# -Train replays plays the replays named by -Replays (any .rep files, a few long 1v1 and team
#   games are enough) with `broodling bench`.
#
# The profile data stays in -Out and is not committed: it is tied to the exact source it was
# measured on, so rebuild it after the code changes. Needs `rustup component add llvm-tools`.
param(
    [ValidateSet("scenarios", "replays")][string]$Train = "scenarios",
    [string[]]$Replays = @(),
    [string]$Out = ""
)
$ErrorActionPreference = "Stop"
$repo = (Resolve-Path (Join-Path (Split-Path -Parent $PSCommandPath) "..")).Path
if (-not $Out) { $Out = Join-Path $repo "target\pgo" }
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$raw = Join-Path $Out "raw"
if (Test-Path $raw) { Remove-Item -Recurse -Force $raw }
New-Item -ItemType Directory -Force $raw | Out-Null

$sysroot = "$(& rustc --print sysroot)".Trim()
$host_ = "$(& rustc -vV | Select-String '^host:' | ForEach-Object { $_.Line.Split(' ')[1] })".Trim()
$profdata = Join-Path $sysroot "lib\rustlib\$host_\bin\llvm-profdata.exe"
if (-not (Test-Path $profdata)) { throw 'llvm-profdata not found: run "rustup component add llvm-tools"' }

function Invoke-Build([string]$flags, [string]$target) {
    $env:RUSTFLAGS = $flags
    try {
        & cargo build --release -p broodling-cli --manifest-path (Join-Path $repo "Cargo.toml") --target-dir $target
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    } finally {
        Remove-Item Env:\RUSTFLAGS -ErrorAction SilentlyContinue
    }
}

# 1. Instrumented build, played over the training set.
$gen = Join-Path $Out "gen"
Invoke-Build "-Cprofile-generate=$raw" $gen
$exe = Join-Path $gen "release\broodling.exe"
$env:LLVM_PROFILE_FILE = Join-Path $raw "train-%p.profraw"
$env:BROODLING_BENCH_RUNS = "1"
try {
    if ($Train -eq "scenarios") {
        & $exe scenario-digests | Out-Null
    } else {
        if ($Replays.Count -eq 0) { throw "-Train replays needs -Replays <file>..." }
        & $exe bench @Replays | Out-Null
    }
    if ($LASTEXITCODE -ne 0) { throw "the training run failed" }
} finally {
    Remove-Item Env:\LLVM_PROFILE_FILE, Env:\BROODLING_BENCH_RUNS -ErrorAction SilentlyContinue
}

# 2. Merge the counts.
$merged = Join-Path $Out "merged.profdata"
& $profdata merge -o $merged (Get-ChildItem $raw -Filter "*.profraw" | ForEach-Object FullName)
if ($LASTEXITCODE -ne 0) { throw "llvm-profdata merge failed" }

# 3. The optimized build.
Invoke-Build "-Cprofile-use=$merged" (Join-Path $Out "use")
$final = Join-Path $Out "release"
New-Item -ItemType Directory -Force $final | Out-Null
Copy-Item (Join-Path $Out "use\release\broodling.exe") (Join-Path $final "broodling.exe") -Force
Write-Host "built $final\broodling.exe"
