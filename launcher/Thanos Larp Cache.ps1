# Thanos Larp — Cache Compatibility, Hardware Probe & Launch Builder
# Cleanly separated from UI so every path can be tested headless as well as from WPF.

Set-StrictMode -Version Latest

function Read-ThanosTitleInfo {
    param([string]$GameDir)
    if (-not $GameDir) { return $null }
    $cfg = Join-Path $GameDir 'MicrosoftGame.Config'
    if (-not (Test-Path -LiteralPath $cfg)) { return $null }
    $text = [IO.File]::ReadAllText($cfg)
    $exe = [regex]::Match($text, '<Executable\s+Name="([^"]+)"').Groups[1].Value
    $id  = [regex]::Match($text, '<TitleId>\s*([0-9A-Fa-f]+)\s*</TitleId>').Groups[1].Value
    if (-not $exe) { return $null }
    [pscustomobject]@{
        Exe     = $exe
        TitleId = $id.ToUpperInvariant()
    }
}

function Get-ThanosHardware {
    $gpus = @(Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -match 'AMD|Radeon|NVIDIA|GeForce|Intel.*Arc' -and $_.Name -notmatch 'Graphics$' })
    if (-not $gpus) {
        $gpus = @(Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue)
    }
    $gpu = $gpus | Select-Object -First 1
    $gpuName = if ($gpu) { [string]$gpu.Name } else { 'Unknown GPU' }
    $driverVer = if ($gpu) { [string]$gpu.DriverVersion } else { 'unknown' }
    $vram = [uint64]0
    Get-ChildItem 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}' -ErrorAction SilentlyContinue | ForEach-Object {
        $p = Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue
        if ($p -and ($p.PSObject.Properties.Name -contains 'HardwareInformation.qwMemorySize')) {
            $v = $p.'HardwareInformation.qwMemorySize'
            if ($p.DriverDesc -eq $gpuName -and $v -and [uint64]$v -gt $vram) { $vram = [uint64]$v }
        }
    }
    if (-not $vram -and $gpu -and $gpu.AdapterRAM) { $vram = [uint64]$gpu.AdapterRAM }
    $vendor = switch -Regex ($gpuName) {
        'NVIDIA|GeForce|Quadro|RTX|GTX' { 'NVIDIA' }
        'AMD|Radeon'                    { 'AMD' }
        'Intel|Arc'                     { 'Intel' }
        default                         { 'Other' }
    }
    $gen = switch -Regex ($gpuName) {
        'RX\s*9\d{3}'                    { 'RDNA4' }
        'RX\s*7\d{3}'                    { 'RDNA3' }
        'RX\s*6\d{3}'                    { 'RDNA2' }
        'Radeon\s*(8\d{2}0S|8\d0M)'      { 'RDNA3.5' }
        'RTX\s*5\d{3}'                   { 'Blackwell' }
        'RTX\s*4\d{3}'                   { 'Ada' }
        'RTX\s*3\d{3}'                   { 'Ampere' }
        'RTX\s*2\d{3}|GTX\s*16\d{2}'     { 'Turing' }
        'Arc\s*B\d{3}'                   { 'Battlemage' }
        'Arc\s*A\d{3}'                   { 'Alchemist' }
        default                          { $vendor }
    }
    $cs = Get-CimInstance Win32_ComputerSystem -ErrorAction SilentlyContinue
    $cpuObj = Get-CimInstance Win32_Processor -ErrorAction SilentlyContinue | Select-Object -First 1
    # Commit limit (RAM + page file, as Windows sizes it now) and whether the page file can grow
    # mid-game: entering the world charges 12-15 GB of commit at once, and a page file that has to
    # grow then stalls the title for seconds (or fails at its cap: a crash).
    $os = Get-CimInstance Win32_OperatingSystem -ErrorAction SilentlyContinue
    $pfAuto = [bool]($cs -and $cs.AutomaticManagedPagefile)
    $pfSettings = @(Get-CimInstance Win32_PageFileSetting -ErrorAction SilentlyContinue)
    $pfGrows = $pfAuto -or [bool]($pfSettings | Where-Object { $_.InitialSize -eq 0 -or $_.InitialSize -lt $_.MaximumSize })
    [pscustomobject]@{
        Vendor    = $vendor
        Gpu       = $gpuName
        Driver    = $driverVer
        Gen       = $gen
        VramGB    = [int][math]::Round($vram / 1GB)
        RamGB     = if ($cs) { [int][math]::Round($cs.TotalPhysicalMemory / 1GB) } else { 16 }
        Threads   = [Environment]::ProcessorCount
        Cpu       = if ($cpuObj) { ([string]$cpuObj.Name).Trim() } else { 'Unknown CPU' }
        CommitLimitGB = if ($os) { [math]::Round(([double]$os.TotalVirtualMemorySize * 1KB) / 1GB, 1) } else { 0 }
        PagefileAuto  = $pfAuto
        PagefileGrows = $pfGrows
    }
}

# The least commit limit (RAM + page file) the logs show a run needs: about 35-38 GB in use at the
# main menu on one PC plus the 12-15 GB entering the world charges, with headroom.
$ThanosMinCommitGB = 48

function Get-ThanosMemoryAdvice {
    param($Hardware)
    $notes = @()
    if (-not $Hardware -or -not $Hardware.PSObject.Properties['CommitLimitGB'] -or $Hardware.CommitLimitGB -le 0) { return $notes }
    if ($Hardware.CommitLimitGB -lt $ThanosMinCommitGB) {
        $need = [math]::Max(0, [math]::Ceiling($ThanosMinCommitGB - $Hardware.RamGB))
        $notes += "PAGE FILE: memory limit is $($Hardware.CommitLimitGB) GB (RAM + page file); runs can need ~$ThanosMinCommitGB GB. Set a fixed page file of at least $need GB (initial = maximum)."
    }
    if ($Hardware.PagefileGrows) {
        $notes += 'PAGE FILE: Windows grows it during play (system managed or initial < maximum): this stalls the game for seconds and can fail at its cap. Set initial = maximum.'
    }
    $notes
}

function Resolve-ThanosCacheRoot {
    param([string]$Path)
    if (-not $Path) { return '' }
    $clean = $Path.Trim().Trim('"')
    if (-not $clean) { return '' }
    try { $full = [IO.Path]::GetFullPath($clean).TrimEnd('\') } catch { $full = $clean.TrimEnd('\') }
    # If the user selected \pipelines or \shaders directly, step up to the cache root
    $leaf = Split-Path -Leaf $full
    if (($leaf -ieq 'pipelines' -or $leaf -ieq 'shaders') -and
        ((Test-Path -LiteralPath (Join-Path $full 'created-pipelines.bin')) -or (Test-Path -LiteralPath (Join-Path (Split-Path -Parent $full) 'shaders')))) {
        return (Split-Path -Parent $full).TrimEnd('\')
    }
    # If the user selected an install folder that has a child \cache with shaders/pipelines, auto-target \cache
    $hasDirect = (Test-Path -LiteralPath (Join-Path $full 'shaders')) -or (Test-Path -LiteralPath (Join-Path $full 'pipelines'))
    if (-not $hasDirect) {
        $nested = Join-Path $full 'cache'
        if ((Test-Path -LiteralPath (Join-Path $nested 'shaders')) -or (Test-Path -LiteralPath (Join-Path $nested 'pipelines'))) {
            return $nested
        }
    }
    return $full
}

function Read-ThanosFileHeader64 {
    param([string]$FilePath)
    if (-not $FilePath -or -not (Test-Path -LiteralPath $FilePath)) { return $null }
    $fs = $null
    try {
        $fs = [IO.File]::Open($FilePath, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite)
        if ($fs.Length -lt 64) { return $null }
        $buf = New-Object byte[] 64
        $n = $fs.Read($buf, 0, 64)
        if ($n -lt 64) { return $null }
        return ([BitConverter]::ToString($buf))
    } catch {
        return $null
    } finally {
        if ($fs) { $fs.Dispose() }
    }
}

function Sync-ThanosAmdDxcCache {
    param(
        [string]$ExternalCacheDir = '',
        [psobject]$Hardware = $null
    )
    $msgs = New-Object System.Collections.Generic.List[string]
    if ($Hardware -and $Hardware.Gpu -notmatch 'AMD|Radeon') { return @() }
    $dxcDir = Join-Path $env:LOCALAPPDATA 'AMD\DxcCache'
    if (-not (Test-Path -LiteralPath $dxcDir)) { return @() }
    if (@(Get-Process -Name 'Thanos Larp' -ErrorAction SilentlyContinue).Count -gt 0) {
        $msgs.Add('AMD DxcCache sync skipped while Thanos Larp.exe is running.')
        return @($msgs)
    }

    $localParcs = @(Get-ChildItem -LiteralPath $dxcDir -File -Filter '*.parc' -ErrorAction SilentlyContinue)
    if ($localParcs.Count -eq 0) { return @() }

    # Group local .parc files by GPU/driver suffix (everything after the first dot: <appHash>.<driver>.<arch>.<flags>.0.parc)
    $bySuffix = @{}
    foreach ($f in $localParcs) {
        $dot = $f.Name.IndexOf('.')
        if ($dot -le 0) { continue }
        $suffix = $f.Name.Substring($dot)
        if (-not $bySuffix.ContainsKey($suffix)) { $bySuffix[$suffix] = New-Object System.Collections.ArrayList }
        [void]$bySuffix[$suffix].Add($f)
    }

    $bkDir = Join-Path $dxcDir '_thanos_backup'
    $extAmdDir = if ($ExternalCacheDir) { Join-Path $ExternalCacheDir 'amd_dxccache' } else { '' }
    $extParcs = @()
    if ($extAmdDir -and (Test-Path -LiteralPath $extAmdDir)) {
        $extParcs = @(Get-ChildItem -LiteralPath $extAmdDir -File -Filter '*.parc' -ErrorAction SilentlyContinue)
    }

    foreach ($suffix in $bySuffix.Keys) {
        # Only target substantial game DxcCache slots (>= 1 MB), never tiny 4 KB desktop app caches
        $group = @($bySuffix[$suffix].ToArray() | Where-Object { $_.Length -ge 1MB })
        if ($group.Count -eq 0) { continue }
        # Most recently written game cache file for this GPU/driver suffix is Thanos Larp.exe's slot
        $active = $group | Sort-Object LastWriteTime -Descending | Select-Object -First 1
        if (-not $active) { continue }
        $activeHdr = Read-ThanosFileHeader64 $active.FullName
        if (-not $activeHdr) { continue }

        # Only transfer from an imported Share Pack's amd_dxccache\ (never duplicate multi-GB local files unnecessarily)
        $bestSrc = $null
        foreach ($ep in $extParcs) {
            $edot = $ep.Name.IndexOf('.')
            if ($edot -le 0) { continue }
            if ($ep.Name.Substring($edot) -ine $suffix) { continue }
            if ($ep.Length -le ($active.Length + 8MB)) { continue }
            $ehdr = Read-ThanosFileHeader64 $ep.FullName
            if ($ehdr -and $ehdr -eq $activeHdr) {
                if (-not $bestSrc -or $ep.Length -gt $bestSrc.Length) { $bestSrc = $ep }
            }
        }

        if ($bestSrc) {
            try {
                New-Item -ItemType Directory -Force -Path $bkDir | Out-Null
                Copy-Item -LiteralPath $active.FullName -Destination (Join-Path $bkDir $active.Name) -Force
                Copy-Item -LiteralPath $bestSrc.FullName -Destination $active.FullName -Force
                $msgs.Add("Transferred verified AMD DxcCache ($(Format-ThanosBytes $bestSrc.Length)) -> $($active.Name) (64-byte header matched).")
            } catch {
                $msgs.Add("AMD DxcCache transfer skipped for $($active.Name): $($_.Exception.Message)")
            }
        }
    }

    if (@($extParcs).Count -gt 0 -and $msgs.Count -eq 0) {
        $msgs.Add('Imported pack contained AMD DxcCache archives for a different GPU/driver — safely skipped (will compile natively).')
    }
    return @($msgs)
}

function Test-FileMagic {
    param([string]$FilePath, [string]$ExpectedAscii)
    if (-not (Test-Path -LiteralPath $FilePath)) { return $false }
    $fi = Get-Item -LiteralPath $FilePath -ErrorAction SilentlyContinue
    if (-not $fi -or $fi.Length -lt $ExpectedAscii.Length) { return $false }
    $fs = [IO.File]::OpenRead($FilePath)
    try {
        $buf = New-Object byte[] $ExpectedAscii.Length
        $read = $fs.Read($buf, 0, $buf.Length)
        if ($read -lt $buf.Length) { return $false }
        return ([Text.Encoding]::ASCII.GetString($buf) -eq $ExpectedAscii)
    } finally {
        $fs.Dispose()
    }
}

if (-not ('ThanosFastScan' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.IO;
public static class ThanosFastScan {
    public static long[] CountTree(string path) {
        long count = 0;
        long bytes = 0;
        if (string.IsNullOrEmpty(path) || !Directory.Exists(path)) return new long[] { 0, 0 };
        var stack = new System.Collections.Generic.Stack<DirectoryInfo>();
        stack.Push(new DirectoryInfo(path));
        while (stack.Count > 0) {
            var cur = stack.Pop();
            try {
                foreach (var f in cur.EnumerateFiles()) {
                    count++;
                    bytes += f.Length;
                }
                foreach (var d in cur.EnumerateDirectories()) {
                    stack.Push(d);
                }
            } catch { }
        }
        return new long[] { count, bytes };
    }
}
'@
}

function Get-FolderStats {
    param([string]$DirPath)
    if (-not $DirPath -or -not (Test-Path -LiteralPath $DirPath)) {
        return [pscustomobject]@{ Count = 0; Bytes = [int64]0 }
    }
    $res = [ThanosFastScan]::CountTree($DirPath)
    [pscustomobject]@{ Count = [int]$res[0]; Bytes = [int64]$res[1] }
}

function Format-ThanosBytes {
    param([int64]$Bytes)
    if ($Bytes -ge 1GB) { return ('{0:N2} GB' -f ($Bytes / 1GB)) }
    if ($Bytes -ge 1MB) { return ('{0:N1} MB' -f ($Bytes / 1MB)) }
    if ($Bytes -ge 1KB) { return ('{0:N0} KB' -f ($Bytes / 1KB)) }
    return "$Bytes B"
}

function Get-ThanosCacheStatus {
    param(
        [string]$CacheDir,
        [psobject]$Hardware,
        [hashtable]$Settings
    )
    $resolved = Resolve-ThanosCacheRoot -Path $CacheDir
    $nestedRedirect = ($CacheDir -and $resolved -and ($resolved -ine $CacheDir.Trim().Trim('"').TrimEnd('\')))

    $exists = ($resolved -and (Test-Path -LiteralPath $resolved))
    $shadersDir   = if ($resolved) { Join-Path $resolved 'shaders' } else { '' }
    $pipelinesDir = if ($resolved) { Join-Path $resolved 'pipelines' } else { '' }
    $blobsDir     = if ($pipelinesDir) { Join-Path $pipelinesDir 'blobs' } else { '' }
    $dstorageDir  = if ($resolved) { Join-Path $resolved 'dstorage' } else { '' }
    $imagesDir    = if ($resolved) { Join-Path $resolved 'images' } else { '' }
    $manifestPath = if ($resolved) { Join-Path $resolved 'thanos-cache-manifest.json' } else { '' }

    $shaderStats = Get-FolderStats $shadersDir
    $blobStats   = Get-FolderStats $blobsDir
    $dsStats     = Get-FolderStats $dstorageDir

    $cpFile = if ($pipelinesDir) { Join-Path $pipelinesDir 'created-pipelines.bin' } else { '' }
    $csFile = if ($pipelinesDir) { Join-Path $pipelinesDir 'created-shaders.bin' } else { '' }
    $dpFile = if ($pipelinesDir) { Join-Path $pipelinesDir 'drawn-pipelines.txt' } else { '' }
    $qpFile = if ($pipelinesDir) { Join-Path $pipelinesDir 'quad-pipelines.txt' } else { '' }

    $cpPresent = $cpFile -and (Test-Path -LiteralPath $cpFile)
    $csPresent = $csFile -and (Test-Path -LiteralPath $csFile)
    $cpValid   = if ($cpPresent) { Test-FileMagic $cpFile 'VICPSOS1' } else { $false }
    $csValid   = if ($csPresent) { Test-FileMagic $csFile 'VICPSHD1' } else { $false }
    $cpBytes   = if ($cpPresent) { (Get-Item -LiteralPath $cpFile).Length } else { [int64]0 }
    $csBytes   = if ($csPresent) { (Get-Item -LiteralPath $csFile).Length } else { [int64]0 }
    $drawnCnt  = if ($dpFile -and (Test-Path -LiteralPath $dpFile)) { @(Get-Content -LiteralPath $dpFile | Where-Object { $_.Trim() }).Count } else { 0 }
    $quadCnt   = if ($qpFile -and (Test-Path -LiteralPath $qpFile)) { @(Get-Content -LiteralPath $qpFile | Where-Object { $_.Trim() }).Count } else { 0 }

    $foreignImgs = @()
    if ($imagesDir -and (Test-Path -LiteralPath $imagesDir)) {
        $foreignImgs = @(Get-ChildItem -LiteralPath $imagesDir -Filter 'larp-image-*.dll' -File -ErrorAction SilentlyContinue)
    }

    $manifest = $null
    if ($manifestPath -and (Test-Path -LiteralPath $manifestPath)) {
        try { $manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json } catch { $manifest = $null }
    }

    $issues = New-Object System.Collections.Generic.List[string]
    $gpuMismatch = $false
    $flagMismatch = $false

    if (-not $exists) {
        $issues.Add('Cache folder does not exist yet (will be created).')
    } else {
        if ($nestedRedirect) { $issues.Add("Selected folder wraps a child \cache directory -> auto-resolved.") }
        if ($cpPresent -and -not $cpValid) { $issues.Add('created-pipelines.bin header invalid (not VICPSOS1).') }
        if ($csPresent -and -not $csValid) { $issues.Add('created-shaders.bin header invalid (not VICPSHD1).') }
        if ($foreignImgs.Count -gt 0) { $issues.Add("$($foreignImgs.Count) foreign larp-image DLL(s) present in images\.") }
        if ($manifest) {
            if ($Hardware -and $manifest.gpu -and ($manifest.gpu -ne $Hardware.Gpu -or $manifest.driverVersion -ne $Hardware.Driver)) {
                if ($blobStats.Count -gt 0) {
                    $gpuMismatch = $true
                    $issues.Add("GPU/driver blobs differ from this PC ($($manifest.gpu) / $($manifest.driverVersion)).")
                }
            }
            if ($Settings -and $Hardware -and $Hardware.Vendor -eq 'AMD' -and $manifest.crashFix -and ($Settings.CrashFix -ne $manifest.crashFix)) {
                $flagMismatch = $true
                $issues.Add("CrashFix setting ($($Settings.CrashFix)) differs from cache manifest ($($manifest.crashFix)).")
            }
        } elseif ($shaderStats.Count -gt 0 -or $cpValid) {
            $issues.Add('No Thanos compatibility manifest yet (run Make Compatible to stamp & verify).')
        }
    }

    $verdict = if (-not $exists -or ($shaderStats.Count -eq 0 -and -not $cpValid -and $blobStats.Count -eq 0)) {
        'EMPTY'
    } elseif ($gpuMismatch -or ($cpPresent -and -not $cpValid) -or ($csPresent -and -not $csValid) -or $foreignImgs.Count -gt 0 -or $flagMismatch) {
        'NEEDS COMPATIBILITY'
    } elseif (-not $manifest) {
        'UNSTAMPED (READY TO VERIFY)'
    } else {
        'COMPATIBLE'
    }

    [pscustomobject]@{
        ResolvedPath   = $resolved
        Exists         = $exists
        Verdict        = $verdict
        ShaderCount    = $shaderStats.Count
        ShaderBytes    = $shaderStats.Bytes
        BlobCount      = $blobStats.Count
        BlobBytes      = $blobStats.Bytes
        DStorageBytes  = $dsStats.Bytes
        PipelinesValid = $cpValid
        PipelinesBytes = $cpBytes
        ShadersBinValid= $csValid
        ShadersBinBytes= $csBytes
        DrawnCount     = $drawnCnt
        QuadCount      = $quadCnt
        ForeignImages  = $foreignImgs.Count
        GpuMismatch    = $gpuMismatch
        FlagMismatch   = $flagMismatch
        Manifest       = $manifest
        Issues         = @($issues)
    }
}

function Repair-ThanosCache {
    param(
        [string]$CacheDir,
        [psobject]$Hardware,
        [hashtable]$Settings,
        [string]$ExePath = '',
        [switch]$ArchiveMismatchedBlobs,
        [switch]$AdoptManifestFlags
    )
    $log = New-Object System.Collections.Generic.List[string]
    $resolved = Resolve-ThanosCacheRoot -Path $CacheDir
    if (-not $resolved) {
        return [pscustomobject]@{ Ok = $false; ResolvedPath = ''; Actions = @('No cache directory specified.'); AdoptedSettings = @{} }
    }

    foreach ($sub in @('', 'shaders', 'pipelines', 'pipelines\blobs', 'dstorage', 'images')) {
        $p = if ($sub) { Join-Path $resolved $sub } else { $resolved }
        if (-not (Test-Path -LiteralPath $p)) {
            New-Item -ItemType Directory -Force -Path $p | Out-Null
            $log.Add("Created directory: $p")
        }
    }

    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $pipelinesDir = Join-Path $resolved 'pipelines'
    $blobsDir     = Join-Path $pipelinesDir 'blobs'
    $imagesDir    = Join-Path $resolved 'images'
    $manifestPath = Join-Path $resolved 'thanos-cache-manifest.json'

    # 1. Validate pipeline binary headers (backup corrupted files instead of deleting)
    foreach ($pair in @(
        @('created-pipelines.bin', 'VICPSOS1'),
        @('created-shaders.bin',   'VICPSHD1')
    )) {
        $fp = Join-Path $pipelinesDir $pair[0]
        if (Test-Path -LiteralPath $fp) {
            if (Test-FileMagic $fp $pair[1]) {
                $log.Add("Verified $($pair[0]) ($($pair[1]) OK).")
            } else {
                $bkDir = Join-Path $pipelinesDir "_corrupt_backup_$stamp"
                New-Item -ItemType Directory -Force -Path $bkDir | Out-Null
                Move-Item -LiteralPath $fp -Destination (Join-Path $bkDir $pair[0]) -Force
                $log.Add("Archived invalid $($pair[0]) to $bkDir (will rebuild cleanly).")
            }
        }
    }

    # 2. Deduplicate and normalize drawn-pipelines.txt & quad-pipelines.txt
    foreach ($txtName in @('drawn-pipelines.txt', 'quad-pipelines.txt')) {
        $tp = Join-Path $pipelinesDir $txtName
        if (Test-Path -LiteralPath $tp) {
            $raw = @(Get-Content -LiteralPath $tp -ErrorAction SilentlyContinue)
            $seen = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
            $clean = New-Object System.Collections.Generic.List[string]
            foreach ($line in $raw) {
                $t = $line.Trim()
                if ($t -and $seen.Add($t)) { $clean.Add($t) }
            }
            if ($clean.Count -ne $raw.Count) {
                $utf8NoBom = New-Object Text.UTF8Encoding($false)
                [IO.File]::WriteAllLines($tp, $clean, $utf8NoBom)
                $log.Add("Normalized $txtName ($($raw.Count) -> $($clean.Count) unique entries).")
            } else {
                $log.Add("Verified $txtName ($($clean.Count) unique entries).")
            }
        }
    }

    # 3. Archive foreign larp-image-*.dll stubs so the runtime builds clean native stubs
    $foreign = @(Get-ChildItem -LiteralPath $imagesDir -Filter 'larp-image-*.dll' -File -ErrorAction SilentlyContinue)
    if ($foreign.Count -gt 0) {
        $imgBk = Join-Path $imagesDir "_archived_foreign_$stamp"
        New-Item -ItemType Directory -Force -Path $imgBk | Out-Null
        foreach ($fi in $foreign) {
            Move-Item -LiteralPath $fi.FullName -Destination (Join-Path $imgBk $fi.Name) -Force
        }
        $log.Add("Archived $($foreign.Count) foreign larp-image DLL(s) into $imgBk.")
    }

    # 3b. Archive foreign Proton/vkd3d-proton blobs-* folders so Windows D3D12 stays clean
    $vkDirs = @(Get-ChildItem -LiteralPath $pipelinesDir -Directory -Filter 'blobs-*' -ErrorAction SilentlyContinue)
    if ($vkDirs.Count -gt 0) {
        $vkBk = Join-Path $pipelinesDir "_archived_vkd3d_$stamp"
        New-Item -ItemType Directory -Force -Path $vkBk | Out-Null
        foreach ($vd in $vkDirs) {
            Move-Item -LiteralPath $vd.FullName -Destination (Join-Path $vkBk $vd.Name) -Force
        }
        $log.Add("Archived $($vkDirs.Count) foreign vkd3d/Proton blob folder(s) into $vkBk.")
    }

    # 3c. Run native binary catalog compaction & torn-record repair when Thanos Larp.exe is available
    if ($ExePath -and (Test-Path -LiteralPath $ExePath) -and (Test-Path -LiteralPath (Join-Path $pipelinesDir 'created-pipelines.bin'))) {
        try {
            $oldLog = $env:THANOS_LOG
            $env:THANOS_LOG = 'error'
            $adaptOut = & $ExePath adapt-cache --cache $resolved 2>$null
            if ($null -eq $oldLog) { Remove-Item env:THANOS_LOG -ErrorAction SilentlyContinue } else { $env:THANOS_LOG = $oldLog }
            foreach ($line in @($adaptOut)) {
                if ($line -and $line.ToString().Trim()) { $log.Add($line.ToString().Trim()) }
            }
        } catch {
            $log.Add("Catalog adapt skipped: $($_.Exception.Message)")
        }
    }

    # 4. Read existing manifest (if imported from another PC / friend)
    $existingManifest = $null
    if (Test-Path -LiteralPath $manifestPath) {
        try { $existingManifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json } catch { $existingManifest = $null }
    }

    $adopted = @{}
    if ($existingManifest -and $AdoptManifestFlags -and $Hardware -and $Hardware.Vendor -eq 'AMD') {
        if ($existingManifest.crashFix -and $Settings -and ($Settings.CrashFix -ne $existingManifest.crashFix)) {
            $adopted['CrashFix'] = [string]$existingManifest.crashFix
            $log.Add("Aligned CrashFix -> $($existingManifest.crashFix) to match imported AMD shader cache keys.")
        }
    }

    # 5. Handle GPU/driver-mismatched PSO blobs safely (keep all translated shaders & pipeline recipes!)
    $blobStats = Get-FolderStats $blobsDir
    if ($ArchiveMismatchedBlobs -and $blobStats.Count -gt 0 -and $existingManifest -and $Hardware) {
        $diffGpu = ($existingManifest.gpu -and $existingManifest.gpu -ne $Hardware.Gpu)
        $diffDrv = ($existingManifest.driverVersion -and $existingManifest.driverVersion -ne $Hardware.Driver)
        if ($diffGpu -or $diffDrv) {
            $blobBk = Join-Path $pipelinesDir "blobs_other_gpu_$stamp"
            Move-Item -LiteralPath $blobsDir -Destination $blobBk -Force
            New-Item -ItemType Directory -Force -Path $blobsDir | Out-Null
            $log.Add("Archived $($blobStats.Count) foreign GPU PSO blobs to $blobBk (kept 100% of translated shaders & recipes).")
        }
    }

    # 5b. Auto-adopt larger same-GPU/driver AMD DxcCache archives if present locally
    foreach ($m in (Sync-ThanosAmdDxcCache -Hardware $Hardware)) { $log.Add($m) }

    # 6. Stamp updated Thanos Larp compatibility manifest
    $shaderStats = Get-FolderStats (Join-Path $resolved 'shaders')
    $finalBlobs  = Get-FolderStats $blobsDir
    $effCrashFix = if ($adopted.ContainsKey('CrashFix')) { $adopted['CrashFix'] } elseif ($Settings) { [string]$Settings.CrashFix } else { 'Auto' }
    $effConsole  = if ($Settings) { [string]$Settings.Console } else { 'Series X' }
    $manifestObj = [ordered]@{
        schema        = 1
        launcher      = 'Thanos Larp'
        engine        = 'Thanos Larp 0.1.0'
        vendor        = if ($Hardware) { $Hardware.Vendor } else { 'Other' }
        gpu           = if ($Hardware) { $Hardware.Gpu } else { 'Unknown' }
        gpuGen        = if ($Hardware) { $Hardware.Gen } else { 'Other' }
        driverVersion = if ($Hardware) { $Hardware.Driver } else { 'unknown' }
        crashFix      = if ($Hardware -and $Hardware.Vendor -eq 'AMD') { $effCrashFix } else { 'N/A (non-AMD)' }
        console       = $effConsole
        shaderFiles   = $shaderStats.Count
        blobFiles     = $finalBlobs.Count
        portable      = ($finalBlobs.Count -eq 0)
        updatedUtc    = (Get-Date).ToUniversalTime().ToString('o')
    }
    $manifestObj | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $manifestPath -Encoding UTF8
    $log.Add("Wrote compatibility manifest: $manifestPath")

    [pscustomobject]@{
        Ok              = $true
        ResolvedPath    = $resolved
        Actions         = @($log)
        AdoptedSettings = $adopted
    }
}

function Export-ThanosShareableCache {
    param(
        [string]$SourceCache,
        [string]$DestDir,
        [psobject]$Hardware,
        [hashtable]$Settings,
        [switch]$IncludeBlobs,
        [switch]$IncludeDStorage
    )
    $src = Resolve-ThanosCacheRoot -Path $SourceCache
    if (-not $src -or -not (Test-Path -LiteralPath $src)) {
        return [pscustomobject]@{ Ok = $false; Message = 'Source cache folder does not exist.' }
    }
    if (-not $DestDir) {
        return [pscustomobject]@{ Ok = $false; Message = 'Destination folder not selected.' }
    }
    $dst = [IO.Path]::GetFullPath($DestDir.Trim().Trim('"')).TrimEnd('\')
    if ($dst -ieq $src) {
        return [pscustomobject]@{ Ok = $false; Message = 'Destination cannot be the same folder as the active cache.' }
    }

    New-Item -ItemType Directory -Force -Path $dst, (Join-Path $dst 'shaders'), (Join-Path $dst 'pipelines') | Out-Null

    # Copy translated shaders
    $srcShaders = Join-Path $src 'shaders'
    if (Test-Path -LiteralPath $srcShaders) {
        $p = Start-Process robocopy -ArgumentList "`"$srcShaders`"", "`"$(Join-Path $dst 'shaders')`"", '/E', '/XO', '/MT:8', '/R:1', '/W:1', '/NFL', '/NDL', '/NJH', '/NJS' -NoNewWindow -PassThru -Wait
        if ($p.ExitCode -ge 8) { return [pscustomobject]@{ Ok = $false; Message = "robocopy shaders failed (exit $($p.ExitCode))." } }
    }

    # Copy portable pipeline lists
    $srcPipe = Join-Path $src 'pipelines'
    $dstPipe = Join-Path $dst 'pipelines'
    foreach ($f in @('created-pipelines.bin', 'created-shaders.bin', 'drawn-pipelines.txt', 'quad-pipelines.txt')) {
        $sf = Join-Path $srcPipe $f
        if (Test-Path -LiteralPath $sf) {
            Copy-Item -LiteralPath $sf -Destination (Join-Path $dstPipe $f) -Force
        }
    }

    if ($IncludeBlobs -and (Test-Path -LiteralPath (Join-Path $srcPipe 'blobs'))) {
        $p = Start-Process robocopy -ArgumentList "`"$(Join-Path $srcPipe 'blobs')`"", "`"$(Join-Path $dstPipe 'blobs')`"", '/E', '/XO', '/MT:8', '/R:1', '/W:1', '/NFL', '/NDL', '/NJH', '/NJS' -NoNewWindow -PassThru -Wait
        if ($p.ExitCode -ge 8) { return [pscustomobject]@{ Ok = $false; Message = "robocopy blobs failed (exit $($p.ExitCode))." } }
        # On AMD GPUs, also export verified DxcCache .parc archives so friends with the same GPU + driver skip compiling!
        if ($Hardware -and $Hardware.Gpu -match 'AMD|Radeon') {
            $dxcDir = Join-Path $env:LOCALAPPDATA 'AMD\DxcCache'
            if (Test-Path -LiteralPath $dxcDir) {
                $largeParcs = @(Get-ChildItem -LiteralPath $dxcDir -File -Filter '*.parc' -ErrorAction SilentlyContinue | Where-Object { $_.Length -ge 32MB })
                if ($largeParcs.Count -gt 0) {
                    $dstAmd = Join-Path $dst 'amd_dxccache'
                    New-Item -ItemType Directory -Force -Path $dstAmd | Out-Null
                    $bySuffix = @{}
                    foreach ($lp in $largeParcs) {
                        $dot = $lp.Name.IndexOf('.')
                        if ($dot -le 0) { continue }
                        $suf = $lp.Name.Substring($dot)
                        if (-not $bySuffix.ContainsKey($suf) -or $lp.LastWriteTime -gt $bySuffix[$suf].LastWriteTime) {
                            $bySuffix[$suf] = $lp
                        }
                    }
                    foreach ($pick in $bySuffix.Values) {
                        Copy-Item -LiteralPath $pick.FullName -Destination (Join-Path $dstAmd $pick.Name) -Force -ErrorAction SilentlyContinue
                    }
                }
            }
        }
    }

    if ($IncludeDStorage -and (Test-Path -LiteralPath (Join-Path $src 'dstorage'))) {
        $p = Start-Process robocopy -ArgumentList "`"$(Join-Path $src 'dstorage')`"", "`"$(Join-Path $dst 'dstorage')`"", '/E', '/XO', '/MT:8', '/R:1', '/W:1', '/NFL', '/NDL', '/NJH', '/NJS' -NoNewWindow -PassThru -Wait
        if ($p.ExitCode -ge 8) { return [pscustomobject]@{ Ok = $false; Message = "robocopy dstorage failed (exit $($p.ExitCode))." } }
    }

    # Stamp shareable manifest
    $shaderStats = Get-FolderStats (Join-Path $dst 'shaders')
    $blobStats   = Get-FolderStats (Join-Path $dstPipe 'blobs')
    $manifestObj = [ordered]@{
        schema        = 1
        launcher      = 'Thanos Larp'
        engine        = 'Thanos Larp 0.1.0'
        vendor        = if ($Hardware) { $Hardware.Vendor } else { 'Other' }
        gpu           = if ($Hardware) { $Hardware.Gpu } else { 'Unknown' }
        gpuGen        = if ($Hardware) { $Hardware.Gen } else { 'Other' }
        driverVersion = if ($Hardware) { $Hardware.Driver } else { 'unknown' }
        crashFix      = if ($Hardware -and $Hardware.Vendor -eq 'AMD' -and $Settings) { [string]$Settings.CrashFix } else { 'N/A (non-AMD)' }
        console       = if ($Settings) { [string]$Settings.Console } else { 'Series X' }
        shaderFiles   = $shaderStats.Count
        blobFiles     = $blobStats.Count
        portable      = (-not $IncludeBlobs)
        updatedUtc    = (Get-Date).ToUniversalTime().ToString('o')
    }
    $manifestObj | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $dst 'thanos-cache-manifest.json') -Encoding UTF8

    $modeLabel = if ($IncludeBlobs) { 'Full Cache' } else { 'Portable Share Pack' }
    return [pscustomobject]@{
        Ok      = $true
        Message = "Exported $modeLabel to $dst ($($shaderStats.Count) shaders, $(Format-ThanosBytes $shaderStats.Bytes))."
    }
}

function Sync-ThanosLocalAppDataCache {
    param([string]$TargetCache)
    $primary = Join-Path $env:LOCALAPPDATA 'Thanos Larp\cache'
    $src = if (Test-Path -LiteralPath $primary) { $primary } else { $null }
    $dst = Resolve-ThanosCacheRoot -Path $TargetCache
    if (-not $src) {
        return [pscustomobject]@{ Ok = $false; Message = "No local AppData cache folder found." }
    }
    if (-not $dst) {
        return [pscustomobject]@{ Ok = $false; Message = "Target cache folder is empty." }
    }
    if ($src.TrimEnd('\') -ieq $dst.TrimEnd('\')) {
        return [pscustomobject]@{ Ok = $true; Message = "Active cache is already $src." }
    }
    New-Item -ItemType Directory -Force -Path $dst | Out-Null
    $p = Start-Process robocopy -ArgumentList "`"$src`"", "`"$dst`"", '/E', '/XO', '/MT:8', '/R:1', '/W:1', '/NFL', '/NDL', '/NJH', '/NJS' -NoNewWindow -PassThru -Wait
    if ($p.ExitCode -ge 8) {
        return [pscustomobject]@{ Ok = $false; Message = "Sync failed (robocopy exit $($p.ExitCode))." }
    }
    return [pscustomobject]@{ Ok = $true; Message = "Synced missing cache files from $src -> $dst." }
}

function Import-ThanosExternalCache {
    param(
        [string]$SourceDir,
        [string]$TargetCache,
        [string]$ExePath,
        [psobject]$Hardware,
        [hashtable]$Settings
    )
    $src = Resolve-ThanosCacheRoot -Path $SourceDir
    $dst = Resolve-ThanosCacheRoot -Path $TargetCache
    if (-not $src -or -not (Test-Path -LiteralPath $src)) {
        return [pscustomobject]@{ Ok = $false; Message = 'Selected source cache folder does not exist.'; Actions = @() }
    }
    if (-not $dst) {
        return [pscustomobject]@{ Ok = $false; Message = 'Active cache folder is not set.'; Actions = @() }
    }
    if ($src -ieq $dst) {
        return [pscustomobject]@{ Ok = $false; Message = 'Source folder is already your active cache. Use Make Compatible or Precompile instead.'; Actions = @() }
    }
    New-Item -ItemType Directory -Force -Path $dst, (Join-Path $dst 'shaders'), (Join-Path $dst 'pipelines') | Out-Null
    $actions = New-Object System.Collections.Generic.List[string]

    # 1. Copy any missing translated shaders from external cache
    $srcShaders = Join-Path $src 'shaders'
    if (Test-Path -LiteralPath $srcShaders) {
        $p = Start-Process robocopy -ArgumentList "`"$srcShaders`"", "`"$(Join-Path $dst 'shaders')`"", '/E', '/XO', '/MT:8', '/R:1', '/W:1', '/NFL', '/NDL', '/NJH', '/NJS' -NoNewWindow -PassThru -Wait
        if ($p.ExitCode -ge 8) {
            return [pscustomobject]@{ Ok = $false; Message = "Failed copying translated shaders (robocopy exit $($p.ExitCode))."; Actions = @($actions) }
        }
        $actions.Add("Merged translated shaders from $srcShaders.")
    }

    # 2. Union-merge pipeline catalogs & shader containers natively (zero duplicates, handles any size)
    if ($ExePath -and (Test-Path -LiteralPath $ExePath)) {
        $oldLog = $env:THANOS_LOG
        $env:THANOS_LOG = 'error'
        $out = & $ExePath adapt-cache --cache $dst --merge-from $src 2>&1
        $code = $LASTEXITCODE
        if ($null -eq $oldLog) { Remove-Item env:THANOS_LOG -ErrorAction SilentlyContinue } else { $env:THANOS_LOG = $oldLog }
        if ($code -ne 0) {
            return [pscustomobject]@{ Ok = $false; Message = "Cache merge failed: $($out -join ' ')"; Actions = @($actions) }
        }
        foreach ($line in @($out)) {
            $t = $line.ToString().Trim()
            if ($t) { $actions.Add($t) }
        }
    }

    # 2b. Transfer matching AMD DxcCache archives if present & 64-byte header matches this GPU/driver
    foreach ($m in (Sync-ThanosAmdDxcCache -ExternalCacheDir $src -Hardware $Hardware)) {
        $actions.Add($m)
    }

    # 3. Run full compatibility verification & stamp manifest for this PC
    $rep = Repair-ThanosCache -CacheDir $dst -Hardware $Hardware -Settings $Settings -ArchiveMismatchedBlobs
    foreach ($a in $rep.Actions) { $actions.Add($a) }

    return [pscustomobject]@{
        Ok      = $true
        Message = ($actions -join "`n")
        Actions = @($actions)
    }
}

function Get-ThanosLaunchSpec {
    param(
        [psobject]$Hardware,
        [hashtable]$Settings,
        [string]$RootDir
    )
    $prof = if ($Settings.Profile -ne 'Auto') { $Settings.Profile } elseif ($Hardware.VramGB -lt 12 -or $Hardware.RamGB -lt 24) { 'Low end' } else { 'High end' }
    $low = ($prof -eq 'Low end')

    $gameKeys = @(
        'texture_detail', 'lod_scale', 'grass_lod', 'small_cull_threshold', 'volumetrics_quality',
        'directional_shadow_quality', 'reflection_quality', 'particle_quality', 'hair_gpu_memory_budget',
        'texture_streaming_quality', 'rt_directional_shadows', 'rt_local_shadows', 'rt_lod_light_shadows',
        'rt_dynamic_shadows', 'bvh_quality', 'global_illumination_quality', 'motion_blur',
        'upscaler_sharpening', 'manual_mip_bias', 'taa', 'language',
        'tex_lod_scale_lod', 'tex_lod_scale_slod1', 'tex_lod_scale_slod2', 'tex_lod_scale_slod3', 'tex_lod_scale_slod4',
        'imposter_quality'
    )
    $lowGame = @{
        texture_detail              = '1 level down'
        lod_scale                   = '0.5'
        grass_lod                   = '0.25'
        small_cull_threshold        = '2'
        volumetrics_quality         = 'low'
        directional_shadow_quality  = 'low'
        reflection_quality          = 'low'
        particle_quality            = 'low'
        hair_gpu_memory_budget      = 'low'
        texture_streaming_quality   = 'low'
        global_illumination_quality = 'medium'
    }
    $game = [ordered]@{}
    foreach ($k in $gameKeys) {
        $game[$k] = if ($low -and $lowGame.ContainsKey($k)) { $lowGame[$k] } else { 'default' }
    }
    # Apply distant-only LOD/cull savings without degrading near detail or 1%/0.1% lows
    $distantMode = if ($Settings.Contains('DistantDetail')) { [string]$Settings.DistantDetail } else { 'Profile Default' }
    $distantMap = switch ($distantMode) {
        'Balanced (Far LODs)' {
            @{
                small_cull_threshold  = '0.5'
                rt_lod_light_shadows  = 'off'
                tex_lod_scale_lod     = '0.5'
                imposter_quality      = 'medium'
            }
        }
        'Performance (Far LODs)' {
            @{
                lod_scale             = '0.75'
                grass_lod             = '0.5'
                small_cull_threshold  = '1'
                rt_lod_light_shadows  = 'off'
                tex_lod_scale_lod     = '0.5'
                tex_lod_scale_slod1   = '1'
                tex_lod_scale_slod2   = '2'
                tex_lod_scale_slod3   = '4'
                tex_lod_scale_slod4   = '8'
                imposter_quality      = 'low'
            }
        }
        default { @{} }
    }
    foreach ($dk in $distantMap.Keys) {
        if (-not $low -or -not $lowGame.ContainsKey($dk)) {
            $game[$dk] = $distantMap[$dk]
        }
    }
    foreach ($k in @($Settings.Keys)) {
        if ($k -like 'D_*' -and $Settings[$k] -and $Settings[$k] -ne 'Profile') {
            $game[$k.Substring(2)] = [string]$Settings[$k]
        }
    }
    # Keep TAA at default to avoid black/blurry FSR frames seen in 06.14
    $game['taa'] = 'default'

    $pick = {
        param($v, $hi, $lo)
        if ($v -eq 'Profile') { if ($low) { $lo } else { $hi } } else { $v }
    }

    $e = [ordered]@{}
    $vendor  = if ($Hardware -and $Hardware.PSObject.Properties['Vendor']) { [string]$Hardware.Vendor } else { 'Other' }
    $isAmd   = ($vendor -eq 'AMD')
    $isNv    = ($vendor -eq 'NVIDIA')
    $isIntel = ($vendor -eq 'Intel')
    $hasDlss = Test-Path -LiteralPath (Join-Path $RootDir 'bin\dlss\nvngx_dlss.dll')
    $autoUp  = if ($isNv -and $hasDlss) { 'DLSS' } elseif ($isIntel) { 'XeSS' } else { 'FSR' }

    $console = & $pick $Settings.Console 'Series X' 'Series S'
    $rate    = & $pick $Settings.FrameRate '60' '60'
    $res     = & $pick $Settings.Resolution '1080p' '1080p'
    $up      = if ($Settings.Upscaler -in 'Auto', 'Profile') { $autoUp } else { [string]$Settings.Upscaler }
    if ($up -eq 'DLSS' -and -not $isNv) { $up = 'FSR' }
    $uq      = & $pick $Settings.UpscaleQuality 'Quality' 'Performance'

    $fg30 = ($rate -eq '30 game, 60 shown')
    # Write interactive picture/performance settings to data\<TitleId>\settings.ini
    # instead of locking them with THANOS_* env vars so they stay live-editable in F3!
    $game['frame_rate'] = if ($rate -eq 'Uncapped') { '0' } elseif ($fg30) { '30' } else { $rate }
    # '30 game, 60 shown' needs a generator: DLSS on NVIDIA, XeSS everywhere else. XeSS frame
    # generation runs on Radeon RX 5000+ and GeForce GTX 10+ since XeSS SDK 2.1 (the launcher fetches
    # SDK 3.0.2 at launch, FSR if that fails); its latency library (XeLL) takes Anti-Lag 2's place.
    $fgPick = if ($fg30 -and $Settings.FrameGen -eq 'Off') {
        if ($isNv) { 'DLSS 2x' } else { 'XeSS 2x' }
    } else {
        [string]$Settings.FrameGen
    }
    if ($fgPick -like 'DLSS*' -and -not $isNv) { $fgPick = 'FSR 2x' }
    # XeSS multi-frame generation (3x/4x) is Intel Arc only: 2x on other cards (the SDK caps it there).
    $xessCapped = ($fgPick -match '^XeSS [34]x$') -and -not $isIntel
    if ($xessCapped) { $fgPick = 'XeSS 2x' }

    if ($res -ne 'Game') {
        $game['resolution'] = switch ($res) {
            '4K'    { '3840x2160' }
            '1440p' { '2560x1440' }
            '936p'  { '1664x936' }
            '720p'  { '1280x720' }
            default { '1920x1080' }
        }
    } else {
        $game['resolution'] = 'default'
    }

    $uwSize = $null
    $uwStretch = $false
    $uwMode = if ($Settings.Contains('Ultrawide')) { [string]$Settings.Ultrawide } else { 'Off' }
    if ($uwMode -and $uwMode -ne 'Off') {
        if ($uwMode -like 'Fill*') {
            $uwStretch = $true
        } elseif ($uwMode -like 'Auto*') {
            try {
                $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
                if ($b.Height -gt 0 -and ($b.Width / [double]$b.Height) -gt 1.85) {
                    $uwSize = "$($b.Width)x$($b.Height)"
                }
            } catch { }
        } elseif ($uwMode -match '^(\d+x\d+)\b') {
            $uwSize = $Matches[1]
        } else {
            $uwStretch = $true
        }
    }
    $uwModDll = Join-Path $RootDir 'ultrawide\ultrawide-mod.dll'
    # Sizes the layer outputs natively (game build 1.0.2.1; larp 1.3.0's native ultrawide output):
    # the swap chain, the display mode and the UI pool are made at that size, the UI stays 16:9 in the middle.
    $uwNative = @('2560x1080', '3440x1440', '3840x1080', '3840x1200', '3840x1600', '5120x1440')
    if ($uwSize -and (Test-Path -LiteralPath $uwModDll)) {
        $e['THANOS_ULTRAWIDE_DLL'] = $uwModDll
        $res = "$uwSize ultrawide"
    } elseif ($uwSize -and ($uwNative -contains $uwSize)) {
        $game['resolution'] = $uwSize
        $res = "$uwSize native ultrawide"
    } elseif ($uwStretch -or $uwSize) {
        $e['THANOS_STRETCH'] = '1'
        $res = if ($uwSize) { "$res (UW Stretch $uwSize)" } else { "$res (UW Stretch)" }
    }

    if ($up -in 'FSR', 'DLSS', 'XeSS') {
        $game['upscaler'] = $up.ToLowerInvariant()
        if ($uq -ne 'Game') {
            $game['upscaler_mode'] = switch ($uq) {
                'Native'   { 'native' }
                'Quality'  { 'quality' }
                'Balanced' { 'balanced' }
                default    { 'performance' }
            }
        }
    } else {
        $game['upscaler'] = 'off'
    }
    if ($up -eq 'Off') { $game['scaling_mode'] = '1/1' }

    if ($fgPick -ne 'Off' -and $game['upscaler'] -notin 'fsr', 'dlss', 'xess') {
        $native = ($up -eq 'Off')
        $game['upscaler'] = $autoUp.ToLowerInvariant()
        $up = $autoUp
        if ($native) { $game['upscaler_mode'] = 'native'; $uq = 'Native' }
    }
    if ($fgPick -eq 'Off') { $game['frame_generation'] = 'off' }
    if ($fgPick -eq 'FSR 2x') {
        $game['frame_generation'] = '2x'
        $game['frame_generator']  = 'fsr'
    } elseif ($fgPick -match '^DLSS (\d)x$') {
        $game['frame_generation'] = "$($Matches[1])x"
        $game['frame_generator']  = 'dlss'
    } elseif ($fgPick -match '^XeSS (\d)x$') {
        $game['frame_generation'] = "$($Matches[1])x"
        $game['frame_generator']  = 'xess'
        $e['THANOS_XESS_FG']      = $Matches[1]
    }
    if ($isAmd -and $fgPick -notlike 'XeSS*') { $e['THANOS_FSR_FG_PROXY'] = '1' }

    $e['THANOS_DISPLAY_MODE'] = ([string]$Settings.Window).ToLowerInvariant()
    $game['borderless'] = if ($Settings.Window -eq 'Windowed') { 'off' } else { 'on' }
    # The Ultimate edition's upgrade and its add-on pack are owned unless the toggle is Off (saves made with their
    # items need them: makeup came out black, ammo and autosave broke without). Off = standard edition.
    if ($Settings.Contains('Ultimate') -and $Settings.Ultimate -eq 'Off') { $e['THANOS_OWNED_ADDONS'] = '0' }
    $e['THANOS_CONTROLS'] = switch ($Settings.Controls) {
        'Mouse and keyboard' { 'mnk' }
        'Controller only'    { 'pad' }
        default              { 'auto' }
    }
    if ($Settings.Controls -eq 'Controller only') { $e['THANOS_MNK'] = '0' }
    $effectivePrompts = $Settings.Prompts
    if ($Settings.Controls -eq 'Controller only' -and $effectivePrompts -eq 'Keyboard') {
        $effectivePrompts = 'Xbox'
    }
    switch ($effectivePrompts) {
        'Keyboard'    { $e['THANOS_PROMPTS'] = 'keys' }
        'PlayStation' { $e['THANOS_PROMPTS'] = 'playstation' }
        'Xbox'        { $e['THANOS_PROMPTS'] = 'xbox' }
        # 'Auto (active control scheme)' (or 'Auto' from older launchers): icons follow the device used last.
        default       { $e['THANOS_PROMPTS'] = 'auto' }
    }
    if ($Settings.Contains('VehicleAutoCenter')) {
        $e['THANOS_VEHICLE_AUTO_CENTER'] = switch ($Settings.VehicleAutoCenter) {
            'Auto (1.5s)' { 'auto' }
            'On'          { 'on' }
            default       { 'off' }
        }
    } else {
        $e['THANOS_VEHICLE_AUTO_CENTER'] = 'off'
    }

    # Vendor-aware Low Latency: Anti-Lag 2 on AMD (paired natively with AMD's FSR FG proxy swap chain),
    # NVIDIA Reflex on NVIDIA, safe no-op on Intel
    if ($Settings.AntiLag -eq 'On') {
        if ($isAmd) {
            $e['THANOS_ANTILAG2']    = '1'
            # Anti-Lag 2 pauses while frames are generated and works whenever frame generation is off:
            # paired with FSR FG it held 20-180 ms of each frame in every lock-up of the logs analysed
            # (17 fps and 5 fps). 'AntiLagWithFG=On' in Thanos Larp.ini pairs them again; the exe's
            # safety switch then watches the holds (THANOS_ANTILAG2_FG_MAX_SHARE).
            $e['THANOS_ANTILAG2_FG'] = if ($Settings.Contains('AntiLagWithFG') -and $Settings.AntiLagWithFG -eq 'On') { '1' } else { '0' }
            $game['reflex']          = 'on'
        }
        elseif ($isNv) { $game['reflex'] = 'on' }
    } else {
        if ($isAmd -or $isNv) { $game['reflex'] = 'off' }
    }

    # AMD-only wave-uniform & RDNA2 mesh crash fixes (never applied to NVIDIA or Intel GPUs!)
    # Auto: the exe turns the heap fixes on for RX 6000, RX 7000 and RX 9000 itself (v5.5.2); exact mesh
    # counts (THANOS_MESH_COUNTS) go on here for the same cards: their crash logs show the device lost in
    # indirect mesh draws with a page fault outside every resource, the fault exact counts are made for.
    if ($isAmd) {
        if ($Settings.CrashFix -eq 'On (all AMD cards)') { $e['THANOS_HEAP_FIRST_LANE'] = '1'; $e['THANOS_HEAP_NONUNIFORM'] = 'on' }
        elseif ($Settings.CrashFix -eq 'Off') { $e['THANOS_HEAP_FIRST_LANE'] = '0'; $e['THANOS_HEAP_NONUNIFORM'] = 'off' }
        if ($Settings.CrashFix -ne 'Off' -and ($Hardware.Gen -in @('RDNA2','RDNA3','RDNA4') -or $Settings.CrashFix -eq 'On (all AMD cards)')) {
            $e['THANOS_MESH_COUNTS'] = 'exact'
        }
    }

    if ($Settings.CrashData -eq 'On')     { $e['THANOS_D3D12_DRED']      = '1' }
    if ($Settings.Overlay -eq 'On')       { $e['THANOS_PERF_OVERLAY']    = '1' }
    if ($Settings.Compile -like 'Smooth*') {
        $e['THANOS_PIPELINE_SMOOTH'] = '1'
        if ($Settings.Compile -eq 'Smooth (4 ms)') { $e['THANOS_PIPELINE_WAIT_MS'] = '4' }
    }
    $game['fsr_version'] = if ($Settings.Contains('FsrVersion') -and $Settings.FsrVersion -eq 'FSR 3.1') {
        '3.1'
    } elseif ($Settings.Contains('FsrVersion') -and $Settings.FsrVersion -eq 'FSR 4') {
        '4'
    } else {
        'auto'
    }
    $game['swap_buffers'] = if ($Settings.Contains('SwapBuffers') -and $Settings.SwapBuffers -like '2*') {
        '2'
    } elseif ($Settings.Contains('SwapBuffers') -and $Settings.SwapBuffers -like '3*') {
        '3'
    } else {
        'auto'
    }
    if ($Settings.Contains('BufferAhead')) {
        if ($Settings.BufferAhead -eq 'On') { $e['THANOS_BUFFER_AHEAD'] = '1' }
        elseif ($Settings.BufferAhead -eq 'Measure') { $e['THANOS_BUFFER_AHEAD'] = 'report' }
    }
    if ($Settings.Contains('SendAsPrepared')) {
        if ($Settings.SendAsPrepared -eq 'On') { $e['THANOS_SEND_AS_PREPARED'] = '1' }
        elseif ($Settings.SendAsPrepared -eq 'Measure') { $e['THANOS_SEND_AS_PREPARED'] = 'report' }
    }
    $game['fsr_fg_version'] = if ($Settings.Contains('FsrFgVersion') -and $Settings.FsrFgVersion -in '3.1', '4.0') {
        $Settings.FsrFgVersion
    } elseif ($fgPick -eq 'FSR 2x') {
        # Default to FSR 3.1 FG so fgcar moving-car and shadow de-ghosting runs unless 4.0 is picked explicitly
        '3.1'
    } else {
        'auto'
    }
    if ($Settings.Contains('WaveLanes')) {
        if ($Settings.WaveLanes -in '32', '64') { $e['THANOS_HOST_MAX_WAVE'] = $Settings.WaveLanes }
    }
    if ($Settings.Contains('PreloadThreads')) {
        switch ($Settings.PreloadThreads) {
            'Max'             { $e['THANOS_PRELOAD_THREADS'] = 'max' }
            'High (3/4 CPU)'  { $e['THANOS_PRELOAD_THREADS'] = 'high' }
            'Medium (1/2 CPU)'{ $e['THANOS_PRELOAD_THREADS'] = 'medium' }
            'Low (1/4 CPU)'   { $e['THANOS_PRELOAD_THREADS'] = 'low' }
        }
    }
    if ($Settings.Contains('CpuCores')) {
        if ($Settings.CpuCores -like 'Free*') { $e['THANOS_CORES'] = 'free' }
        elseif ($Settings.CpuCores -eq 'Title') { $e['THANOS_CORES'] = 'title' }
    }
    if ($Settings.Contains('KeepDrawn') -and $Settings.KeepDrawn -eq 'Off') {
        $e['THANOS_KEEP_DRAWN_PIPELINES'] = '0'
    }
    if ($Settings.Contains('KeepDrawn') -and $Settings.KeepDrawn -like 'All*') {
        $e['THANOS_PIPELINE_KEEP_ALL'] = '1'
    }
    if ($game.Contains('language') -and $game['language'] -and $game['language'] -ne 'default') {
        $e['THANOS_LANGUAGE'] = $game['language']
    }
    $game['first_person'] = if ($Settings.FirstPerson -eq 'On') { 'on' } else { 'off' }

    # High-RAM & Performance switches
    $game['even_pacing']           = if ($Settings.EvenPacing -eq 'Off') { 'off' } else { 'on' }
    # High-RAM residency only with 40 GB of RAM or more: below that it keeps caches 20 s and trims them
    # only under 2 GB of commit headroom, and the logs show PCs near out-of-memory with it on.
    $highRam = ($Settings.HighRamPerf -ne 'Off') -and ($Hardware.RamGB -ge 40)
    $e['THANOS_OPT_HIGH_RAM_PERF'] = if ($highRam) { '1' } else { '0' }
    $e['THANOS_FEED_DIRECT']       = if ($Settings.Contains('DirectFeed') -and $Settings.DirectFeed -eq 'Off') { '0' } else { '1' }
    $e['THANOS_ASYNC_SAVES']       = if ($Settings.Contains('AsyncSaves') -and $Settings.AsyncSaves -eq 'Off') { '0' } else { '1' }
    $game['close_recover']         = if ($Settings.CloseRecover -eq 'Off') { 'off' } else { 'on' }
    if ($Settings.Contains('EffectsPreset') -and $Settings.EffectsPreset -and $Settings.EffectsPreset -ne 'Off') {
        $e['THANOS_EFFECTS_PRESET'] = $Settings.EffectsPreset.ToLowerInvariant()
    }
    if ($Settings.Contains('LightingPreset') -and $Settings.LightingPreset -and $Settings.LightingPreset -ne 'Off') {
        $e['THANOS_LIGHTING_PRESET'] = $Settings.LightingPreset.ToLowerInvariant()
    }
    $vig = if ($Settings.Contains('Vignette') -and $Settings.Vignette -eq 'Off') { 'off' } else { 'on' }
    $dof = if ($Settings.Contains('DepthOfField') -and $Settings.DepthOfField -eq 'Off') { 'off' } else { 'on' }
    $game['vignette']       = $vig
    $game['depth_of_field'] = $dof
    $e['THANOS_VIGNETTE']   = $vig
    $e['THANOS_DOF']        = $dof

    $game['anisotropy'] = if ($Settings.Anisotropy -and $Settings.Anisotropy -ne 'Game Default' -and $Settings.Anisotropy -match '^(\d+)') {
        $Matches[1]
    } else {
        'default'
    }

    if ($Settings.DStorageStagingMB -match '^\d+$') {
        $e['THANOS_DSTORAGE_STAGING_MB'] = $Settings.DStorageStagingMB
    }
    if ($Settings.KeptMipMB -match '^\d+$') {
        $e['THANOS_KEPT_MIP_MB'] = $Settings.KeptMipMB
    } elseif ($console -eq 'Series S') {
        $e['THANOS_KEPT_MIP_MB'] = '128'
    } else {
        $e['THANOS_KEPT_MIP_MB'] = $(if ($Hardware.RamGB -ge 24) { '1024' } else { '512' })
    }
    # Alias pool copies share memory on Series S and on cards of 16 GB or less (larp 1.3.0 / jaxe).
    $e['THANOS_ALIAS_SHARE'] = if ($console -eq 'Series S' -or $Hardware.VramGB -le 16) { '1' } else { '0' }

    # Ported from larp 1.3.0 (defaults as larp's launcher sets them; each can be overridden in Extra).
    $e['THANOS_PRIORITY_BOOST']    = 'keep'   # the title's request to turn off priority boost is acknowledged, not passed on
    # THANOS_TITLE_PRIO_CLAMP is left off: clamping the game's threads to "above normal"
    # starved its audio thread (crackling/dropouts in RC1-RC3). THANOS_TITLE_PRIO_CLAMP=1 in Extra turns it on.
    $e['THANOS_MESH_EXACT']        = '1'      # exact vertex/primitive counts in mesh shaders
    $e['THANOS_TEXTURE_AT_CACHE']  = '1'
    $e['THANOS_COPY_MEMO']         = '1'
    $e['THANOS_KEEP_USED']         = '1'
    $e['THANOS_WAIT_SPIN_US']      = '50'
    $e['THANOS_HITCH_MS']          = '40'     # stutter log: frames of 40 ms or more
    $e['THANOS_PIPELINE_SKIP_MS']  = '1500'
    # Ported from larp 1.3.0 RC2 (each can be overridden in Extra, e.g. THANOS_RT_STRUCT_CACHE=0).
    $e['THANOS_RT_FAST_TRACE']     = '1'      # ray tracing structures built for faster tracing (top levels, never-refitted)
    $e['THANOS_RT_STRUCT_CACHE']   = '1'      # a reloaded structure already built from the same inputs is reused
    $e['THANOS_LOAD_RESET']        = '1'      # frame reset 5 s after a load (shadow/light flicker)
    # PCs with 32 GB of RAM or more: the first run records the game's DirectStorage reads, later runs read up to
    # 6 GB of them into the Windows file cache ahead of the game (stops below 4 GB of free RAM).
    if ($Hardware.RamGB -ge 32) { $e['THANOS_DSTORAGE_PREFETCH_MB'] = '6144' }
    # Cards of 10 GB or more: the streaming pool starts at 3.6 GB and grows 256 MB at a time while it is full and
    # the card has 2 GB to spare (never past a third of a card under 14 GB).
    if ($Hardware.VramGB -ge 10 -and $console -ne 'Series S') {
        $e['THANOS_STREAM_AUTO']     = '1'
        $e['THANOS_STREAM_FLOOR_MB'] = '3600'
    }

    if ($Settings.RayTracing -eq 'On')  { $e['THANOS_RT'] = '1' }
    elseif ($Settings.RayTracing -eq 'Off') { $e['THANOS_RT'] = '0' }

    if ($Settings.Extra) {
        foreach ($kv in ($Settings.Extra -split ';')) {
            if ($kv.Trim() -match '^(THANOS_\w+)=(.*)$') {
                $e[$Matches[1]] = $Matches[2].Trim()
            } elseif ($kv.Trim() -match '^THANOS_(\w+)=(.*)$') {
                $e["THANOS_$($Matches[1])"] = $Matches[2].Trim()
            }
        }
    }

    $cmd = @('--console', $(if ($console -eq 'Series S') { 'series-s' } else { 'series-x' }))
    if ($low -and $Hardware.VramGB -le 8) { $cmd += @('--stream-budget', '2000') }

    $cacheResolved = Resolve-ThanosCacheRoot -Path $Settings.CacheDir
    if (-not $cacheResolved) { $cacheResolved = Join-Path $RootDir 'cache' }

    $ramPerf = if ($highRam) { 'On' } elseif ($Settings.HighRamPerf -ne 'Off') { 'Off (<40 GB RAM)' } else { 'Off' }
    $sum = "$prof | $console | $res | $up $uq | ${rate} FPS | AF $($Settings.Anisotropy) | RAM Perf $ramPerf"
    if ($fgPick -ne 'Off') { $sum += " | FG $fgPick" }
    if ($e.Contains('THANOS_ANTILAG2')) {
        $sum += $(if ($fgPick -like 'XeSS*') { ' | XeLL (in place of Anti-Lag 2)' }
                  elseif ($fgPick -ne 'Off' -and $e['THANOS_ANTILAG2_FG'] -eq '0') { ' | Anti-Lag 2 (paused during FG)' }
                  else { ' | Anti-Lag 2' })
    }
    elseif ($isNv -and $game['reflex'] -eq 'on') { $sum += ' | Reflex' }

    # Notes shown under the summary and written to the cache log at launch (nothing is changed by them).
    $advice = @()
    if ($fgPick -ne 'Off' -and $uq -eq 'Native') {
        $advice += 'GPU HEADROOM: Native + frame generation keeps the GPU at ~100% (the lock-ups in the logs). Upscale Quality = Quality is recommended.'
    }
    if ($Settings.HighRamPerf -ne 'Off' -and -not $highRam) {
        $advice += "RAM PERF: On needs 40 GB of RAM or more; this PC has $($Hardware.RamGB) GB, so it runs Off."
    }
    $advice += @(Get-ThanosMemoryAdvice -Hardware $Hardware)
    if ($xessCapped) {
        $advice += "XESS: 3x/4x frame generation needs an Intel Arc GPU; it runs as 2x on this one."
    }
    $advice += 'UPSCALER: upscaler, quality preset and FSR version are set here before launch (locked in F10); render scale and frame generation stay changeable in-game.'

    [pscustomobject]@{
        Env      = $e
        Cmd      = $cmd
        Game     = $game
        CacheDir = $cacheResolved
        Summary  = $sum
        UwSize   = $uwSize
        Advice   = $advice
    }
}
