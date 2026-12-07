# The benchmark (after Jaxe's Tune, jaxe 2026.12.07.2 release\jaxe.ps1): the game runs once per step, by itself,
# with less detail each step, and the most detailed step that holds the target frame rate is kept. Each run starts
# the game through bin\launch.ps1 with two one-off switches (options.ini is not changed while it runs):
#   -Set "key=value;..."   the step's presets and a 60 fps cap (room above a 30 or 40 target shows);
#   -InputScript <file>    scripted pad input (LARP_INPUT_SCRIPT): A presses through the start screens and
#                          Continue loads the last save, then the right stick turns the camera around the
#                          busiest view.
# A run ends 100 s after the world is drawn (a frame of 1000+ draws in the log), the game is closed, and its
# log (logs\play.log) is read: from 40 s into the world, the median frame rate of the 5-second lines with
# 1500+ draws, the median 99th-percentile time between presents, and the median draws.
# Dot-sourced by launcher.ps1.

# The steps, most detail first. Each names all three presets (off = the game's values and F10); the first is
# what options.ini holds now.
$BenchSteps = @(
    @{ N = 'Your settings'; Set = $null },
    @{ N = 'Distant detail balanced'; Set = [ordered]@{ distant_preset = 'balanced'; effects_preset = 'off'; lighting_preset = 'off' } },
    @{ N = 'Distant balanced, effects balanced'; Set = [ordered]@{ distant_preset = 'balanced'; effects_preset = 'balanced'; lighting_preset = 'off' } },
    @{ N = 'Distant performance, effects balanced, ray tracing reduced'; Set = [ordered]@{ distant_preset = 'performance'; effects_preset = 'balanced'; lighting_preset = 'reduced' } },
    @{ N = 'Distant performance, effects performance, ray tracing minimal'; Set = [ordered]@{ distant_preset = 'performance'; effects_preset = 'performance'; lighting_preset = 'minimal' } }
)

# A presses through the start screens (press to start, Continue: the last save); later presses cover a slow
# first load. The camera turns from 20 s on (the steps are seconds since the process started).
$BenchInput = @(
    '# larp hybrid benchmark: written by the launcher, removed after the run'
    '20s stick r 0.6 0'
    '45s press A', '60s press A', '75s press A', '90s press A', '120s press A', '150s press A'
)

function Measure-BenchLog([string]$path) {
    if (-not (Test-Path -LiteralPath $path)) { return $null }
    $fps = @(); $p99 = @(); $draws = @(); $from = $null
    foreach ($line in [IO.File]::ReadAllLines($path)) {
        $line = $line -replace "$([char]27)\[[0-9;]*m", ''
        if ($line -notmatch 'T(\d\d:\d\d:\d\d)\.\d+Z') { continue }
        $t = [TimeSpan]::Parse($Matches[1])
        if ($line -match 'host: ([\d.]+) fps, .*?, (\d+) draws/frame') {
            $f = [double]$Matches[1]; $d = [int]$Matches[2]
            if ($null -eq $from -and $d -ge 1500) { $from = $t }
            if ($null -ne $from -and ($t - $from).TotalSeconds -ge 40 -and $d -ge 1500) { $fps += $f; $draws += $d }
        } elseif ($null -ne $from -and ($t - $from).TotalSeconds -ge 40 -and $line -match 'times between presents over \d+ frames: .*?99th ([\d.]+)') {
            $p99 += [double]$Matches[1]
        }
    }
    if ($fps.Count -lt 8) { return $null }
    $mid = { param($v) $s = @($v | Sort-Object); if ($s.Count) { $s[[int]($s.Count / 2)] } else { $null } }
    [pscustomobject]@{ Fps = (& $mid $fps); P99 = (& $mid $p99); Draws = (& $mid $draws); Samples = $fps.Count }
}

# The larp.exe of this package, if it runs.
function Get-BenchGame([string]$Root) {
    $exe = Join-Path $Root 'bin\larp.exe'
    Get-Process larp -ErrorAction SilentlyContinue | Where-Object { try { $_.Path -eq $exe } catch { $false } } | Select-Object -First 1
}

# Runs the steps; $Status gets a line at each change (for the window). Returns the results, the step kept and
# the report text. Stops at the first step that reaches $Target.
function Invoke-HybridBenchmark([string]$Root, [int]$Target, [bool]$SeriesS, [scriptblock]$Status) {
    $launch = Join-Path $Root 'bin\launch.ps1'
    $logs = Join-Path $Root 'logs'
    New-Item -ItemType Directory -Force $logs | Out-Null
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $script = Join-Path $env:TEMP "larp-bench-input-$stamp.txt"
    Set-Content -LiteralPath $script -Value $BenchInput -Encoding ASCII
    $results = @(); $chosen = $null; $best = $null
    try {
        for ($i = 0; $i -lt $BenchSteps.Count; $i++) {
            $st = $BenchSteps[$i]
            & $Status "Step $($i + 1) of $($BenchSteps.Count): $($st.N): starting the game"
            $set = @('frame_rate=60')
            if ($st.Set) { $set += @($st.Set.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" }) }
            $a = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$launch`"", '-Set', "`"$($set -join ';')`"", '-InputScript', "`"$script`"")
            if ($SeriesS) { $a += '-SeriesS' }
            $shell = Start-Process powershell -ArgumentList $a -WorkingDirectory $Root -WindowStyle Minimized -PassThru
            $game = $null; $t0 = Get-Date
            while (-not $game -and -not $shell.HasExited -and ((Get-Date) - $t0).TotalSeconds -lt 90) { Start-Sleep -Seconds 2; $game = Get-BenchGame $Root }
            if (-not $game) {
                $results += [pscustomobject]@{ Step = $st.N; Fps = $null; P99 = $null; Draws = $null; Note = 'the game did not start (see logs\play.log)' }
                break
            }
            $err = Join-Path $logs 'play.log.err'
            $inWorld = $null; $t0 = Get-Date
            # Up to 8 minutes to the world (a first start after a change builds pipelines), then 100 s of it.
            while (-not $game.HasExited -and ((Get-Date) - $t0).TotalMinutes -lt 8) {
                Start-Sleep -Seconds 5
                if (-not $inWorld -and (Test-Path -LiteralPath $err) -and
                    (Select-String -LiteralPath $err -Pattern ', \d{4,} draws/frame' -Quiet -ErrorAction SilentlyContinue)) {
                    $inWorld = Get-Date
                    & $Status "Step $($i + 1) of $($BenchSteps.Count): $($st.N): in the world, measuring 100 s"
                }
                if ($inWorld -and ((Get-Date) - $inWorld).TotalSeconds -ge 100) { break }
            }
            if (-not $game.HasExited) {
                [void]$game.CloseMainWindow()
                if (-not $game.WaitForExit(25000)) { Stop-Process -Id $game.Id -Force -ErrorAction SilentlyContinue }
            }
            # launch.ps1 puts the log's two halves together when the game has ended.
            if (-not $shell.WaitForExit(30000)) { Stop-Process -Id $shell.Id -Force -ErrorAction SilentlyContinue }
            $log = Join-Path $logs 'play.log'
            $kept = Join-Path $logs "bench-$stamp-step$($i + 1).log"
            if (Test-Path -LiteralPath $log) { Copy-Item -LiteralPath $log $kept -Force }
            $m = Measure-BenchLog $kept
            $note = if (-not $inWorld) { 'the world was not reached' } elseif (-not $m) { 'too few readings' } else { '' }
            $r = [pscustomobject]@{ Step = $st.N; Fps = $m.Fps; P99 = $m.P99; Draws = $m.Draws; Note = $note }
            $results += $r
            if ($m -and (-not $best -or $m.Fps -gt $best.Fps)) { $best = [pscustomobject]@{ Index = $i; Fps = $m.Fps } }
            if ($m -and $m.Fps -ge ($Target - 0.5)) { $chosen = $i; break }
        }
    } finally {
        Remove-Item -LiteralPath $script -Force -ErrorAction SilentlyContinue
    }
    $keep = if ($null -ne $chosen) { $chosen } elseif ($best) { $best.Index } else { $null }
    $lines = @("larp hybrid benchmark, $(Get-Date -Format 'yyyy-MM-dd HH:mm'), target $Target fps (measured with a 60 fps cap).")
    $lines += if ($null -ne $chosen) { "Kept: $($BenchSteps[$chosen].N) (reaches $Target fps)." }
              elseif ($null -ne $keep) { "No step reached $Target fps; kept the fastest: $($BenchSteps[$keep].N)." }
              else { 'No step gave a reading: nothing changed.' }
    $lines += ''
    foreach ($r in $results) {
        $lines += if ($r.Fps) { '{0}: {1:N1} fps, 99th percentile {2} ms between frames, {3} draws/frame' -f $r.Step, $r.Fps, $(if ($r.P99) { '{0:N1}' -f $r.P99 } else { '?' }), $r.Draws } else { "$($r.Step): no reading ($($r.Note))" }
    }
    $lines += ''
    $lines += "Logs of each run: logs\bench-$stamp-step*.log"
    $report = $lines -join "`r`n"
    Set-Content -LiteralPath (Join-Path $logs "bench-$stamp.txt") -Value $report -Encoding utf8
    [pscustomobject]@{ Results = $results; Kept = $keep; Reached = ($null -ne $chosen); Report = $report }
}
