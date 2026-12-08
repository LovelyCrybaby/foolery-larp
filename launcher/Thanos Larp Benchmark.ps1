# Auto-tune benchmark (after Jaxe's Tune / Hybrid V2): runs Thanos Larp.exe step-by-step with scripted pad input
# until the chosen target frame rate holds, then applies those presets cleanly.

$ThanosBenchSteps = @(
    @{ N = 'Your current settings'; Set = $null },
    @{ N = 'Distant Detail Balanced'; Set = @{ DistantDetail = 'Balanced (Far LODs)'; EffectsPreset = 'Off'; LightingPreset = 'Off' } },
    @{ N = 'Distant Balanced + Effects Balanced'; Set = @{ DistantDetail = 'Balanced (Far LODs)'; EffectsPreset = 'Balanced'; LightingPreset = 'Off' } },
    @{ N = 'Distant Performance + Effects Balanced + RT Reduced'; Set = @{ DistantDetail = 'Performance (Far LODs)'; EffectsPreset = 'Balanced'; LightingPreset = 'Reduced' } },
    @{ N = 'Distant Performance + Effects Performance + RT Minimal'; Set = @{ DistantDetail = 'Performance (Far LODs)'; EffectsPreset = 'Performance'; LightingPreset = 'Minimal' } }
)

$ThanosBenchInput = @(
    '# Thanos Larp benchmark input script (removed automatically after completion)'
    '20s stick r 0.6 0'
    '45s press A', '60s press A', '75s press A', '90s press A', '120s press A', '150s press A'
)

function Measure-ThanosBenchLog {
    param([string]$Path)
    if (-not $Path -or -not (Test-Path -LiteralPath $Path)) { return $null }
    $fps = @(); $p99 = @(); $draws = @(); $from = $null
    foreach ($line in [IO.File]::ReadAllLines($Path)) {
        $line = $line -replace "$([char]27)\[[0-9;]*m", ''
        if ($line -notmatch 'T(\d\d:\d\d:\d\d)\.\d+Z') { continue }
        $t = [TimeSpan]::Parse($Matches[1])
        if ($line -match '(?:thanos_larp_gpu::)?host:\s+([\d.]+)\s+fps,.*?,\s+(\d+)\s+draws/frame') {
            $f = [double]$Matches[1]; $d = [int]$Matches[2]
            if ($null -eq $from -and $d -ge 1500) { $from = $t }
            if ($null -ne $from -and ($t - $from).TotalSeconds -ge 40 -and $d -ge 1500) { $fps += $f; $draws += $d }
        } elseif ($null -ne $from -and ($t - $from).TotalSeconds -ge 40 -and $line -match 'times between presents over \d+ frames:.*?99th\s+([\d.]+)') {
            $p99 += [double]$Matches[1]
        }
    }
    if ($fps.Count -lt 8) { return $null }
    $mid = { param($v) $s = @($v | Sort-Object); if ($s.Count) { $s[[int]($s.Count / 2)] } else { $null } }
    [pscustomobject]@{ Fps = (& $mid $fps); P99 = (& $mid $p99); Draws = (& $mid $draws); Samples = $fps.Count }
}

function Get-ThanosBenchProcess {
    param([string]$ExePath)
    Get-Process -Name 'Thanos Larp' -ErrorAction SilentlyContinue |
        Where-Object { try { $_.Path -eq $ExePath } catch { $false } } |
        Select-Object -First 1
}

function Invoke-ThanosBenchmark {
    param(
        [string]$RootDir,
        [string]$BinDir,
        [string]$ExePath,
        [psobject]$Hardware,
        [hashtable]$Settings,
        [int]$Target = 30
    )
    $title = Read-ThanosTitleInfo $Settings.GameDir
    if (-not $title -or -not (Test-Path -LiteralPath (Join-Path $Settings.GameDir $title.Exe))) {
        throw 'Pick a valid Game Directory before running the benchmark.'
    }
    $logs = Join-Path $RootDir 'logs'
    New-Item -ItemType Directory -Force -Path $logs | Out-Null
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $scriptFile = Join-Path $env:TEMP "thanos-bench-input-$stamp.txt"
    Set-Content -LiteralPath $scriptFile -Value $ThanosBenchInput -Encoding ASCII

    $results = @(); $chosen = $null; $best = $null
    $savedEnv = @{}
    foreach ($item in (Get-ChildItem env: | Where-Object Name -match '^THANOS_')) {
        $savedEnv[$item.Name] = $item.Value
    }

    try {
        for ($i = 0; $i -lt $ThanosBenchSteps.Count; $i++) {
            $st = $ThanosBenchSteps[$i]
            $stepSettings = [ordered]@{}
            foreach ($k in $Settings.Keys) { $stepSettings[$k] = $Settings[$k] }
            $stepSettings['FrameRate'] = '60'
            if ($st.Set) {
                foreach ($k in $st.Set.Keys) { $stepSettings[$k] = $st.Set[$k] }
            }

            $spec = Get-ThanosLaunchSpec -Hardware $Hardware -Settings $stepSettings -RootDir $RootDir
            Write-GameSettingsFile -TitleId $title.TitleId -GameMap $spec.Game

            Get-ChildItem env: | Where-Object Name -match '^THANOS_' | ForEach-Object { Remove-Item "env:$($_.Name)" }
            $env:THANOS_GAME_DIR     = $stepSettings.GameDir
            $env:THANOS_CACHE_DIR    = $spec.CacheDir
            $env:THANOS_DATA_DIR     = Join-Path $RootDir 'data'
            $env:THANOS_FSR_PATH     = Join-Path $BinDir 'fsr'
            $env:THANOS_DLSS_PATH    = Join-Path $BinDir 'dlss'
            $env:THANOS_XESS_PATH    = Join-Path $BinDir 'xess'
            $env:THANOS_INPUT_SCRIPT = $scriptFile
            foreach ($k in $spec.Env.Keys) { Set-Item "env:$k" ([string]$spec.Env[$k]) }

            $stepOut = Join-Path $logs "bench-$stamp-step$($i + 1).log"
            $stepErr = "$stepOut.err"
            $argsList = @('run', "`"$(Join-Path $stepSettings.GameDir $title.Exe)`"", '--execute') + $spec.Cmd + @('--', '-skipToIIS')

            $proc = Start-Process -FilePath $ExePath -WorkingDirectory $RootDir -ArgumentList $argsList `
                -WindowStyle Hidden -PassThru -RedirectStandardOutput $stepOut -RedirectStandardError $stepErr
            $null = $proc.Handle

            $inWorld = $null; $t0 = Get-Date
            while (-not $proc.HasExited -and ((Get-Date) - $t0).TotalMinutes -lt 8) {
                Start-Sleep -Seconds 5
                if (-not $inWorld -and (Test-Path -LiteralPath $stepErr) -and
                    (Select-String -LiteralPath $stepErr -Pattern ',\s+\d{4,}\s+draws/frame' -Quiet -ErrorAction SilentlyContinue)) {
                    $inWorld = Get-Date
                }
                if ($inWorld -and ((Get-Date) - $inWorld).TotalSeconds -ge 100) { break }
            }

            if (-not $proc.HasExited) {
                [void]$proc.CloseMainWindow()
                if (-not $proc.WaitForExit(25000)) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue }
            }
            $m = Measure-ThanosBenchLog $stepErr
            $note = if (-not $inWorld) { 'world was not reached' } elseif (-not $m) { 'too few readings' } else { '' }
            $r = [pscustomobject]@{
                Step  = $st.N
                Fps   = if ($m) { $m.Fps } else { $null }
                P99   = if ($m) { $m.P99 } else { $null }
                Draws = if ($m) { $m.Draws } else { $null }
                Note  = $note
            }
            $results += $r
            if ($m -and (-not $best -or $m.Fps -gt $best.Fps)) { $best = [pscustomobject]@{ Index = $i; Fps = $m.Fps } }
            if ($m -and $m.Fps -ge ($Target - 0.5)) { $chosen = $i; break }
        }
    } finally {
        Remove-Item -LiteralPath $scriptFile -Force -ErrorAction SilentlyContinue
        Get-ChildItem env: | Where-Object Name -match '^THANOS_' | ForEach-Object { Remove-Item "env:$($_.Name)" }
        foreach ($k in $savedEnv.Keys) { Set-Item "env:$k" $savedEnv[$k] }
    }

    $keep = if ($null -ne $chosen) { $chosen } elseif ($best) { $best.Index } else { $null }
    $lines = @("Thanos Larp benchmark, $(Get-Date -Format 'yyyy-MM-dd HH:mm'), target $Target fps (measured with a 60 fps cap).")
    $lines += if ($null -ne $chosen) { "Kept: $($ThanosBenchSteps[$chosen].N) (reaches $Target fps)." }
              elseif ($null -ne $keep) { "No step reached $Target fps; kept the fastest: $($ThanosBenchSteps[$keep].N)." }
              else { 'No step gave a reading: nothing changed.' }
    $lines += ''
    foreach ($r in $results) {
        $lines += if ($r.Fps) {
            '{0}: {1:N1} fps, 99th percentile {2} ms between frames, {3} draws/frame' -f $r.Step, $r.Fps, $(if ($r.P99) { '{0:N1}' -f $r.P99 } else { '?' }), $r.Draws
        } else {
            "$($r.Step): no reading ($($r.Note))"
        }
    }
    $lines += ''
    $lines += "Logs of each run: logs\bench-$stamp-step*.log.err"
    $report = $lines -join "`r`n"
    Set-Content -LiteralPath (Join-Path $logs "bench-$stamp.txt") -Value $report -Encoding utf8
    [pscustomobject]@{ Results = $results; Kept = $keep; Reached = ($null -ne $chosen); Report = $report }
}
