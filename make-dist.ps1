# Assembles the playable hybrid package in dist\Larp from:
#   - the larp-amd 4.5.1 package (-IcePackage): its runtime DLLs, FSR/DLSS/XeSS folders and compiled replacement
#     shaders (bin\shader-replace: the same 86 shaders as source\shaders\replace);
#   - this repo: larp.exe from source\target\release, the scripts and options.ini from package\.
# The game's saves and settings (data\) are copied from the 4.5.1 package once, when dist has none yet, so the
# hybrid starts where 4.5.1 left off and never writes into 4.5.1's saves. -CacheDir is written into dist's
# options.ini as cache_dir, so the hybrid uses 4.5.1's shader and pipeline cache (same translator) instead of
# building every shader again.
# Machine-specific defaults (not in git): make-dist.local.ps1 beside this script may set $IcePackage and
# $CacheDir, e.g.  $IcePackage = 'D:\Games\Larp'  and  $CacheDir = 'D:\Games\Larp\cache'.
param(
    [string]$IcePackage = '',
    [string]$CacheDir = '',
    [string]$Out = (Join-Path $PSScriptRoot 'dist\Larp')
)
$ErrorActionPreference = 'Stop'
$local = Join-Path $PSScriptRoot 'make-dist.local.ps1'
if (Test-Path $local) {
    $given = @{ IcePackage = $IcePackage; CacheDir = $CacheDir }
    . $local
    if ($given.IcePackage) { $IcePackage = $given.IcePackage }
    if ($given.CacheDir) { $CacheDir = $given.CacheDir }
}
if (-not $IcePackage) { throw 'no larp-amd 4.5.1 package: pass -IcePackage <folder> or set it in make-dist.local.ps1' }
$repo = $PSScriptRoot
$exe = Join-Path $repo 'source\target\release\larp.exe'
if (-not (Test-Path $exe)) { throw "no $exe : run cargo build --release -p larp in source\ first" }
if (-not (Test-Path (Join-Path $IcePackage 'bin\larp.exe'))) { throw "no larp-amd package at $IcePackage" }

New-Item -ItemType Directory -Force (Join-Path $Out 'bin') | Out-Null
# Runtime files of the 4.5.1 package: everything in bin\ but its program and scripts.
Get-ChildItem (Join-Path $IcePackage 'bin') | Where-Object {
    $_.Name -ne 'larp.exe' -and $_.Extension -ne '.ps1' -and $_.Name -notlike '*.bak*'
} | ForEach-Object { Copy-Item $_.FullName (Join-Path $Out 'bin') -Recurse -Force }
Copy-Item $exe (Join-Path $Out 'bin\larp.exe') -Force
Copy-Item (Join-Path $repo 'package\bin\*.ps1') (Join-Path $Out 'bin') -Force
foreach ($f in 'configure.cmd', 'launcher.cmd', 'launcher-classic.cmd', 'series-s.cmd', 'series-x.cmd', 'bindings.ini', 'README.txt') {
    Copy-Item (Join-Path $repo "package\$f") $Out -Force
}
# options.ini: kept once there (your choices), else the package's with cache_dir set.
$opts = Join-Path $Out 'options.ini'
if (-not (Test-Path $opts)) {
    $text = [IO.File]::ReadAllText((Join-Path $repo 'package\options.ini'))
    if ($CacheDir -and (Test-Path $CacheDir)) { $text = $text -replace '(?m)^cache_dir = default', "cache_dir = $CacheDir" }
    [IO.File]::WriteAllText($opts, $text, (New-Object System.Text.UTF8Encoding($true)))
}
# The game folder and the console choice of the 4.5.1 package, once.
foreach ($f in 'game-dir.txt', 'launcher.ini') {
    $from = Join-Path $IcePackage $f
    if ((Test-Path $from) -and -not (Test-Path (Join-Path $Out $f))) { Copy-Item $from $Out }
}
# Saves and settings, once.
$data = Join-Path $Out 'data'
if (-not (Test-Path $data) -and (Test-Path (Join-Path $IcePackage 'data'))) {
    Copy-Item (Join-Path $IcePackage 'data') $data -Recurse
}
$commit = (git -C $repo rev-parse --short HEAD) 2>$null
$dirty = if ((git -C $repo status --porcelain -- source package) 2>$null) { ' (with uncommitted changes)' } else { '' }
Set-Content (Join-Path $Out 'BUILD.txt') -Encoding utf8 -Value @(
    "larp.exe built $(Get-Date -Format 'yyyy-MM-dd HH:mm') from the larp hybrid repo, commit $commit$dirty."
    'Base: iceboerg00/larp-amd v2026.12.06-amd-4.5.1 (f074d77); additions after foolery-larp v2026.12.07.1:'
    'even frame pacing (default on), FSR 3.1 in place of FSR 4 unless RX 9000, game saves in the background,'
    'perf breakdown log line, commit-headroom guard for kept pipelines, launcher settings export,'
    'key-cap prompts that follow the bindings (ported from Jaxe).'
    'V2: effects and ray tracing presets (run values, F10 wins), buffer copies ahead and send lists as prepared'
    '(from foolery-larp, off by default, report modes), the wheel no longer changes launcher choices,'
    'distant detail preset (foolery-larp Far LODs), Foolery Larp''s launcher window with every hybrid option,'
    'benchmark after Jaxe''s Tune (launcher page 05). launcher-classic.cmd: the plain launcher.'
    'larp-amd 4.6 fixes: render targets of a frame reset are let go, 8 GB auto stream budget, map/pause-menu stream'
    'loan, FSR FG pacer-only presents, XeSS FG tag fix (issue 339), AMD compile cap when unset, async/audio/sparse'
    'fixes; 4.6 defaults: XeSS FG 2x, fg_proxy, fg_hudless, 3 swap buffers. 4.6 shader changes left out (cache kept).'
    'Shader translation identical to larp-amd 4.5.1 (same translator digests): its cache stays valid.'
)
Write-Host "dist: $Out"
