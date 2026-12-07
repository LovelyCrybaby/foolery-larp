# The launcher window, then starts the game as series-x.cmd or series-s.cmd would. Started by
# launcher.cmd in the package's folder. The Game tab holds the settings of the in-game menu (F10):
# it reads and writes the same file, data\7952987A\settings.ini, so the launcher and F10 always
# agree. The Troubleshooting tab writes options.ini, the Controls tab bindings.ini, the game's
# folder goes to game-dir.txt. Comments in every file are kept.
param([string]$Root = (Split-Path -Parent $PSScriptRoot), [switch]$NoStart)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
# The console this runs in is hidden here, not by `-WindowStyle Hidden` in launcher.cmd: Windows
# hands that "hidden" to the first window the process shows, which could be this window.
Add-Type -Namespace LarpLauncher -Name Native -MemberDefinition @'
[DllImport("kernel32.dll")] public static extern System.IntPtr GetConsoleWindow();
[DllImport("user32.dll")] public static extern bool ShowWindow(System.IntPtr window, int show);
'@
[void][LarpLauncher.Native]::ShowWindow([LarpLauncher.Native]::GetConsoleWindow(), 0)
[System.Windows.Forms.Application]::EnableVisualStyles()

$ini = Join-Path $Root 'options.ini'
$state = Join-Path $Root 'launcher.ini'

# --- options.ini: read and write single `key = value` lines, keeping everything else ---
function Read-Options {
    $o = @{}
    if (Test-Path $ini) {
        foreach ($line in Get-Content $ini) {
            $t = ($line -replace '[;#].*$', '').Trim()
            if (-not $t) { continue }
            $k, $v = $t -split '=', 2 | ForEach-Object { $_.Trim().ToLowerInvariant() }
            if ($null -ne $v) { $o[$k] = $v }
        }
    }
    $o
}
function Write-Options([System.Collections.IDictionary]$values) {
    $lines = [System.Collections.Generic.List[string]]::new()
    if (Test-Path $ini) { $lines.AddRange([string[]]@(Get-Content $ini)) }
    foreach ($k in $values.Keys) {
        $set = "$k = $($values[$k])"
        $at = -1
        for ($i = 0; $i -lt $lines.Count; $i++) {
            if ($lines[$i] -match "^\s*$([regex]::Escape($k))\s*=") { $at = $i; break }
        }
        if ($at -ge 0) { $lines[$at] = $set } else { $lines.Add($set) }
    }
    Set-Content -Path $ini -Value $lines -Encoding utf8
}

# --- the game's settings (data\7952987A\settings.ini, the file F10 writes): same `key = value` lines ---
$settingsFile = Join-Path $Root 'data\7952987A\settings.ini'
function Read-Settings {
    $o = @{}
    if (Test-Path $settingsFile) {
        foreach ($line in [IO.File]::ReadAllLines($settingsFile)) {
            $t = ($line -replace '^\uFEFF', '' -replace ';.*$', '').Trim()
            if (-not $t -or $t.StartsWith('[')) { continue }
            $k, $v = $t -split '=', 2 | ForEach-Object { $_.Trim() }
            if ($null -ne $v) { $o[$k.ToLowerInvariant()] = $v }
        }
    }
    $o
}
function Write-Settings([System.Collections.IDictionary]$values) {
    $lines = [System.Collections.Generic.List[string]]::new()
    if (Test-Path $settingsFile) { $lines.AddRange([string[]][IO.File]::ReadAllLines($settingsFile)) }
    if ($lines.Count -eq 0) { $lines.Add('[picture]') }
    foreach ($k in $values.Keys) {
        $set = "$k = $($values[$k])"
        $at = -1
        for ($i = 0; $i -lt $lines.Count; $i++) { if ($lines[$i] -match "^\s*$([regex]::Escape($k))\s*=") { $at = $i; break } }
        if ($at -ge 0) { $lines[$at] = $set; continue }
        # A key the file has no line for: under [picture], where the game puts them.
        $section = -1
        for ($i = 0; $i -lt $lines.Count; $i++) { if ($lines[$i].Trim() -eq '[picture]') { $section = $i; break } }
        if ($section -ge 0) { $lines.Insert($section + 1, $set) } else { $lines.Insert(0, $set); $lines.Insert(0, '[picture]') }
    }
    New-Item -ItemType Directory -Force (Split-Path $settingsFile) | Out-Null
    [IO.File]::WriteAllLines($settingsFile, [string[]]$lines, (New-Object System.Text.UTF8Encoding($false)))
}

# --- the card, for the hint and "Auto" ---
$card = try {
    # The card the game runs on: a dedicated one before a CPU's built-in graphics (larp asks Windows for
    # the high-performance adapter; the first one Windows lists can be the built-in one).
    $all = @(Get-CimInstance Win32_VideoController | Where-Object { $_.Name -notmatch 'Basic|Virtual|Remote' })
    $builtIn = '^(AMD )?Radeon\(TM\) Graphics$|^AMD Radeon Graphics$|Radeon(\(TM\))? [0-9]+M|Vega [0-9]+ Graphics|Intel\(R\) (UHD|HD|Iris|Arc\(TM\) Graphics$)|^Intel\(R\) Graphics'
    $dedicated = @($all | Where-Object { $_.Name -notmatch $builtIn })
    if ($dedicated.Count -gt 0) { $dedicated | Select-Object -First 1 } else { $all | Select-Object -First 1 }
} catch { $null }
$gpu = if ($card) { $card.Name } else { 'unknown' }
$driver = if ($card) { $card.DriverVersion } else { '' }
$isRdna2 = $gpu -match 'RX\s*6\d{3}'
$isAmd = $gpu -match 'AMD|Radeon'
$isNvidia = $gpu -match 'NVIDIA|GeForce|RTX|GTX'

$opt = Read-Options
function Get-Opt([string]$k, [string]$fallback) { if ($opt.ContainsKey($k)) { $opt[$k] } else { $fallback } }
$gameSet = Read-Settings
# A setting of the game's; `default` (the game's own) and a missing line give the fallback.
function Get-Set([string]$k, [string]$fallback) { if ($gameSet.ContainsKey($k) -and $gameSet[$k] -ne 'default') { $gameSet[$k] } else { $fallback } }
$console = 'x'
if (Test-Path $state) {
    $saved = (Get-Content $state -TotalCount 1).Trim()
    if ($saved -in 'x', 's') { $console = $saved }
}

# --- the window ---
$form = New-Object System.Windows.Forms.Form
$form.Text = 'larp hybrid V2 launcher (classic)'
$form.StartPosition = 'CenterScreen'
$form.FormBorderStyle = 'FixedDialog'
$form.MaximizeBox = $false
$form.Font = New-Object System.Drawing.Font('Segoe UI', 9)
$form.AutoScaleMode = 'Dpi'
$form.ClientSize = New-Object System.Drawing.Size(520, 470)

# Two tabs: what everyone sets, and what only helps when something goes wrong.
$tabs = New-Object System.Windows.Forms.TabControl
$tabs.Location = New-Object System.Drawing.Point(8, 8)
$tabs.Size = New-Object System.Drawing.Size(624, 600)
$basic = New-Object System.Windows.Forms.TabPage; $basic.Text = 'Game'; $basic.AutoScroll = $true
$advanced = New-Object System.Windows.Forms.TabPage; $advanced.Text = 'Troubleshooting'; $advanced.AutoScroll = $true
[void]$tabs.TabPages.Add($basic); [void]$tabs.TabPages.Add($advanced)
$form.Controls.Add($tabs)
$script:page = $basic

$y = 12
function Add-Label([string]$text, [int]$top, [int]$left = 10, [int]$width = 590, [bool]$dim = $false) {
    $l = New-Object System.Windows.Forms.Label
    $l.Text = $text
    $l.Location = New-Object System.Drawing.Point($left, $top)
    $l.Size = New-Object System.Drawing.Size($width, 18)
    if ($dim) { $l.ForeColor = [System.Drawing.Color]::DimGray }
    $script:page.Controls.Add($l)
    $l
}
function Add-Choice([string]$label, [object[]]$items, [int]$selected, [string]$hint) {
    Add-Label $label ($script:y + 3) 10 190 | Out-Null
    $c = New-Object System.Windows.Forms.ComboBox
    $c.DropDownStyle = 'DropDownList'
    $c.Location = New-Object System.Drawing.Point(200, $script:y)
    $c.Size = New-Object System.Drawing.Size(390, 24)
    foreach ($i in $items) { [void]$c.Items.Add($i[0]) }
    $c.SelectedIndex = [Math]::Max(0, $selected)
    # The wheel scrolls the page, not the choice under the pointer (a stray turn changed choices
    # such as the RX 6000 fix, which builds every shader again); open the list to pick by wheel.
    $c.Add_MouseWheel({
        param($s, $e)
        if ($s.DroppedDown) { return }
        $e.Handled = $true
        $p = $s.Parent
        if ($p -and $p.VerticalScroll.Visible) {
            $v = $p.VerticalScroll.Value - [Math]::Sign($e.Delta) * 60
            $v = [Math]::Max($p.VerticalScroll.Minimum, [Math]::Min($p.VerticalScroll.Maximum, $v))
            $p.AutoScrollPosition = New-Object System.Drawing.Point(0, $v)
        }
    })
    $script:page.Controls.Add($c)
    if ($hint) {
        $h = Add-Label $hint ($script:y + 26) 200 390 $true
        $h.Size = New-Object System.Drawing.Size(390, 32)
        $script:y += 62
    } else { $script:y += 30 }
    $c
}
function Index-Of([object[]]$items, [string]$value) {
    for ($i = 0; $i -lt $items.Count; $i++) { if ($items[$i][1] -eq $value) { return $i } }
    0
}

# --- Game: the settings of the in-game menu (F10), in the same file ---
$cardText = "Graphics card: $gpu" + $(if ($driver) { " (driver $driver)" } else { '' })
$cardLabel = Add-Label $cardText $y
$cardLabel.Font = New-Object System.Drawing.Font('Segoe UI', 9, [System.Drawing.FontStyle]::Bold)
$y += 22
(Add-Label 'The same settings as F10 in the game: a change in either shows in the other. The fixes for your card are chosen automatically.' $y 10 590 $true).Size = New-Object System.Drawing.Size(590, 32)
$y += 38

# The game's folder (game-dir.txt): chosen here, no configure.cmd needed.
$gameDirFile = Join-Path $Root 'game-dir.txt'
Add-Label 'Game folder' ($y + 3) 10 190 | Out-Null
$gameBox = New-Object System.Windows.Forms.TextBox
$gameBox.Location = New-Object System.Drawing.Point(200, $y)
$gameBox.Size = New-Object System.Drawing.Size(300, 22)
$gameBox.ReadOnly = $true
$gameBox.Text = if (Test-Path $gameDirFile) { (Get-Content $gameDirFile -TotalCount 1).Trim() } else { '(not chosen yet: Browse)' }
$basic.Controls.Add($gameBox)
$browse = New-Object System.Windows.Forms.Button
$browse.Text = 'Browse...'
$browse.Location = New-Object System.Drawing.Point(505, ($y - 1))
$browse.Size = New-Object System.Drawing.Size(85, 25)
$browse.Add_Click({
    $pick = New-Object System.Windows.Forms.FolderBrowserDialog
    $pick.Description = 'The game''s folder: the one with game_scarlett_master.exe'
    if ($pick.ShowDialog() -eq 'OK') {
        if (Test-Path (Join-Path $pick.SelectedPath 'game_scarlett_master.exe')) {
            Set-Content -Path $gameDirFile -Value $pick.SelectedPath -Encoding utf8
            $gameBox.Text = $pick.SelectedPath
        } else {
            [System.Windows.Forms.MessageBox]::Show('There is no game_scarlett_master.exe in that folder.', 'larp-amd') | Out-Null
        }
    }
})
$basic.Controls.Add($browse)
$y += 32

$consoles = @(@('Xbox Series X (best picture, 12 GB+ video memory)', 'x'), @('Xbox Series S (for cards with 8 GB)', 's'))
$cConsole = Add-Choice 'Console' $consoles (Index-Of $consoles $console) ''

$resolutions = @(@('The game''s (default)', 'default'), @('3840x2160', '3840x2160'), @('2560x1440', '2560x1440'), @('1920x1080', '1920x1080'), @('1664x936', '1664x936'), @('1280x720', '1280x720'))
$cRes = Add-Choice 'Resolution' $resolutions (Index-Of $resolutions (Get-Set 'resolution' 'default')) ''

$displays = @(@('Window', 'off'), @('Borderless fullscreen', 'on'))
$cDisplay = Add-Choice 'Display' $displays (Index-Of $displays (Get-Set 'borderless' 'off')) ''

$rates = @(@('30 (the game''s own)', '30'), @('40', '40'), @('60 (default)', '60'))
$cRate = Add-Choice 'Frame-rate cap' $rates (Index-Of $rates (Get-Set 'frame_rate' '60')) ''

$ownUpscaler = if ($isNvidia) { 'dlss' } else { 'fsr' }
$upscalers = @(, @('FSR (AMD)', 'fsr'))
$upscalers += , @('DLSS (NVIDIA cards only)', 'dlss')
$upscalers += , @('The game''s own (no frame generation)', 'off')
$cUp = Add-Choice 'Upscaler' $upscalers (Index-Of $upscalers (Get-Set 'upscaler' $ownUpscaler)) ''

$modes = @(@('Native (full resolution, upscaler smooths edges only)', 'native'), @('Quality', 'quality'), @('Balanced (default)', 'balanced'), @('Performance', 'performance'), @('Ultra performance (blurry)', 'ultra performance'))
$cMode = Add-Choice 'Upscaler quality' $modes (Index-Of $modes (Get-Set 'upscaler_mode' 'balanced')) ''

$sharps = @(@('Off (default)', 'off'), @('0.2', '0.2'), @('0.4', '0.4'), @('0.6', '0.6'), @('0.8', '0.8'), @('1.0', '1'))
$cSharp = Add-Choice 'Sharpening' $sharps (Index-Of $sharps (Get-Set 'upscaler_sharpening' 'off')) ''

# Frame generation in one list: Intel XeSS (options.ini xess_fg, made at the start) or the game menu's FSR/DLSS.
$fgs = @(, @('Intel XeSS 2x (failed on every frame on an RDNA 3 card)', 'xess2'))
$fgs += @(@('Intel XeSS 3x (Intel Arc; other cards show 2x)', 'xess3'), @('Intel XeSS 4x (Intel Arc; other cards show 2x)', 'xess4'))
$fgs += @(@('FSR 2x', 'fsr2'), @('FSR 3x (where the card offers it; else 2x)', 'fsr3'), @('FSR 4x (where the card offers it; else 2x)', 'fsr4'))
$fgs += @(@('DLSS 2x (NVIDIA cards only)', 'dlss2'), @('DLSS 3x (NVIDIA RTX 50)', 'dlss3'), @('DLSS 4x (NVIDIA RTX 50)', 'dlss4'))
$fgs += , @('Off (default: a steady frame rate without generated frames)', 'off')
$fgNow = switch -Regex ((Get-Opt 'xess_fg' 'off')) {
    '^[234]$' { 'xess' + $_; break }
    default {
        $n = Get-Set 'frame_generation' 'off'
        if ($n -match '^([234])x$') { if ((Get-Set 'frame_generator' 'fsr') -eq 'dlss') { 'dlss' + $Matches[1] } else { 'fsr' + $Matches[1] } } else { 'off' }
    }
}
$cFrameGen = Add-Choice 'Frame generation' $fgs (Index-Of $fgs $fgNow) 'Twice the pictures from the game''s frames; needs FSR or DLSS as upscaler (set for you). XeSS downloads Intel''s files once (77 MB).'

$lowLags = @(, @($(if ($isNvidia) { 'AMD Anti-Lag 2 (AMD cards only)' } else { 'AMD Anti-Lag 2 (default)' }), 'antilag2'))
$lowLags += , @($(if ($isNvidia) { 'NVIDIA Reflex (default)' } else { 'NVIDIA Reflex (NVIDIA cards only)' }), 'reflex')
$lowLags += , @('NVIDIA Reflex + Boost (NVIDIA cards only)', 'boost')
$lowLags += , @('Off', 'off')
$lagDefault = if ($isNvidia) { 'reflex' } elseif ($isAmd) { 'antilag2' } else { 'off' }
$lagNow = if ((Get-Set 'antilag2' '') -eq 'on') { 'antilag2' } elseif ((Get-Set 'reflex' '') -in 'on', 'boost') { if ($gameSet['reflex'] -eq 'boost') { 'boost' } else { 'reflex' } } elseif ((Get-Set 'antilag2' '') -eq 'off' -or (Get-Set 'reflex' '') -eq 'off') { 'off' } else { $lagDefault }
$cLag = Add-Choice 'Low latency' $lowLags (Index-Of $lowLags $lagNow) ''

$textures = @(@('Full (default)', 'full'), @('1 level down (8 GB cards)', '1 level down'), @('2 levels down', '2 levels down'))
$cTex = Add-Choice 'Texture detail' $textures (Index-Of $textures (Get-Set 'texture_detail' 'full')) ''

$blurs = @(@('The game''s (default)', 'default'), @('Off', 'off'), @('On', 'on'))
$cBlur = Add-Choice 'Motion blur' $blurs (Index-Of $blurs ($(if ($gameSet.ContainsKey('motion_blur')) { $gameSet['motion_blur'] } else { 'default' }))) ''

$firsts = @(@('Off (default)', 'off'), @('On', 'on'))
$cFirst = Add-Choice 'First-person view' $firsts (Index-Of $firsts (Get-Set 'first_person' 'off')) ''

$mouse = @(@('Off (gamepad)', 'off'), @('On (1:1 mouse camera, keys on the Controls tab)', 'on'))
$mouseNow = if ((Get-Opt 'darner_mouse' 'default') -in 'on', 'off') { Get-Opt 'darner_mouse' 'off' } else { Get-Set 'darner_mouse' 'off' }
$cMouse = Add-Choice 'Mouse and keyboard' $mouse (Index-Of $mouse $mouseNow) ''

# The in-game button prompts (options.ini prompts, LARP_PROMPTS): chosen once at each start.
$prompts = @(@('Auto (key caps with mouse and keyboard on, else PlayStation/Xbox)', 'auto'), @('Keyboard key caps', 'keys'), @('PlayStation symbols', 'playstation'), @('Xbox (the game''s own)', 'xbox'))
$cPrompts = Add-Choice 'Button prompts' $prompts (Index-Of $prompts (Get-Opt 'prompts' 'auto')) 'Key caps show the keys you press (the Controls tab''s with mouse and keyboard on), as your keyboard layout prints them.'

$languages = @(@('English (default)', 'default'), @('Deutsch', 'de'), @('Francais', 'fr'), @('Polski', 'pl'), @('Turkce', 'tr'), @('Chinese (simplified)', 'zh-CN'), @('Chinese (traditional)', 'zh-TW'))
$cLang = Add-Choice 'Menu language' $languages (Index-Of $languages ($(if ($gameSet.ContainsKey('language')) { $gameSet['language'] } else { 'default' }))) ''

$y += 6
(Add-Label 'In the game: F10 opens these settings and more, F9 shows frame rate and memory. The first start after an update builds the shaders once; later starts take seconds.' $y 10 590 $true).Size = New-Object System.Drawing.Size(590, 32)

# --- Troubleshooting: only when something goes wrong ---
$script:page = $advanced
$y = 12
(Add-Label 'Change these only to fix a problem, and one at a time. "Auto" is right for most PCs.' $y 10 590 $true).Size = New-Object System.Drawing.Size(590, 32)
$y += 36

$debug = @(@('On (default)', 'on'), @('Off', 'off'))
$cDebug = Add-Choice 'GPU crash data' $debug (Index-Of $debug (Get-Opt 'gpu_debug' 'on')) 'Lets the crash fix learn after a "device removed" and names the cause in the log. Costs no measurable fps.'

$waits = @(@('Full (always right)', 'full'), @('8 ms (smoother)', '8'), @('4 ms (smoothest)', '4'))
$cWait = Add-Choice 'Pipeline wait' $waits (Index-Of $waits (Get-Opt 'pipeline_wait' 'full')) 'Short stutters while driving: try 8 ms. Something can be missing for one frame.'

$holds = @(@('All shaders (default)', 'all'), @('Only those used before (faster)', 'drawn'))
$cHold = Add-Choice 'Start waits for' $holds (Index-Of $holds (Get-Opt 'pipeline_hold' 'all')) 'Faster to the menu; the rest is built while you play.'

$proxies = @(@('larp (default)', 'off'), @('AMD swap chain (less ghosting; stutter or flicker on some PCs)', 'on'))
$cProxy = Add-Choice 'Frame generation pacing' $proxies (Index-Of $proxies (Get-Opt 'fg_proxy' 'off')) 'Only for FSR frame generation. Try AMD''s if FSR ghosts; go back if it stutters, flickers or shows black frames.'

$taa = @(@('Auto (off while FSR, XeSS or DLSS upscales)', 'auto'), @('Keep the game''s own', 'keep'))
$cTaa = Add-Choice 'Game''s anti-aliasing' $taa (Index-Of $taa (Get-Opt 'game_taa' 'auto')) 'Lights or shadows flicker: try Keep (a little softer picture).'

$heap = @(@('Auto (on for RX 6000)', 'default'), @('On', 'on'), @('Off', 'off'))
$cHeap = Add-Choice 'RX 6000 crash fix' $heap (Index-Of $heap (Get-Opt 'heap_first_lane' 'default')) 'Keep Auto. A change builds all shaders again.'

$fg = @(@('Auto (3.1 with AMD''s swap chain)', 'default'), @('3.1', '3.1'), @('4.0 (RX 9000, untested)', '4.0'))
$cFg = Add-Choice 'FSR frame generation version' $fg (Index-Of $fg (Get-Opt 'fsr_fg_version' 'default')) ''

$cores = @(@('Fast cores (default)', 'fast'), @('Free (Windows decides)', 'free'))
$cCores = Add-Choice 'CPU cores' $cores (Index-Of $cores (Get-Opt 'cpu_cores' 'fast')) 'Intel CPUs with E-cores and stutter: try Free.'

$threads = @(@('Default (3/4 of the CPU)', 'default'), @('Max (all of the CPU)', 'max'))
$cThreads = Add-Choice 'Shader build threads' $threads (Index-Of $threads (Get-Opt 'compile_threads' 'default')) ''

$waves = @(@('Auto', 'default'), @('32', '32'), @('64', '64'))
$cWave = Add-Choice 'Shader wave width' $waves (Index-Of $waves (Get-Opt 'wave_lanes' 'default')) ''

# Hybrid options (options.ini frame_pacing, fsr_version, async_saves).
$pacings = @(@('Even (default: frames one interval apart, no catch-up bursts)', 'even'), @('Grid (the clock''s ticks, as larp-amd 4.5)', 'grid'))
$cPacing = Add-Choice 'Frame pacing' $pacings (Index-Of $pacings (Get-Opt 'frame_pacing' 'even')) 'Even keeps a 30 or 60 fps cap steady. Grid only to compare.'

$fsrs = @(@('Auto (FSR 3.1; FSR 4 on RX 9000)', 'default'), @('FSR 3.1', '3.1'), @('FSR 4 (fast on RX 9000 only)', '4'), @('The runtime''s newest', 'auto'))
$cFsr = Add-Choice 'FSR upscaler version' $fsrs (Index-Of $fsrs (Get-Opt 'fsr_version' 'default')) 'FSR 4 runs a slower path on an RX 7000 or older: 3.1 leaves more GPU time.'

$saveModes = @(@('In the background (default: no stop at autosaves)', 'on'), @('On the game''s thread (as larp-amd 4.5)', 'off'))
$cSaves = Add-Choice 'Game saves' $saveModes (Index-Of $saveModes (Get-Opt 'async_saves' 'on')) ''

# Hybrid V2 (options.ini effects_preset, lighting_preset, distant_preset, buffer_ahead, send_as_prepared).
$effects = @(@('Off (the game''s values and F10)', 'off'), @('Balanced (lighter effects, close look)', 'balanced'), @('Performance (cheapest effects)', 'performance'))
$cEffects = Add-Choice 'Effects preset' $effects (Index-Of $effects (Get-Opt 'effects_preset' 'off')) 'Screen-space samples, parallax, tessellation, particle and grass shadows. What you set in F10 wins.'

$lightings = @(@('Off (the game''s values and F10)', 'off'), @('Reduced (moving and local RT shadows off)', 'reduced'), @('Minimal (also RT sun shadows, GI low)', 'minimal'))
$cLighting = Add-Choice 'Ray tracing preset' $lightings (Index-Of $lightings (Get-Opt 'lighting_preset' 'off')) 'Ray-traced shadows and global illumination. What you set in F10 wins.'

$distants = @(@('Off (the game''s values and F10)', 'off'), @('Balanced (small far objects culled, imposters medium)', 'balanced'), @('Performance (also object and grass distance lower)', 'performance'))
$cDistant = Add-Choice 'Distant detail' $distants (Index-Of $distants (Get-Opt 'distant_preset' 'off')) 'Culls small objects and lowers far detail: fewer draws in dense areas. What you set in F10 wins.'

$aheads = @(@('Off (default)', 'off'), @('Measure only (logs what it would save)', 'report'), @('On (experimental)', 'on'))
$cAhead = Add-Choice 'Buffer copies ahead' $aheads (Index-Of $aheads (Get-Opt 'buffer_ahead' 'off')) 'Makes buffer copies on a worker before draws need them, against draw-time stalls.'

$sends = @(@('Off (default)', 'off'), @('Measure only (logs the gain)', 'report'), @('On (experimental)', 'on'))
$cSend = Add-Choice 'Send lists as prepared' $sends (Index-Of $sends (Get-Opt 'send_as_prepared' 'off')) 'The card starts on the first lists while the rest are prepared.'

# --- Controls: the keys of bindings.ini (mouse and keyboard) ---
$keysPage = New-Object System.Windows.Forms.TabPage; $keysPage.Text = 'Controls'
[void]$tabs.TabPages.Add($keysPage)
$script:page = $keysPage
$bindFile = Join-Path $Root 'bindings.ini'
$bindLines = [System.Collections.Generic.List[string]]::new()
if (Test-Path $bindFile) { $bindLines.AddRange([string[]]@(Get-Content $bindFile)) }
$names = [ordered]@{ MoveUp = 'Move forward'; MoveDown = 'Move back'; MoveLeft = 'Move left'; MoveRight = 'Move right'
    RT = 'RT (right trigger)'; LT = 'LT (left trigger)'; A = 'A button'; B = 'B button'; X = 'X button'; Y = 'Y button'
    LB = 'LB (left bumper)'; RB = 'RB (right bumper)'; LS = 'Left stick click'; RS = 'Right stick click'
    Menu = 'Menu button'; View = 'View button'; DpadUp = 'D-pad up'; DpadDown = 'D-pad down'; DpadLeft = 'D-pad left'; DpadRight = 'D-pad right' }
(Add-Label 'Used with "Mouse and keyboard" on. Several keys: separate with commas. Keys: letters, digits, Space, Enter, Esc, Tab, Shift, Ctrl, Alt, Backspace, Up, Down, Left, Right, Mouse1 to Mouse5.' 8 10 590 $true).Size = New-Object System.Drawing.Size(590, 50)
$keyBoxes = @{}
$i = 0
foreach ($k in $names.Keys) {
    $cur = ''
    foreach ($line in $bindLines) { if ($line -match "^\s*$k\s*=\s*(.*?)\s*(#.*)?$") { $cur = $Matches[1]; break } }
    $col = [Math]::Floor($i / 10); $row = $i % 10
    $top = 70 + $row * 32; $left = 10 + $col * 300
    Add-Label $names[$k] ($top + 3) $left 135 | Out-Null
    $t = New-Object System.Windows.Forms.TextBox
    $t.Location = New-Object System.Drawing.Point(($left + 140), $top)
    $t.Size = New-Object System.Drawing.Size(150, 22)
    $t.Text = $cur
    $keysPage.Controls.Add($t)
    $keyBoxes[$k] = $t
    $i++
}
$keyNames = '^([A-Za-z0-9]|Space|Enter|Esc|Tab|Shift|Ctrl|Alt|Backspace|Up|Down|Left|Right|Mouse[1-5])$'
function Save-Keys {
    # No bindings.ini and nothing typed: larp keeps Darner's defaults; an empty file would unbind every key.
    if (-not (Test-Path $bindFile) -and -not (@($keyBoxes.Values | Where-Object { $_.Text.Trim() }).Count)) { return }
    foreach ($k in $keyBoxes.Keys) {
        $keys = @($keyBoxes[$k].Text -split ',' | ForEach-Object { $_.Trim() } | Where-Object { $_ })
        $bad = @($keys | Where-Object { $_ -notmatch $keyNames })
        if ($bad.Count) { throw "$($names[$k]): not a key: $($bad -join ', ')" }
        $set = "$k = " + ($keys -join ', ')
        $at = -1
        for ($j = 0; $j -lt $bindLines.Count; $j++) { if ($bindLines[$j] -match "^\s*$k\s*=") { $at = $j; break } }
        if ($at -ge 0) { $bindLines[$at] = $set } else { $bindLines.Add($set) }
    }
    # Without a byte-order mark (PowerShell 5's -Encoding utf8 writes one; larp 4.5 took it for a wrong binding).
    [System.IO.File]::WriteAllLines($bindFile, [string[]]$bindLines, (New-Object System.Text.UTF8Encoding($false)))
}

$y = 616

function Save-Choices {
    try { Save-Keys } catch { [System.Windows.Forms.MessageBox]::Show("Controls: $($_.Exception.Message)", 'larp-amd') | Out-Null }
    $fgPick = $fgs[$cFrameGen.SelectedIndex][1]
    $values = [ordered]@{
        heap_first_lane = $heap[$cHeap.SelectedIndex][1]
        wave_lanes      = $waves[$cWave.SelectedIndex][1]
        fsr_fg_version  = $fg[$cFg.SelectedIndex][1]
        gpu_debug       = $debug[$cDebug.SelectedIndex][1]
        pipeline_wait   = $waits[$cWait.SelectedIndex][1]
        cpu_cores       = $cores[$cCores.SelectedIndex][1]
        compile_threads = $threads[$cThreads.SelectedIndex][1]
        pipeline_hold   = $holds[$cHold.SelectedIndex][1]
        fg_proxy        = $proxies[$cProxy.SelectedIndex][1]
        xess_fg         = $(if ($fgPick -match '^xess([234])$') { $Matches[1] } else { 'off' })
        game_taa        = $taa[$cTaa.SelectedIndex][1]
        prompts         = $prompts[$cPrompts.SelectedIndex][1]
        frame_pacing    = $pacings[$cPacing.SelectedIndex][1]
        fsr_version     = $fsrs[$cFsr.SelectedIndex][1]
        async_saves     = $saveModes[$cSaves.SelectedIndex][1]
        effects_preset  = $effects[$cEffects.SelectedIndex][1]
        lighting_preset = $lightings[$cLighting.SelectedIndex][1]
        distant_preset  = $distants[$cDistant.SelectedIndex][1]
        buffer_ahead    = $aheads[$cAhead.SelectedIndex][1]
        send_as_prepared = $sends[$cSend.SelectedIndex][1]
    }
    Write-Options $values
    # options.ini no longer fixes what the game's settings hold (it would win over F10 and this tab).
    Write-Options ([ordered]@{ frame_rate = 'default'; darner_mouse = 'default'; antilag2 = 'menu' })
    $up = $upscalers[$cUp.SelectedIndex][1]
    # Frame generation takes its inputs from larp's upscaler: with the game's own, FSR (or DLSS) is set.
    if ($fgPick -ne 'off' -and $up -eq 'off') { $up = $ownUpscaler; $cUp.SelectedIndex = Index-Of $upscalers $up }
    $lag = $lowLags[$cLag.SelectedIndex][1]
    $game = [ordered]@{
        resolution          = $resolutions[$cRes.SelectedIndex][1]
        borderless          = $displays[$cDisplay.SelectedIndex][1]
        frame_rate          = $rates[$cRate.SelectedIndex][1]
        upscaler            = $up
        upscaler_mode       = $modes[$cMode.SelectedIndex][1]
        upscaler_sharpening = $sharps[$cSharp.SelectedIndex][1]
        frame_generation    = $(if ($fgPick -match '^(fsr|dlss)([234])$') { $Matches[2] + 'x' } else { 'off' })
        frame_generator     = $(if ($fgPick -like 'dlss*') { 'dlss' } else { 'fsr' })
        antilag2            = $(if ($lag -eq 'antilag2') { 'on' } else { 'off' })
        reflex              = $(if ($lag -eq 'reflex') { 'on' } elseif ($lag -eq 'boost') { 'boost' } else { 'off' })
        texture_detail      = $textures[$cTex.SelectedIndex][1]
        motion_blur         = $blurs[$cBlur.SelectedIndex][1]
        first_person        = $firsts[$cFirst.SelectedIndex][1]
        darner_mouse        = $mouse[$cMouse.SelectedIndex][1]
        language            = $languages[$cLang.SelectedIndex][1]
    }
    Write-Settings $game
    Set-Content -Path $state -Value $consoles[$cConsole.SelectedIndex][1] -Encoding ascii
}

$start = New-Object System.Windows.Forms.Button
$start.Text = 'Start game'
$start.Location = New-Object System.Drawing.Point(420, $y)
$start.Size = New-Object System.Drawing.Size(100, 30)
$start.Add_Click({
    Save-Choices
    if (-not (Test-Path (Join-Path $Root 'game-dir.txt'))) {
        $browse.PerformClick()
        if (-not (Test-Path (Join-Path $Root 'game-dir.txt'))) { return }
    }
    if (-not $NoStart) {
        $cmd = if ($consoles[$cConsole.SelectedIndex][1] -eq 's') { 'series-s.cmd' } else { 'series-x.cmd' }
        Start-Process -FilePath (Join-Path $Root $cmd) -WorkingDirectory $Root
    }
    $form.Close()
})
$form.Controls.Add($start)

$save = New-Object System.Windows.Forms.Button
$save.Text = 'Save'
$save.Location = New-Object System.Drawing.Point(530, $y)
$save.Size = New-Object System.Drawing.Size(95, 30)
$save.Add_Click({ Save-Choices; [System.Windows.Forms.MessageBox]::Show('Saved (the game''s settings, options.ini and bindings.ini).', 'larp-amd') | Out-Null })
$form.Controls.Add($save)

$logs = New-Object System.Windows.Forms.Button
$logs.Text = 'Open logs folder'
$logs.Location = New-Object System.Drawing.Point(14, $y)
$logs.Size = New-Object System.Drawing.Size(130, 30)
$logs.Add_Click({
    $dir = Join-Path $Root 'logs'
    New-Item -ItemType Directory -Force $dir | Out-Null
    Start-Process explorer.exe $dir
})
$form.Controls.Add($logs)

$zip = New-Object System.Windows.Forms.Button
$zip.Text = 'Zip logs for a report'
$zip.Location = New-Object System.Drawing.Point(150, $y)
$zip.Size = New-Object System.Drawing.Size(140, 30)
$zip.Add_Click({
    # logs\*.log, options.ini and the game's settings in one zip, the Windows user name taken out
    $tmp = Join-Path $env:TEMP ('larp-logs-' + [guid]::NewGuid().ToString('n'))
    New-Item -ItemType Directory -Force $tmp | Out-Null
    $files = @(Get-ChildItem (Join-Path $Root 'logs') -Filter *.log -ErrorAction SilentlyContinue)
    $files += @(Get-Item (Join-Path $Root 'options.ini') -ErrorAction SilentlyContinue)
    $files += @(Get-ChildItem (Join-Path $Root 'data') -Recurse -Include settings.ini, crashes.log -ErrorAction SilentlyContinue)
    foreach ($f in $files) {
        $text = [IO.File]::ReadAllText($f.FullName)
        $text = $text.Replace("\Users\$env:USERNAME", '\Users\<user>').Replace("/Users/$env:USERNAME", '/Users/<user>')
        [IO.File]::WriteAllText((Join-Path $tmp $f.Name), $text)
    }
    $made = Join-Path $Root ('larp-logs-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '.zip')
    if ($files.Count -gt 0) {
        Compress-Archive -Path (Join-Path $tmp '*') -DestinationPath $made -Force
        Start-Process explorer.exe "/select,`"$made`""
    } else {
        [System.Windows.Forms.MessageBox]::Show('No logs yet: start the game once.', 'larp-amd') | Out-Null
    }
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
})
$form.Controls.Add($zip)

# --- Export settings: every option of the in-game menu (F10), `default` included, in one file ---
# The file is a complete settings.ini: copied over data\7952987A\settings.ini it gives these settings back
# (larp reads its [picture] and [untested] sections; comments are ignored). The lines of options.ini go at
# the end as comments, so the file stays a valid settings file. Every option, in the menu's order, from
# larp-game's settings table (crates\larp-game\src\settings.rs): key, page, label, values.
$f10Options = @(
    ,@('language', 'picture', 'Language', 'en, de, fr, pl, tr, zh-CN, zh-TW')
    ,@('resolution', 'picture', 'Resolution', '3840x2160, 2560x1440, 1920x1080, 1664x936, 1280x720')
    ,@('frame_rate', 'picture', 'Frame-rate cap', '30, 40, 60')
    ,@('upscaler', 'picture', 'Upscaler', 'off, dlss, fsr')
    ,@('upscaler_mode', 'picture', 'Upscaler mode', 'native, quality, balanced, performance, ultra performance')
    ,@('upscaler_sharpening', 'picture', 'Upscaler sharpening', 'off, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1')
    ,@('exposure', 'picture', 'Exposure (EV)', '-2.0, -1.5, -1.0, -0.75, -0.5, -0.25, 0.0, +0.25, +0.5, +0.75, +1.0, +1.5, +2.0')
    ,@('borderless', 'picture', 'Borderless fullscreen', 'off, on')
    ,@('frame_generation', 'picture', 'Frame generation', 'off, 2x, 3x, 4x')
    ,@('frame_generator', 'picture', 'Frame generator', 'dlss, fsr')
    ,@('reflex', 'picture', 'NVIDIA Reflex', 'off, on, boost')
    ,@('antilag2', 'picture', 'AMD Anti-Lag 2', 'off, on')
    ,@('texture_detail', 'picture', 'Texture detail', 'full, 1 level down, 2 levels down')
    ,@('first_person', 'picture', 'First-person view', 'off, on')
    ,@('darner_mouse', 'picture', 'Mouse and keyboard (Darner)', 'off, on')
    ,@('scaling_mode', 'picture', 'Render scale (title''s)', '1/1, 1/2, 2/3, 3/4, 4/5, 5/6, 7/8, 9/10, 11/12, 14/15, 29/30')
    ,@('taa', 'picture', 'Temporal anti-aliasing', '0, 1, 2')
    ,@('motion_blur', 'picture', 'Motion blur', 'off, on')
    ,@('motion_blur_limit', 'picture', 'Motion blur limit', '4, 8, 12, 16, 24, 32')
    ,@('motion_blur_scale', 'picture', 'Motion blur scale', '0.25, 0.5, 0.75, 1, 1.5, 2')
    ,@('gamma', 'picture', 'Gamma', '0 to 30')
    ,@('sync_interval', 'picture', 'Sync interval', '1, 2, 3, 4')
    ,@('desired_fps', 'untested', 'Desired frame rate', '30, 40, 60')
    ,@('directional_shadow_quality', 'untested', 'Sun shadow quality', 'low, medium, high, ultra')
    ,@('global_illumination_quality', 'untested', 'Global illumination quality', 'low, medium, high, ultra')
    ,@('graphics_quality_preset', 'untested', 'Graphics quality preset', '0, 1, 2, 3')
    ,@('lighting_quality', 'untested', 'Lighting quality', 'low, medium, high, ultra')
    ,@('local_shadow_quality', 'untested', 'Local shadow quality', 'low, medium, high, ultra')
    ,@('mirror_quality', 'untested', 'Mirror quality', 'low, medium, high, ultra')
    ,@('particle_quality', 'untested', 'Particle quality', 'low, medium, high, ultra')
    ,@('reflection_quality', 'untested', 'Reflection quality', 'low, medium, high, ultra')
    ,@('subsurface_scatter_quality', 'untested', 'Subsurface scattering', 'low, medium, high, ultra')
    ,@('tessellation', 'untested', 'Tessellation', 'low, medium, high, ultra')
    ,@('texture_quality', 'untested', 'Texture quality', 'low, medium, high, ultra')
    ,@('volumetrics_quality', 'untested', 'Volumetrics quality', 'low, medium, high, ultra')
    ,@('water_quality', 'untested', 'Water quality', 'low, medium, high, ultra')
    ,@('async_compute_enabled', 'untested', 'Asynchronous compute', 'off, on')
    ,@('alpha_transmission', 'untested', 'Light through thin surfaces', 'low, medium, high, ultra')
    ,@('bvh_quality', 'untested', 'Ray-tracing structure quality', 'low, medium, high, ultra')
    ,@('damage_models_enabled', 'untested', 'Damage models', 'off, on')
    ,@('decal_quality', 'untested', 'Decal quality', 'low, medium, high, ultra')
    ,@('decoration_resolution_shift', 'untested', 'Decoration texture shift', '0, 1, 2, 3')
    ,@('deepsurface_quality', 'untested', 'Deep surface quality', 'low, medium, high, ultra')
    ,@('directional_screen_space_shadow_quality', 'untested', 'Sun screen-space shadows', '0, 1, 2, 3')
    ,@('fur_display_quality', 'untested', 'Fur display quality', 'low, medium, high, ultra')
    ,@('grass_lod', 'untested', 'Grass detail distance', '0.25, 0.5, 0.75, 1, 1.5, 2, 4')
    ,@('hair_gpu_memory_budget', 'untested', 'Hair memory budget', 'low, medium, high, ultra')
    ,@('hair_simulation_quality', 'untested', 'Hair simulation quality', 'low, medium, high, ultra')
    ,@('lod_scale', 'untested', 'Object detail distance', '0.25, 0.5, 0.75, 1, 1.5, 2, 4')
    ,@('tex_lod_scale_global', 'untested', 'Texture distance, all', '0.25, 0.5, 0.75, 1, 1.5, 2, 4')
    ,@('tex_lod_scale_mat_high', 'untested', 'Texture distance, high mat.', '0.0625, 0.125, 0.1875, 0.25, 0.375, 0.5, 1')
    ,@('tex_lod_scale_mat_med', 'untested', 'Texture distance, medium mat.', '0.125, 0.25, 0.375, 0.5, 0.75, 1, 2')
    ,@('tex_lod_scale_mat_low', 'untested', 'Texture distance, low mat.', '0.25, 0.5, 0.75, 1, 1.5, 2, 4')
    ,@('tex_lod_scale_buildings', 'untested', 'Texture distance, buildings', '0.25, 0.5, 0.75, 1, 1.5, 2, 4')
    ,@('tex_lod_scale_objects', 'untested', 'Texture distance, objects', '0.25, 0.5, 0.75, 1, 1.5, 2, 4')
    ,@('tex_lod_scale_hd', 'untested', 'Texture distance, HD models', '0.25, 0.5, 0.75, 1, 1.5, 2, 4')
    ,@('tex_lod_scale_orphan_hd', 'untested', 'Texture distance, lone HD', '0.25, 0.5, 0.75, 1, 1.5, 2, 4')
    ,@('tex_lod_scale_lod', 'untested', 'Texture distance, distant', '0.5, 1, 1.5, 2, 3, 4, 8')
    ,@('tex_lod_scale_slod1', 'untested', 'Texture distance, far 1', '1, 2, 3, 4, 6, 8, 16')
    ,@('tex_lod_scale_slod2', 'untested', 'Texture distance, far 2', '2, 4, 6, 8, 12, 16, 32')
    ,@('tex_lod_scale_slod3', 'untested', 'Texture distance, far 3', '4, 8, 12, 16, 24, 32, 64')
    ,@('tex_lod_scale_slod4', 'untested', 'Texture distance, far 4', '8, 16, 24, 32, 48, 64, 128')
    ,@('small_cull_threshold', 'untested', 'Small object cull size', '0, 0.5, 1, 2, 4')
    ,@('max_tex_upgrades_per_frame', 'untested', 'Texture upgrades a frame', '1, 2, 5, 10, 20, 40')
    ,@('texture_streaming_quality', 'untested', 'Texture streaming quality', 'low, medium, high, ultra')
    ,@('lens_flares_screen_res_div_exponent', 'untested', 'Lens flare resolution shift', '0, 1, 2, 3, 4')
    ,@('ped_max_texture_quality', 'untested', 'People texture limit', 'low, medium, high, ultra')
    ,@('ped_prop_max_texture_quality', 'untested', 'People props texture limit', 'low, medium, high, ultra')
    ,@('pom_quality', 'untested', 'Parallax occlusion quality', 'low, medium, high, ultra')
    ,@('rt_directional_shadows', 'untested', 'Ray-traced sun shadows', 'low, medium, high, ultra')
    ,@('rt_local_shadows', 'untested', 'Ray-traced local shadows', 'low, medium, high, ultra')
    ,@('rt_lod_light_shadows', 'untested', 'Ray-traced distant lights', 'off, on')
    ,@('rt_dynamic_shadows', 'untested', 'Ray-traced moving shadows', 'off, on')
    ,@('shadow_alpha_shadow_quality', 'untested', 'See-through shadow quality', 'low, medium, high, ultra')
    ,@('shadow_alpha_tinted_shadows', 'untested', 'Tinted see-through shadows', 'off, on')
    ,@('shadow_grass_shadows', 'untested', 'Grass shadows', 'low, medium, high, ultra')
    ,@('shadow_long_shadows', 'untested', 'Long shadows', 'off, on')
    ,@('shadow_particle_shadows', 'untested', 'Particle shadows', 'off, on')
    ,@('shadow_soft_shadows', 'untested', 'Soft shadows', 'low, medium, high, ultra')
    ,@('sharpen_intensity', 'untested', 'Sharpening strength (adv.)', '0, 0.25, 0.5, 0.75, 1, 1.25, 1.5, 2')
    ,@('ssro_sample_count', 'untested', 'Screen-space samples', '1, 2, 4, 8')
    ,@('transfer_queues_enabled', 'untested', 'Transfer queues', 'off, on')
    ,@('tree_quality', 'untested', 'Tree quality', 'low, medium, high, ultra')
    ,@('tree_tessellation_enabled', 'untested', 'Tree tessellation', 'off, on')
    ,@('imposter_quality', 'untested', 'Imposter quality', 'low, medium, high, ultra')
    ,@('vehicle_lod_bias', 'untested', 'Vehicle detail bias', '-1, -0.5, 0, 0.5, 1')
    ,@('vehicle_max_texture_quality', 'untested', 'Vehicle texture limit', 'low, medium, high, ultra')
    ,@('vehicle_hd_count', 'untested', 'High-detail vehicles', '0, 1, 2, 3, 4, 6, 8')
    ,@('volumetrics_lighting_quality', 'untested', 'Volumetric lighting quality', 'low, medium, high, ultra')
    ,@('volumetrics_raymarch_resolution_unclamped', 'untested', 'Volumetric full resolution', 'off, on')
    ,@('water_lighting_quality', 'untested', 'Water lighting quality', 'low, medium, high, ultra')
    ,@('water_reflection_res_x', 'untested', 'Water reflection width', '256, 512, 1024, 2048')
    ,@('water_reflection_res_y', 'untested', 'Water reflection height', '128, 256, 512, 1024')
    ,@('water_reflection_ssr', 'untested', 'Water screen-space reflection', 'off, on')
    ,@('water_simulation_quality', 'untested', 'Water simulation quality', 'low, medium, high, ultra')
    ,@('water_surface_wave_sim_quality', 'untested', 'Water wave simulation', 'low, medium, high, ultra')
    ,@('water_tessellation_quality', 'untested', 'Water tessellation', 'low, medium, high, ultra')
    ,@('weapon_max_texture_quality', 'untested', 'Weapon texture limit', 'low, medium, high, ultra')
    ,@('world_height_shadow_quality', 'untested', 'Height-map shadow quality', '0, 1, 2, 3')
    ,@('map_msaa', 'untested', 'Map multisampling', 'off, on')
    ,@('vrs_enabled', 'untested', 'Variable-rate shading', 'off, on')
    ,@('timecycle_quality', 'untested', 'Time-of-day quality', 'low, medium, high, ultra')
    ,@('manual_mip_bias', 'untested', 'Texture level bias', '-2, -1, -0.5, 0, 0.5, 1')
)

function Export-Settings {
    # What the window shows is what is exported: its choices are saved first, as Save does.
    Save-Choices
    $pick = New-Object System.Windows.Forms.SaveFileDialog
    $pick.Title = 'Export settings'
    $pick.Filter = 'Settings (*.ini)|*.ini|All files (*.*)|*.*'
    $pick.FileName = 'larp-settings-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '.ini'
    $pick.InitialDirectory = $Root
    if ($pick.ShowDialog() -ne 'OK') { return }
    $now = Read-Settings
    $known = @{}
    $out = [System.Collections.Generic.List[string]]::new()
    $out.Add("; larp settings, exported by the launcher on $(Get-Date -Format 'yyyy-MM-dd HH:mm').")
    $out.Add("; Graphics card: $gpu" + $(if ($driver) { " (driver $driver)" } else { '' }))
    $out.Add("; Every option of the in-game menu (F10), $($f10Options.Count) in all; default = the game's own value.")
    $out.Add('; To use it: with the game closed, copy this file over data\7952987A\settings.ini in the larp folder.')
    foreach ($page in 'picture', 'untested') {
        $out.Add('')
        $out.Add("[$page]")
        foreach ($o in @($f10Options | Where-Object { $_[1] -eq $page })) {
            $k = $o[0]
            $known[$k] = $true
            $v = if ($now.ContainsKey($k)) { $now[$k] } else { 'default' }
            $out.Add("; $($o[2]). Values: default, $($o[3])")
            $out.Add("$k = $v")
        }
    }
    # Keys of settings.ini this launcher does not know (a newer larp.exe): kept, as comments.
    $extra = @($now.Keys | Where-Object { -not $known.ContainsKey($_) } | Sort-Object)
    if ($extra.Count) {
        $out.Add('')
        $out.Add('; In settings.ini but not known to this launcher (copy them back without "; " if your larp has them):')
        foreach ($k in $extra) { $out.Add("; $k = $($now[$k])") }
    }
    $launcherOpts = Read-Options
    $out.Add('')
    $out.Add('; options.ini (the launcher''s Troubleshooting tab and the switches for larp.exe), as comments:')
    $out.Add('; to use them, put these lines into options.ini without the leading "; ".')
    foreach ($k in @($launcherOpts.Keys | Sort-Object)) { $out.Add("; $k = $($launcherOpts[$k])") }
    [IO.File]::WriteAllLines($pick.FileName, [string[]]$out, (New-Object System.Text.UTF8Encoding($false)))
    Start-Process explorer.exe "/select,`"$($pick.FileName)`""
}

$export = New-Object System.Windows.Forms.Button
$export.Text = 'Export settings'
$export.Location = New-Object System.Drawing.Point(296, $y)
$export.Size = New-Object System.Drawing.Size(118, 30)
$export.Add_Click({
    try { Export-Settings } catch { [System.Windows.Forms.MessageBox]::Show("Export: $($_.Exception.Message)", 'larp-amd') | Out-Null }
})
$form.Controls.Add($export)

$form.AcceptButton = $start
$form.Add_Shown({ $form.Activate() })
$form.ClientSize = New-Object System.Drawing.Size(640, ($y + 44))
[void]$form.ShowDialog()
