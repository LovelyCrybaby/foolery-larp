# Thanos Larp — Custom Tactical Desktop Launcher & Cache Compatibility Manager
param([switch]$SelfTest)
$ErrorActionPreference = 'Stop'

Add-Type -AssemblyName PresentationFramework, PresentationCore, WindowsBase, System.Windows.Forms, System.Drawing

$BinDir    = $PSScriptRoot
$RootDir   = Split-Path -Parent $BinDir
$ExePath   = Join-Path $BinDir 'Thanos Larp.exe'
$IniPath   = Join-Path $RootDir 'Thanos Larp.ini'
$IcoPath   = Join-Path $RootDir 'Thanos Larp.ico'

. (Join-Path $BinDir 'Thanos Larp Cache.ps1')

$Hw = Get-ThanosHardware

$Defaults = [ordered]@{
    GameDir                       = ''
    CacheDir                      = (Join-Path $RootDir 'cache')
    Profile                       = 'High end'
    Console                       = 'Series X'
    Resolution                    = '1080p'
    Window                        = 'Fullscreen'
    Intro                         = 'Skip'
    Upscaler                      = 'Auto'
    UpscaleQuality                = 'Quality'
    FsrVersion                    = 'Auto (3.1; 4 on RX 9000)'
    FrameRate                     = '60'
    FrameGen                      = 'Off'
    AntiLag                       = 'On'
    # On = Anti-Lag 2 stays paired with frame generation (the lock-ups in the logs); ini-only switch
    AntiLagWithFG                 = 'Off'
    EvenPacing                    = 'On'
    HighRamPerf                   = $(if ($Hw.RamGB -ge 40) { 'On' } else { 'Off' })
    DirectFeed                    = 'On'
    AsyncSaves                    = 'On'
    SwapBuffers                   = '2 (Lower Latency)'
    BufferAhead                   = 'Off'
    SendAsPrepared                = 'On'
    PrecompileScope               = 'Every Game Shader'
    CloseRecover                  = 'On'
    Anisotropy                    = '16x (Sharp)'
    DStorageStagingMB             = '128'
    KeptMipMB                     = $(if ($Hw.RamGB -ge 40) { '2048' } elseif ($Hw.RamGB -ge 24) { '1024' } else { '512' })
    CrashFix                      = 'On (all AMD cards)'
    Compile                       = 'Complete'
    Overlay                       = 'Off'
    CrashData                     = 'Off'
    FirstPerson                   = 'Off'
    Ultimate                      = 'On'
    FontSpacing                   = 'Normal'
    RayTracing                    = 'Profile'
    EffectsPreset                 = 'Off'
    LightingPreset                = 'Off'
    Vignette                      = 'On'
    DepthOfField                  = 'On'
    DistantDetail                 = 'Balanced (Far LODs)'
    Controls                      = 'Mouse and keyboard'
    Prompts                       = 'Keyboard'
    VehicleAutoCenter             = 'Off'
    ModMenu                       = 'On'
    Ultrawide                     = 'Off'
    Extra                         = ''
    FsrFgVersion                  = 'Auto'
    WaveLanes                     = 'Auto'
    PreloadThreads                = 'Auto'
    CpuCores                      = 'Fast cores'
    KeepDrawn                     = 'On'
    D_language                    = 'default'
    D_texture_detail              = 'full'
    D_texture_streaming_quality   = 'ultra'
    D_upscaler_sharpening         = '0.4'
    D_manual_mip_bias             = 'default'
    D_global_illumination_quality = 'Profile'
    D_motion_blur                 = 'Profile'
    D_lod_scale                   = 'Profile'
    D_grass_lod                   = 'Profile'
    D_small_cull_threshold        = 'Profile'
    D_directional_shadow_quality  = 'Profile'
    D_reflection_quality          = 'Profile'
    D_volumetrics_quality         = 'Profile'
    D_particle_quality            = 'Profile'
    D_hair_gpu_memory_budget      = 'Profile'
    D_rt_directional_shadows      = 'Profile'
    D_rt_dynamic_shadows          = 'on'
}

function Load-ThanosSettings {
    $s = [ordered]@{}
    foreach ($k in $Defaults.Keys) { $s[$k] = $Defaults[$k] }
    $seedFile = if (Test-Path -LiteralPath $IniPath) { $IniPath } else { $null }
    if ($seedFile) {
        foreach ($line in (Get-Content -LiteralPath $seedFile -ErrorAction SilentlyContinue)) {
            if ($line -match '^([A-Za-z0-9_]+)=(.*)$') {
                $k = $Matches[1]; $v = $Matches[2].Trim()
                if ($s.Contains($k) -and $v -ne '') { $s[$k] = $v }
            }
        }
    }
    if (-not $s.CacheDir) { $s.CacheDir = Join-Path $RootDir 'cache' }
    if (-not $s.GameDir) {
        foreach ($cand in @((Split-Path $RootDir), $RootDir)) {
            if (Read-ThanosTitleInfo $cand) { $s.GameDir = $cand; break }
        }
    }
    return $s
}

function Save-ThanosSettings {
    param([hashtable]$Settings)
    $lines = foreach ($k in $Settings.Keys) { "$k=$($Settings[$k])" }
    $lines | Set-Content -LiteralPath $IniPath -Encoding UTF8
}

function Write-GameSettingsFile {
    param([string]$TitleId, [hashtable]$GameMap)
    if (-not $TitleId) { return }
    $dir = Join-Path $RootDir "data\$TitleId"
    $file = Join-Path $dir 'settings.ini'
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    $text = if (Test-Path -LiteralPath $file) { [IO.File]::ReadAllText($file) } else { "[untested]`r`n" }
    foreach ($k in $GameMap.Keys) {
        $pattern = "(?m)^[ \t]*$k[ \t]*=.*$"
        if ($text -match $pattern) {
            $text = [regex]::Replace($text, $pattern, "$k = $($GameMap[$k])")
        } else {
            $text = $text.TrimEnd() + "`r`n$k = $($GameMap[$k])`r`n"
        }
    }
    [IO.File]::WriteAllText($file, $text)
}

function Set-ThanosKeroseneHotkeys {
    # Kerosene does not recognise Thanos Larp.exe as larp (it runs as "VIctory"), so its automatic hotkeys land on
    # Thanos Larp's own keys: Ghost Observer F9 (the Performance / Diagnostics overlay), Clean Recording F8 (vehicle
    # auto-center), Noclip F11 (mouse capture), and First Person F5 (the menu), which Kerosene then moves elsewhere.
    # Each gets a key free in Thanos Larp: Ghost Observer F2, Clean Recording F4, Noclip F6, First Person F12.
    # Ghost Observer moves to F2 once whatever its key; after that, and for the others, only a key that is automatic
    # or one of Thanos Larp's is moved, so a free key picked later in Kerosene's Hotkeys menu stays.
    param([string]$File)
    if (-not (Test-Path -LiteralPath $File)) { return }
    $hostKeys = @('F3', 'F7', 'F8', 'F9', 'F10', 'F11')   # hub, first person, auto-center, overlay, hub, mouse capture
    $pins = [ordered]@{ ghost_key = 'F2'; clean_key = 'F4'; noclip_key = 'F6'; first_person_key = 'F12' }
    $marker = Join-Path (Split-Path -Parent $File) '.thanos-ghost-f2'
    $moved = Test-Path -LiteralPath $marker
    $lines = [Collections.Generic.List[string]]::new([string[]][IO.File]::ReadAllLines($File))
    $at = @{}; $val = @{}
    for ($i = 0; $i -lt $lines.Count; $i++) {
        if ($lines[$i] -match '^\s*([A-Za-z_]+_key)\s*=\s*(.*?)\s*$') { $at[$Matches[1]] = $i; $val[$Matches[1]] = $Matches[2] }
    }
    $want = [ordered]@{}
    foreach ($k in $pins.Keys) {
        $v = if ($val.ContainsKey($k)) { $val[$k] } else { '' }
        if (($k -eq 'ghost_key' -and -not $moved) -or $v -in @('', 'auto') -or $v -in $hostKeys) { $want[$k] = $pins[$k] }
    }
    # Kerosene lets no two hotkeys share a key: one kept that holds a key just given out takes its own free key
    # (or goes back to automatic).
    foreach ($k in @($val.Keys)) {
        if ($want.Contains($k) -or $val[$k] -in @('', 'auto') -or $val[$k] -notin @($want.Values)) { continue }
        $want[$k] = if ($pins.Contains($k) -and $pins[$k] -notin @($want.Values)) { $pins[$k] } else { 'auto' }
    }
    $changed = $false
    foreach ($k in $want.Keys) {
        if ($val.ContainsKey($k)) {
            if ($val[$k] -ne $want[$k]) { $lines[$at[$k]] = "$k = $($want[$k])"; $changed = $true }
        } else { $lines.Add("$k = $($want[$k])"); $changed = $true }
    }
    if ($changed) { [IO.File]::WriteAllLines($File, $lines, (New-Object Text.UTF8Encoding($false))) }
    if (-not $moved) { [IO.File]::WriteAllText($marker, "Ghost Observer moved to F2 by Thanos Larp.`r`n") }
}

function Set-ThanosModMenu {
    param([bool]$Enabled)
    # Remove any legacy Menyoo files
    $legacyDll = Join-Path $BinDir 'dxgi.dll'
    if (Test-Path -LiteralPath $legacyDll) { Remove-Item -LiteralPath $legacyDll -Force -ErrorAction SilentlyContinue }

    $kStage  = Join-Path $RootDir 'kerosene'
    $loader  = Join-Path $BinDir 'xinput1_4.dll'
    $modsDst = Join-Path $RootDir 'mods'

    if ($Enabled -and (Test-Path -LiteralPath (Join-Path $kStage 'bin\xinput1_4.dll'))) {
        Copy-Item -LiteralPath (Join-Path $kStage 'bin\xinput1_4.dll') -Destination $loader -Force
        New-Item -ItemType Directory -Force -Path $modsDst | Out-Null
        # Ensure ViceHook.dll, Kerosene.asi, and Thanos Larp theme assets are present without wiping user outfits/bookmarks
        foreach ($core in @('ViceHook.dll', 'Kerosene.asi')) {
            $srcFile = Join-Path $kStage "mods\$core"
            if (Test-Path -LiteralPath $srcFile) { Copy-Item -LiteralPath $srcFile -Destination (Join-Path $modsDst $core) -Force }
        }
        $kDataDst = Join-Path $modsDst 'Kerosene'
        if (-not (Test-Path -LiteralPath $kDataDst)) {
            Copy-Item -LiteralPath (Join-Path $kStage 'mods\Kerosene') -Destination $modsDst -Recurse -Force
        } else {
            # Keep Thanos Larp custom theme assets up to date
            $tDst = Join-Path $kDataDst 'themes'
            New-Item -ItemType Directory -Force -Path $tDst | Out-Null
            foreach ($tf in @('Thanos Larp.ini', 'thanos_banner.png', 'thanos_logo.png')) {
                $ts = Join-Path $kStage "mods\Kerosene\themes\$tf"
                if (Test-Path -LiteralPath $ts) { Copy-Item -LiteralPath $ts -Destination (Join-Path $tDst $tf) -Force }
            }
            $sDst = Join-Path $kDataDst 'settings.ini'
            if (-not (Test-Path -LiteralPath $sDst)) {
                Copy-Item -LiteralPath (Join-Path $kStage 'mods\Kerosene\settings.ini') -Destination $sDst -Force
            }
        }
        Set-ThanosKeroseneHotkeys (Join-Path $kDataDst 'settings.ini')
    } elseif (Test-Path -LiteralPath $loader) {
        Remove-Item -LiteralPath $loader -Force -ErrorAction SilentlyContinue
    }
}

$XessUrl = 'https://github.com/intel/xess/releases/download/v3.0.2/XeSS_SDK_3.0.2.zip'
$XessSha = '88B8A373F30E33F3558A77A93E634F11B8132FC3047EA1A8EDEEAD32B8471990'
function Ensure-ThanosXess {
    $dir = Join-Path $BinDir 'xess'
    if (@('libxess.dll', 'libxess_fg.dll', 'libxell.dll' | Where-Object { -not (Test-Path -LiteralPath (Join-Path $dir $_)) }).Count -eq 0) { return $true }
    $tmp = Join-Path $env:TEMP "thanos-xess-$(Get-Random)"
    try {
        New-Item -ItemType Directory -Force -Path $tmp, $dir | Out-Null
        $zip = Join-Path $tmp 'xess.zip'
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
        $ProgressPreference = 'SilentlyContinue'
        Invoke-WebRequest $XessUrl -OutFile $zip -UseBasicParsing -Headers @{ 'User-Agent' = 'thanos-larp' } -TimeoutSec 900
        if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $XessSha) { throw 'SHA-256 mismatch' }
        Expand-Archive -LiteralPath $zip -DestinationPath (Join-Path $tmp 'x')
        foreach ($f in 'libxess.dll', 'libxess_fg.dll', 'libxell.dll') { Copy-Item -LiteralPath (Join-Path $tmp "x\bin\$f") -Destination $dir -Force }
        Copy-Item -LiteralPath (Join-Path $tmp 'x\LICENSE.txt') -Destination (Join-Path $dir 'LICENSE-XeSS.txt') -Force
        return $true
    } catch { return $false }
    finally { if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue } }
}

$Settings = Load-ThanosSettings

[xml]$Xaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="THANOS LARP" Width="1140" Height="760" MinWidth="1020" MinHeight="680"
        WindowStartupLocation="CenterScreen" WindowStyle="None" ResizeMode="CanResizeWithGrip"
        AllowsTransparency="True" Background="Transparent" FontFamily="Segoe UI">
  <Window.Resources>
    <SolidColorBrush x:Key="BgVoid"      Color="#080D15"/>
    <SolidColorBrush x:Key="BgRail"      Color="#0B1320"/>
    <SolidColorBrush x:Key="BgCard"      Color="#101B2B"/>
    <SolidColorBrush x:Key="BgCardAlt"   Color="#142236"/>
    <SolidColorBrush x:Key="LineSoft"    Color="#1E3552"/>
    <SolidColorBrush x:Key="LineCyan"    Color="#00DCFF"/>
    <SolidColorBrush x:Key="CyanGlow"    Color="#1CF2E8"/>
    <SolidColorBrush x:Key="TextBright"  Color="#F2F7FC"/>
    <SolidColorBrush x:Key="TextMuted"   Color="#8BA5C2"/>
    <SolidColorBrush x:Key="OkGreen"     Color="#20E389"/>
    <SolidColorBrush x:Key="WarnAmber"   Color="#FFB020"/>

    <DrawingBrush x:Key="TacticalGridBrush" TileMode="Tile" Viewport="0,0,32,32" ViewportUnits="Absolute">
      <DrawingBrush.Drawing>
        <DrawingGroup>
          <GeometryDrawing Brush="#080D15">
            <GeometryDrawing.Geometry><RectangleGeometry Rect="0,0,32,32"/></GeometryDrawing.Geometry>
          </GeometryDrawing>
          <GeometryDrawing>
            <GeometryDrawing.Pen><Pen Brush="#0E1A2B" Thickness="1"/></GeometryDrawing.Pen>
            <GeometryDrawing.Geometry>
              <GeometryGroup>
                <LineGeometry StartPoint="0,0" EndPoint="32,0"/>
                <LineGeometry StartPoint="0,0" EndPoint="0,32"/>
              </GeometryGroup>
            </GeometryDrawing.Geometry>
          </GeometryDrawing>
        </DrawingGroup>
      </DrawingBrush.Drawing>
    </DrawingBrush>

    <!-- Crisp geometric navigation button -->
    <Style x:Key="NavBtn" TargetType="RadioButton">
      <Setter Property="Foreground" Value="#8BA5C2"/>
      <Setter Property="Background" Value="Transparent"/>
      <Setter Property="FontFamily" Value="Consolas"/>
      <Setter Property="FontSize" Value="13"/>
      <Setter Property="FontWeight" Value="Bold"/>
      <Setter Property="Height" Value="46"/>
      <Setter Property="Margin" Value="0,3,0,3"/>
      <Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="RadioButton">
            <Grid>
              <Border x:Name="Bg" Background="{TemplateBinding Background}" BorderBrush="Transparent" BorderThickness="1">
                <Grid>
                  <Rectangle x:Name="Accent" Width="4" HorizontalAlignment="Left" Fill="Transparent"/>
                  <ContentPresenter VerticalAlignment="Center" Margin="18,0,12,0"/>
                </Grid>
              </Border>
            </Grid>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True">
                <Setter TargetName="Bg" Property="Background" Value="#132238"/>
                <Setter Property="Foreground" Value="#E8F4FF"/>
              </Trigger>
              <Trigger Property="IsChecked" Value="True">
                <Setter TargetName="Bg" Property="Background" Value="#122740"/>
                <Setter TargetName="Bg" Property="BorderBrush" Value="#00DCFF"/>
                <Setter TargetName="Accent" Property="Fill" Value="#00DCFF"/>
                <Setter Property="Foreground" Value="#FFFFFF"/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>

    <!-- Primary Chamfered Action Button (true transparent chamfered polygon) -->
    <Style x:Key="PrimaryBtn" TargetType="Button">
      <Setter Property="Foreground" Value="#05111B"/>
      <Setter Property="Background" Value="#00DCFF"/>
      <Setter Property="FontFamily" Value="Consolas"/>
      <Setter Property="FontWeight" Value="Bold"/>
      <Setter Property="FontSize" Value="13"/>
      <Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Padding" Value="18,10"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="Button">
            <Grid Background="Transparent">
              <Path x:Name="Bd" Fill="{TemplateBinding Background}" Stroke="#88F5FF" StrokeThickness="1" SnapsToDevicePixels="True"/>
              <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center" Margin="{TemplateBinding Padding}"/>
            </Grid>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True">
                <Setter TargetName="Bd" Property="Fill" Value="#3AE9FF"/>
                <Setter TargetName="Bd" Property="Stroke" Value="#C8FAFF"/>
              </Trigger>
              <Trigger Property="IsPressed" Value="True">
                <Setter TargetName="Bd" Property="Fill" Value="#00B5D4"/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>

    <!-- Secondary Tactical Outline Button -->
    <Style x:Key="OutlineBtn" TargetType="Button">
      <Setter Property="Foreground" Value="#E4F2FF"/>
      <Setter Property="Background" Value="#122136"/>
      <Setter Property="BorderBrush" Value="#254A70"/>
      <Setter Property="FontFamily" Value="Consolas"/>
      <Setter Property="FontWeight" Value="SemiBold"/>
      <Setter Property="FontSize" Value="12"/>
      <Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Padding" Value="12,7"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="Button">
            <Border x:Name="Bd" Background="{TemplateBinding Background}" BorderBrush="{TemplateBinding BorderBrush}" BorderThickness="1">
              <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center" Margin="{TemplateBinding Padding}"/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True">
                <Setter TargetName="Bd" Property="Background" Value="#1A3250"/>
                <Setter TargetName="Bd" Property="BorderBrush" Value="#00DCFF"/>
              </Trigger>
              <Trigger Property="IsPressed" Value="True">
                <Setter TargetName="Bd" Property="Background" Value="#0E1D30"/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>

    <!-- Dark Tactical ComboBox -->
    <Style TargetType="ComboBox">
      <Setter Property="Background" Value="#0C1625"/>
      <Setter Property="Foreground" Value="#F2F7FC"/>
      <Setter Property="BorderBrush" Value="#244468"/>
      <Setter Property="BorderThickness" Value="1"/>
      <Setter Property="Height" Value="32"/>
      <Setter Property="Padding" Value="8,4"/>
      <Setter Property="FontSize" Value="12.5"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="ComboBox">
            <Grid>
              <ToggleButton Name="ToggleButton" Background="{TemplateBinding Background}" BorderBrush="{TemplateBinding BorderBrush}"
                            BorderThickness="1" Focusable="False" IsChecked="{Binding Path=IsDropDownOpen, Mode=TwoWay, RelativeSource={RelativeSource TemplatedParent}}"
                            ClickMode="Press">
                <ToggleButton.Template>
                  <ControlTemplate TargetType="ToggleButton">
                    <Border x:Name="Border" Background="{TemplateBinding Background}" BorderBrush="{TemplateBinding BorderBrush}" BorderThickness="1">
                      <Grid>
                        <Grid.ColumnDefinitions><ColumnDefinition/><ColumnDefinition Width="26"/></Grid.ColumnDefinitions>
                        <Path Grid.Column="1" Data="M 0 0 L 4 5 L 8 0 Z" Fill="#00DCFF" HorizontalAlignment="Center" VerticalAlignment="Center"/>
                      </Grid>
                    </Border>
                    <ControlTemplate.Triggers>
                      <Trigger Property="IsMouseOver" Value="True">
                        <Setter TargetName="Border" Property="BorderBrush" Value="#00DCFF"/>
                      </Trigger>
                    </ControlTemplate.Triggers>
                  </ControlTemplate>
                </ToggleButton.Template>
              </ToggleButton>
              <ContentPresenter Name="ContentSite" IsHitTestVisible="False" Content="{TemplateBinding SelectionBoxItem}"
                                ContentTemplate="{TemplateBinding SelectionBoxItemTemplate}"
                                Margin="10,0,28,0" VerticalAlignment="Center" HorizontalAlignment="Left"/>
              <Popup Name="Popup" Placement="Bottom" IsOpen="{TemplateBinding IsDropDownOpen}" AllowsTransparency="True" Focusable="False" PopupAnimation="Slide">
                <Border Name="DropDownBorder" MinWidth="{TemplateBinding ActualWidth}" MaxHeight="260"
                        Background="#0E1A2C" BorderBrush="#00DCFF" BorderThickness="1">
                  <ScrollViewer Margin="2" SnapsToDevicePixels="True">
                    <StackPanel IsItemsHost="True" KeyboardNavigation.DirectionalNavigation="Contained"/>
                  </ScrollViewer>
                </Border>
              </Popup>
            </Grid>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>

    <Style TargetType="ComboBoxItem">
      <Setter Property="Foreground" Value="#E6F1FC"/>
      <Setter Property="Background" Value="#0E1A2C"/>
      <Setter Property="Padding" Value="10,6"/>
      <Setter Property="FontSize" Value="12.5"/>
      <Style.Triggers>
        <Trigger Property="IsHighlighted" Value="True">
          <Setter Property="Background" Value="#143757"/>
          <Setter Property="Foreground" Value="#FFFFFF"/>
        </Trigger>
      </Style.Triggers>
    </Style>

    <Style TargetType="TextBox">
      <Setter Property="Background" Value="#0B1422"/>
      <Setter Property="Foreground" Value="#F2F7FC"/>
      <Setter Property="CaretBrush" Value="#00DCFF"/>
      <Setter Property="BorderBrush" Value="#244468"/>
      <Setter Property="BorderThickness" Value="1"/>
      <Setter Property="Padding" Value="8,6"/>
      <Setter Property="FontFamily" Value="Consolas"/>
      <Setter Property="FontSize" Value="12"/>
    </Style>

    <Style TargetType="CheckBox">
      <Setter Property="Foreground" Value="#D6E6F8"/>
      <Setter Property="FontSize" Value="12.5"/>
      <Setter Property="Margin" Value="0,4"/>
    </Style>

    <!-- Tactical World Trigger Hover ToolTip (standard 0.5s hover delay) -->
    <Style TargetType="ToolTip">
      <Setter Property="Background" Value="#0A1524"/>
      <Setter Property="Foreground" Value="#EAF4FF"/>
      <Setter Property="BorderBrush" Value="#00DCFF"/>
      <Setter Property="BorderThickness" Value="1"/>
      <Setter Property="Padding" Value="10,7"/>
      <Setter Property="FontFamily" Value="Segoe UI"/>
      <Setter Property="FontSize" Value="12"/>
      <Setter Property="HasDropShadow" Value="True"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="ToolTip">
            <Border Background="{TemplateBinding Background}" BorderBrush="{TemplateBinding BorderBrush}" BorderThickness="1" MaxWidth="340" SnapsToDevicePixels="True">
              <Grid>
                <Rectangle Width="3" Fill="#00DCFF" HorizontalAlignment="Left"/>
                <TextBlock Text="{TemplateBinding Content}" Foreground="{TemplateBinding Foreground}" TextWrapping="Wrap" Margin="11,7,10,7"/>
              </Grid>
            </Border>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>
  </Window.Resources>

  <!-- Outer Chamfered Frame -->
  <Border Background="{StaticResource TacticalGridBrush}" BorderBrush="#00DCFF" BorderThickness="1.5">
    <Grid>
      <Grid.RowDefinitions>
        <RowDefinition Height="52"/>
        <RowDefinition Height="*"/>
        <RowDefinition Height="34"/>
      </Grid.RowDefinitions>

      <!-- TOP TACTICAL HEADER BAR -->
      <Border x:Name="TitleBar" Grid.Row="0" Background="#0D1626" BorderBrush="#1D3654" BorderThickness="0,0,0,1">
        <Grid Margin="18,0,12,0">
          <StackPanel Orientation="Horizontal" VerticalAlignment="Center">
            <Polygon Points="0,8 8,0 16,8 8,16" Fill="#00DCFF" VerticalAlignment="Center" Margin="0,0,10,0"/>
            <TextBlock Text="THANOS LARP" FontFamily="Consolas" FontWeight="Bold" FontSize="18" Foreground="#FFFFFF" VerticalAlignment="Center"/>
            <Border Background="#112C44" BorderBrush="#00DCFF" BorderThickness="1" Margin="14,0,0,0" Padding="8,2" VerticalAlignment="Center">
              <TextBlock Text="TACTICAL RUNTIME // v1.15-CUSTOM" FontFamily="Consolas" FontSize="10.5" Foreground="#00DCFF"/>
            </Border>
          </StackPanel>
          <StackPanel Orientation="Horizontal" HorizontalAlignment="Right" VerticalAlignment="Center">
            <TextBlock x:Name="HdrHwLabel" FontFamily="Consolas" FontSize="11" Foreground="#8BA5C2" VerticalAlignment="Center" Margin="0,0,18,0"/>
            <Button x:Name="BtnMin" Content="—" Width="32" Height="28" Style="{StaticResource OutlineBtn}" Padding="0" Margin="0,0,6,0"/>
            <Button x:Name="BtnClose" Content="✕" Width="32" Height="28" Style="{StaticResource OutlineBtn}" Padding="0" Foreground="#FF6B7B"/>
          </StackPanel>
        </Grid>
      </Border>

      <!-- MAIN BODY: LEFT NAV + CONTENT -->
      <Grid Grid.Row="1">
        <Grid.ColumnDefinitions>
          <ColumnDefinition Width="236"/>
          <ColumnDefinition Width="*"/>
        </Grid.ColumnDefinitions>

        <!-- LEFT NAVIGATION RAIL -->
        <Border Grid.Column="0" Background="{StaticResource BgRail}" BorderBrush="#1B324E" BorderThickness="0,0,1,0" Padding="12,16">
          <DockPanel LastChildFill="True">
            <StackPanel DockPanel.Dock="Top">
              <TextBlock Text="MODULES" FontFamily="Consolas" FontSize="10.5" Foreground="#4E7399" Margin="8,0,0,8"/>
              <RadioButton x:Name="NavCore"  Content="01 // LAUNCH CORE"       Style="{StaticResource NavBtn}" IsChecked="True"/>
              <RadioButton x:Name="NavTex"   Content="02 // DISPLAY &amp; TEX" Style="{StaticResource NavBtn}"/>
              <RadioButton x:Name="NavPerf"  Content="03 // PERF &amp; RAM"    Style="{StaticResource NavBtn}"/>
              <RadioButton x:Name="NavCache" Content="04 // CACHE MANAGER"     Style="{StaticResource NavBtn}"/>
              <RadioButton x:Name="NavMods"  Content="05 // CONTROLS &amp; MOD" Style="{StaticResource NavBtn}"/>
            </StackPanel>

            <!-- BOTTOM TELEMETRY CARD -->
            <Border DockPanel.Dock="Bottom" VerticalAlignment="Bottom" Background="#0D192A" BorderBrush="#1E3654" BorderThickness="1" Padding="12">
              <StackPanel>
                <TextBlock Text="CACHE STATUS" FontFamily="Consolas" FontSize="10" Foreground="#6D8FB3"/>
                <TextBlock x:Name="SideCacheBadge" Text="SCANNING" FontFamily="Consolas" FontSize="10.5" FontWeight="Bold" Foreground="#00DCFF" TextWrapping="Wrap" Margin="0,2,0,6"/>
                <TextBlock x:Name="SideCacheStats" FontFamily="Consolas" FontSize="10.5" Foreground="#D4E6FA" TextWrapping="Wrap" Margin="0,0,0,8"/>
                <Separator Background="#1B324E" Margin="0,0,0,8"/>
                <TextBlock Text="ACTIVE ENGINE" FontFamily="Consolas" FontSize="10" Foreground="#6D8FB3"/>
                <TextBlock x:Name="SideEngineStatus" Text="bin\Thanos Larp.exe" FontFamily="Consolas" FontSize="10.5" Foreground="#20E389" Margin="0,2,0,0"/>
              </StackPanel>
            </Border>
          </DockPanel>
        </Border>

        <!-- RIGHT CONTENT AREA -->
        <Grid Grid.Column="1" Margin="20,16,20,16">

          <!-- PAGE 1: LAUNCH CORE -->
          <ScrollViewer x:Name="PageCore" VerticalScrollBarVisibility="Auto">
            <StackPanel>
              <TextBlock Text="01 // LAUNCH CORE" FontFamily="Consolas" FontSize="17" FontWeight="Bold" Foreground="#FFFFFF" Margin="0,0,0,12"/>

              <!-- Directories Card -->
              <Border Background="{StaticResource BgCard}" BorderBrush="{StaticResource LineSoft}" BorderThickness="1" Margin="0,0,0,14">
                <Grid>
                  <Rectangle Width="3" Fill="#00DCFF" HorizontalAlignment="Left"/>
                  <StackPanel Margin="16,14">
                    <TextBlock Text="PATHS &amp; SHARED CACHE" FontFamily="Consolas" FontSize="11.5" FontWeight="Bold" Foreground="#00DCFF" Margin="0,0,0,10"/>
                    <TextBlock Text="Game Directory (contains MicrosoftGame.Config)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/>
                    <Grid Margin="0,0,0,10">
                      <Grid.ColumnDefinitions><ColumnDefinition Width="*"/><ColumnDefinition Width="Auto"/></Grid.ColumnDefinitions>
                      <TextBox x:Name="TxtGameDir" Grid.Column="0"/>
                      <Button x:Name="BtnBrowseGame" Grid.Column="1" Content="BROWSE" Style="{StaticResource OutlineBtn}" Margin="8,0,0,0"/>
                    </Grid>
                    <TextBlock x:Name="LblTitleDetected" FontFamily="Consolas" FontSize="11" Foreground="#20E389" Margin="0,-6,0,10"/>

                    <TextBlock Text="Cache Directory (shareable with other players)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/>
                    <Grid Margin="0,0,0,8">
                      <Grid.ColumnDefinitions>
                        <ColumnDefinition Width="*"/>
                        <ColumnDefinition Width="Auto"/>
                        <ColumnDefinition Width="Auto"/>
                        <ColumnDefinition Width="Auto"/>
                      </Grid.ColumnDefinitions>
                      <TextBox x:Name="TxtCacheDirCore" Grid.Column="0"/>
                      <Button x:Name="BtnBrowseCacheCore" Grid.Column="1" Content="BROWSE" Style="{StaticResource OutlineBtn}" Margin="8,0,0,0"/>
                      <Button x:Name="BtnMakeCompatCore" Grid.Column="2" Content="MAKE COMPATIBLE" Style="{StaticResource OutlineBtn}" BorderBrush="#00DCFF" Foreground="#00DCFF" Margin="8,0,0,0"/>
                      <Button x:Name="BtnOpenCacheCore" Grid.Column="3" Content="OPEN" Style="{StaticResource OutlineBtn}" Margin="8,0,0,0"/>
                    </Grid>
                    <Border x:Name="CoreCompatBanner" Background="#0C2133" BorderBrush="#1C4669" BorderThickness="1" Padding="10,7">
                      <TextBlock x:Name="LblCoreCacheSummary" FontFamily="Consolas" FontSize="11.5" Foreground="#D4ECFF" TextWrapping="Wrap"/>
                    </Border>
                  </StackPanel>
                </Grid>
              </Border>

              <!-- Core Runtime Options -->
              <Border Background="{StaticResource BgCard}" BorderBrush="{StaticResource LineSoft}" BorderThickness="1" Margin="0,0,0,14">
                <Grid>
                  <Rectangle Width="3" Fill="#00DCFF" HorizontalAlignment="Left"/>
                  <StackPanel Margin="16,14">
                    <TextBlock Text="RUNTIME CONFIGURATION" FontFamily="Consolas" FontSize="11.5" FontWeight="Bold" Foreground="#00DCFF" Margin="0,0,0,10"/>
                    <UniformGrid Columns="3">
                      <StackPanel Margin="0,0,12,10"><TextBlock Text="Profile" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbProfile"/></StackPanel>
                      <StackPanel Margin="0,0,12,10"><TextBlock Text="Console Target" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbConsole"/></StackPanel>
                      <StackPanel Margin="0,0,0,10"><TextBlock Text="Resolution" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbResolution"/></StackPanel>
                      <StackPanel Margin="0,0,12,0"><TextBlock Text="Window Mode" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbWindow"/></StackPanel>
                      <StackPanel Margin="0,0,12,0"><TextBlock Text="Intro Video" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbIntro"/></StackPanel>
                      <StackPanel Margin="0,0,0,0"><TextBlock Text="Compile Mode" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbCompileCore"/></StackPanel>
                      <StackPanel Margin="0,10,12,0"><TextBlock Text="Precompile Scope" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbPrecompileScope"/></StackPanel>
                    </UniformGrid>
                  </StackPanel>
                </Grid>
              </Border>

              <!-- Launch Summary & Primary Controls -->
              <Border Background="#0D192B" BorderBrush="#00DCFF" BorderThickness="1" Padding="16">
                <StackPanel>
                  <TextBlock Text="LAUNCH PAYLOAD SUMMARY" FontFamily="Consolas" FontSize="10.5" Foreground="#00DCFF" Margin="0,0,0,4"/>
                  <TextBlock x:Name="LblLaunchSummary" FontFamily="Consolas" FontSize="12" Foreground="#F0F7FF" TextWrapping="Wrap" Margin="0,0,0,14"/>
                  <StackPanel Orientation="Horizontal">
                    <Button x:Name="BtnLaunch" Content="▶  LAUNCH GAME" Style="{StaticResource PrimaryBtn}" Width="220" Height="44" FontSize="14"/>
                    <Button x:Name="BtnPrecompileCore" Content="PRECOMPILE PIPELINES" Style="{StaticResource OutlineBtn}" Height="44" Margin="12,0,0,0"/>
                    <Button x:Name="BtnSaveCore" Content="SAVE CONFIG" Style="{StaticResource OutlineBtn}" Height="44" Margin="12,0,0,0"/>
                    <Button x:Name="BtnStabilityFirst" Content="STABILITY FIRST" Style="{StaticResource OutlineBtn}" BorderBrush="#FFB020" Foreground="#FFB020" Height="44" Margin="12,0,0,0"/>
                  </StackPanel>
                  <StackPanel Orientation="Horizontal" Margin="0,10,0,0">
                    <Button x:Name="BtnCheckUpdates" Content="CHECK FOR UPDATES" Style="{StaticResource OutlineBtn}" BorderBrush="#20E389" Foreground="#20E389" Height="34"/>
                    <Button x:Name="BtnOpenLogsCore" Content="OPEN LOGS FOLDER" Style="{StaticResource OutlineBtn}" Height="34" Margin="12,0,0,0"/>
                    <Button x:Name="BtnExportLauncher" Content="EXPORT SETTINGS" Style="{StaticResource OutlineBtn}" BorderBrush="#00DCFF" Foreground="#00DCFF" Height="34" Margin="12,0,0,0"/>
                    <Button x:Name="BtnImportLauncher" Content="IMPORT SETTINGS" Style="{StaticResource OutlineBtn}" BorderBrush="#00DCFF" Foreground="#00DCFF" Height="34" Margin="12,0,0,0"/>
                  </StackPanel>
                </StackPanel>
              </Border>
            </StackPanel>
          </ScrollViewer>

          <!-- PAGE 2: DISPLAY & TEXTURES -->
          <ScrollViewer x:Name="PageTex" Visibility="Collapsed" VerticalScrollBarVisibility="Auto">
            <StackPanel>
              <TextBlock Text="02 // DISPLAY &amp; TEXTURE QUALITY" FontFamily="Consolas" FontSize="17" FontWeight="Bold" Foreground="#FFFFFF" Margin="0,0,0,12"/>

              <Border Background="{StaticResource BgCard}" BorderBrush="{StaticResource LineSoft}" BorderThickness="1" Margin="0,0,0,14">
                <Grid>
                  <Rectangle Width="3" Fill="#00DCFF" HorizontalAlignment="Left"/>
                  <StackPanel Margin="16,14">
                    <TextBlock Text="UPSCALING &amp; SHARPNESS" FontFamily="Consolas" FontSize="11.5" FontWeight="Bold" Foreground="#00DCFF" Margin="0,0,0,10"/>
                    <UniformGrid Columns="2">
                      <StackPanel Margin="0,0,14,10"><TextBlock Text="Upscaler" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbUpscaler"/></StackPanel>
                      <StackPanel Margin="0,0,0,10"><TextBlock Text="Upscale Quality (includes Native)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbUpscaleQuality"/></StackPanel>
                      <StackPanel Margin="0,0,14,0"><TextBlock Text="Upscaler Sharpening" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbSharpening"/></StackPanel>
                      <StackPanel Margin="0,0,0,0"><TextBlock Text="FSR Version (AMD)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbFsrVersion"/></StackPanel>
                    </UniformGrid>
                  </StackPanel>
                </Grid>
              </Border>

              <Border Background="{StaticResource BgCard}" BorderBrush="{StaticResource LineSoft}" BorderThickness="1" Margin="0,0,0,14">
                <Grid>
                  <Rectangle Width="3" Fill="#20E389" HorizontalAlignment="Left"/>
                  <StackPanel Margin="16,14">
                    <TextBlock Text="TEXTURE FIDELITY (ZERO-COST SHARPNESS)" FontFamily="Consolas" FontSize="11.5" FontWeight="Bold" Foreground="#20E389" Margin="0,0,0,10"/>
                    <UniformGrid Columns="2">
                      <StackPanel Margin="0,0,14,10"><TextBlock Text="Texture Detail" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbTexDetail"/></StackPanel>
                      <StackPanel Margin="0,0,0,10"><TextBlock Text="Texture Streaming Quality" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbTexStreaming"/></StackPanel>
                      <StackPanel Margin="0,0,14,10"><TextBlock Text="Anisotropic Filtering Floor" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbAniso"/></StackPanel>
                      <StackPanel Margin="0,0,0,10"><TextBlock Text="Manual Mip LOD Bias (negative = sharper)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbMipBias"/></StackPanel>
                    </UniformGrid>
                    <TextBlock Text="Note: BC7 dictionary 1-pixel alignment fix is built into bin\Thanos Larp.exe automatically." FontFamily="Consolas" FontSize="11" Foreground="#7EA5C9" Margin="0,4,0,0"/>
                  </StackPanel>
                </Grid>
              </Border>

              <Border Background="{StaticResource BgCard}" BorderBrush="{StaticResource LineSoft}" BorderThickness="1">
                <Grid>
                  <Rectangle Width="3" Fill="#00DCFF" HorizontalAlignment="Left"/>
                  <StackPanel Margin="16,14">
                    <TextBlock Text="LIGHTING &amp; CAMERA" FontFamily="Consolas" FontSize="11.5" FontWeight="Bold" Foreground="#00DCFF" Margin="0,0,0,10"/>
                    <UniformGrid Columns="3">
                      <StackPanel Margin="0,0,12,10"><TextBlock Text="Global Illumination" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbGI"/></StackPanel>
                      <StackPanel Margin="0,0,12,10"><TextBlock Text="Ray Tracing" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbRT"/></StackPanel>
                      <StackPanel Margin="0,0,0,10"><TextBlock Text="RT Dynamic Shadows" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbRTDyn"/></StackPanel>
                      <StackPanel Margin="0,0,12,10"><TextBlock Text="First-Person View (F7)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbFirstPerson"/></StackPanel>
                      <StackPanel Margin="0,0,12,10"><TextBlock Text="Ultimate Edition" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbUltimate"/></StackPanel>
                      <StackPanel Margin="0,0,12,10"><TextBlock Text="Motion Blur" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbMotionBlur"/></StackPanel>
                      <StackPanel Margin="0,0,0,10"><TextBlock Text="Distant Detail (Far LODs)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbDistantDetail"/></StackPanel>
                      <StackPanel Margin="0,0,12,10"><TextBlock Text="Effects FPS Preset" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbEffectsPreset"/></StackPanel>
                      <StackPanel Margin="0,0,12,10"><TextBlock Text="RT Lighting FPS Preset" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbLightingPreset"/></StackPanel>
                      <StackPanel Margin="0,0,0,10"><TextBlock Text="Reflection Quality" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbReflectionQuality"/></StackPanel>
                      <StackPanel Margin="0,0,12,0"><TextBlock Text="Vignette" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbVignette"/></StackPanel>
                      <StackPanel Margin="0,0,12,0"><TextBlock Text="Depth of Field" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbDepthOfField"/></StackPanel>
                      <StackPanel Margin="0,0,0,0"><TextBlock Text="Menu Language" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbLanguage"/></StackPanel>
                    </UniformGrid>
                  </StackPanel>
                </Grid>
              </Border>
            </StackPanel>
          </ScrollViewer>

          <!-- PAGE 3: PERFORMANCE & RAM -->
          <ScrollViewer x:Name="PagePerf" Visibility="Collapsed" VerticalScrollBarVisibility="Auto">
            <StackPanel>
              <TextBlock Text="03 // PERFORMANCE, PACING &amp; RAM RESIDENCY" FontFamily="Consolas" FontSize="17" FontWeight="Bold" Foreground="#FFFFFF" Margin="0,0,0,12"/>

              <Border Background="{StaticResource BgCard}" BorderBrush="{StaticResource LineSoft}" BorderThickness="1" Margin="0,0,0,14">
                <Grid>
                  <Rectangle Width="3" Fill="#00DCFF" HorizontalAlignment="Left"/>
                  <StackPanel Margin="16,14">
                    <TextBlock Text="FRAME PACING &amp; LATENCY" FontFamily="Consolas" FontSize="11.5" FontWeight="Bold" Foreground="#00DCFF" Margin="0,0,0,10"/>
                    <UniformGrid Columns="3">
                      <StackPanel Margin="0,0,12,10"><TextBlock Text="Frame Rate Cap" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbFrameRate"/></StackPanel>
                      <StackPanel Margin="0,0,12,10"><TextBlock Text="Frame Generation" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbFrameGen"/></StackPanel>
                      <StackPanel Margin="0,0,0,10"><TextBlock Text="Low Latency (Anti-Lag 2 / Reflex)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbAntiLag"/></StackPanel>
                      <StackPanel Margin="0,0,12,0"><TextBlock Text="Even Frame Pacing" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbEvenPacing"/></StackPanel>
                      <StackPanel Margin="0,0,12,0"><TextBlock Text="Close-List Crash Recovery" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbCloseRecover"/></StackPanel>
                      <StackPanel Margin="0,0,0,0"><TextBlock Text="Performance Overlay (F9)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbOverlay"/></StackPanel>
                    </UniformGrid>
                  </StackPanel>
                </Grid>
              </Border>

              <Border Background="{StaticResource BgCard}" BorderBrush="{StaticResource LineSoft}" BorderThickness="1" Margin="0,0,0,14">
                <Grid>
                  <Rectangle Width="3" Fill="#20E389" HorizontalAlignment="Left"/>
                  <StackPanel Margin="16,14">
                    <TextBlock Text="HIGH-RAM &amp; GPU MEMORY TUNING" FontFamily="Consolas" FontSize="11.5" FontWeight="Bold" Foreground="#20E389" Margin="0,0,0,10"/>
                    <UniformGrid Columns="2">
                      <StackPanel Margin="0,0,14,10"><TextBlock Text="High-RAM Residency Mode" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbHighRam"/></StackPanel>
                      <StackPanel Margin="0,0,0,10"><TextBlock Text="Direct GPU Heap Feed (SAM/ReBAR)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbDirectFeed"/></StackPanel>
                      <StackPanel Margin="0,0,14,10"><TextBlock Text="DirectStorage Staging (MB)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbDStorageMB"/></StackPanel>
                      <StackPanel Margin="0,0,0,10"><TextBlock Text="Kept Mip Texture Cache (MB)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbKeptMipMB"/></StackPanel>
                    </UniformGrid>
                    <TextBlock Text="High-RAM mode keeps host shadow copies, 768 MB snapshot pool, 128 MB reaper budget, and upload arenas resident longer to avoid city re-copy stalls, while keeping a 768 MB safety floor." FontSize="11.5" Foreground="#8BA5C2" TextWrapping="Wrap"/>
                  </StackPanel>
                </Grid>
              </Border>

              <Border Background="{StaticResource BgCard}" BorderBrush="{StaticResource LineSoft}" BorderThickness="1">
                <Grid>
                  <Rectangle Width="3" Fill="#FFB020" HorizontalAlignment="Left"/>
                  <StackPanel Margin="16,14">
                    <TextBlock Text="STABILITY &amp; SHADER KEY SWITCHES" FontFamily="Consolas" FontSize="11.5" FontWeight="Bold" Foreground="#FFB020" Margin="0,0,0,10"/>
                    <UniformGrid Columns="3">
                      <StackPanel Margin="0,0,12,10"><TextBlock Text="AMD Crash Fix (AMD GPUs only)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbCrashFix"/></StackPanel>
                      <StackPanel Margin="0,0,12,10"><TextBlock Text="Async Game Saves" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbAsyncSaves"/></StackPanel>
                      <StackPanel Margin="0,0,0,10"><TextBlock Text="GPU Crash Telemetry (DRED)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbCrashData"/></StackPanel>
                      <StackPanel Margin="0,0,12,10"><TextBlock Text="Swap Chain Buffers" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbSwapBuffers"/></StackPanel>
                      <StackPanel Margin="0,0,12,10"><TextBlock Text="Buffer Copies Ahead (Exp.)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbBufferAhead"/></StackPanel>
                      <StackPanel Margin="0,0,0,10"><TextBlock Text="Send Lists As Prepared (Exp.)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbSendAsPrepared"/></StackPanel>
                      <StackPanel Margin="0,0,12,10"><TextBlock x:Name="LblFrameGenVersion" Text="Frame Gen Version" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbFsrFgVersion"/></StackPanel>
                      <StackPanel Margin="0,0,12,10"><TextBlock Text="Shader Wave Width" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbWaveLanes"/></StackPanel>
                      <StackPanel Margin="0,0,0,10"><TextBlock Text="Shader Build Threads" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbPreloadThreads"/></StackPanel>
                      <StackPanel Margin="0,0,12,0"><TextBlock Text="CPU Cores Affinity" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbCpuCores"/></StackPanel>
                      <StackPanel Margin="0,0,12,0"><TextBlock Text="Keep Drawn Pipelines" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbKeepDrawn"/></StackPanel>
                    </UniformGrid>
                  </StackPanel>
                </Grid>
              </Border>
            </StackPanel>
          </ScrollViewer>

          <!-- PAGE 4: CACHE MANAGER -->
          <ScrollViewer x:Name="PageCache" Visibility="Collapsed" VerticalScrollBarVisibility="Auto">
            <StackPanel>
              <TextBlock Text="04 // CACHE DIRECTORY &amp; COMPATIBILITY ENGINE" FontFamily="Consolas" FontSize="17" FontWeight="Bold" Foreground="#FFFFFF" Margin="0,0,0,12"/>

              <Border Background="{StaticResource BgCard}" BorderBrush="{StaticResource LineSoft}" BorderThickness="1" Margin="0,0,0,14">
                <Grid>
                  <Rectangle Width="3" Fill="#00DCFF" HorizontalAlignment="Left"/>
                  <StackPanel Margin="16,14">
                    <TextBlock Text="ACTIVE CACHE DIRECTORY" FontFamily="Consolas" FontSize="11.5" FontWeight="Bold" Foreground="#00DCFF" Margin="0,0,0,8"/>
                    <Grid Margin="0,0,0,10">
                      <Grid.ColumnDefinitions>
                        <ColumnDefinition Width="*"/>
                        <ColumnDefinition Width="Auto"/>
                        <ColumnDefinition Width="Auto"/>
                        <ColumnDefinition Width="Auto"/>
                      </Grid.ColumnDefinitions>
                      <TextBox x:Name="TxtCacheDirMgr" Grid.Column="0"/>
                      <Button x:Name="BtnBrowseCacheMgr" Grid.Column="1" Content="BROWSE" Style="{StaticResource OutlineBtn}" Margin="8,0,0,0"/>
                      <Button x:Name="BtnDefaultCacheMgr" Grid.Column="2" Content="LOCAL \CACHE" Style="{StaticResource OutlineBtn}" Margin="8,0,0,0"/>
                      <Button x:Name="BtnRefreshCache" Grid.Column="3" Content="SCAN" Style="{StaticResource OutlineBtn}" Margin="8,0,0,0"/>
                    </Grid>

                    <!-- 4-tile telemetry strip -->
                    <UniformGrid Columns="4" Margin="0,0,0,12">
                      <Border Background="#0C1625" BorderBrush="#1C3450" BorderThickness="1" Padding="10" Margin="0,0,8,0">
                        <StackPanel>
                          <TextBlock Text="SHADERS" FontFamily="Consolas" FontSize="10" Foreground="#6D8FB3"/>
                          <TextBlock x:Name="StatShaders" Text="0" FontFamily="Consolas" FontSize="14" FontWeight="Bold" Foreground="#FFFFFF" Margin="0,3,0,0"/>
                        </StackPanel>
                      </Border>
                      <Border Background="#0C1625" BorderBrush="#1C3450" BorderThickness="1" Padding="10" Margin="0,0,8,0">
                        <StackPanel>
                          <TextBlock Text="PIPELINE LISTS" FontFamily="Consolas" FontSize="10" Foreground="#6D8FB3"/>
                          <TextBlock x:Name="StatPipes" Text="NONE" FontFamily="Consolas" FontSize="14" FontWeight="Bold" Foreground="#FFFFFF" Margin="0,3,0,0"/>
                        </StackPanel>
                      </Border>
                      <Border Background="#0C1625" BorderBrush="#1C3450" BorderThickness="1" Padding="10" Margin="0,0,8,0">
                        <StackPanel>
                          <TextBlock Text="GPU PSO BLOBS" FontFamily="Consolas" FontSize="10" Foreground="#6D8FB3"/>
                          <TextBlock x:Name="StatBlobs" Text="0" FontFamily="Consolas" FontSize="14" FontWeight="Bold" Foreground="#FFFFFF" Margin="0,3,0,0"/>
                        </StackPanel>
                      </Border>
                      <Border Background="#0C1625" BorderBrush="#1C3450" BorderThickness="1" Padding="10">
                        <StackPanel>
                          <TextBlock Text="DSTORAGE STORE" FontFamily="Consolas" FontSize="10" Foreground="#6D8FB3"/>
                          <TextBlock x:Name="StatDStorage" Text="0 B" FontFamily="Consolas" FontSize="14" FontWeight="Bold" Foreground="#FFFFFF" Margin="0,3,0,0"/>
                        </StackPanel>
                      </Border>
                    </UniformGrid>

                    <Border Background="#0B1626" BorderBrush="#234568" BorderThickness="1" Padding="12" Margin="0,0,0,12">
                      <StackPanel>
                        <DockPanel Margin="0,0,0,6">
                          <TextBlock Text="COMPATIBILITY VERDICT" FontFamily="Consolas" FontSize="11" Foreground="#7CA1C4"/>
                          <TextBlock x:Name="LblMgrVerdict" Text="SCANNING" FontFamily="Consolas" FontSize="12" FontWeight="Bold" Foreground="#00DCFF" HorizontalAlignment="Right"/>
                        </DockPanel>
                        <TextBlock x:Name="LblMgrIssues" FontFamily="Consolas" FontSize="11.5" Foreground="#D4E8FF" TextWrapping="Wrap"/>
                      </StackPanel>
                    </Border>

                    <UniformGrid Columns="2" Margin="0,0,0,12">
                      <CheckBox x:Name="ChkStripBlobs" Content="Archive mismatched GPU/driver blobs automatically" IsChecked="True"/>
                      <CheckBox x:Name="ChkAdoptFlags" Content="Align CrashFix flag to imported cache manifest" IsChecked="True"/>
                      <CheckBox x:Name="ChkExportBlobs" Content="Include GPU blobs when exporting share pack" IsChecked="False"/>
                      <CheckBox x:Name="ChkExportDStorage" Content="Include DStorage texture store in share pack" IsChecked="False"/>
                    </UniformGrid>

                    <WrapPanel>
                      <Button x:Name="BtnMakeCompatMgr" Content="◆ MAKE CACHE COMPATIBLE" Style="{StaticResource PrimaryBtn}" Margin="0,0,10,8"/>
                      <Button x:Name="BtnImportCache" Content="IMPORT &amp; MERGE CACHE" Style="{StaticResource OutlineBtn}" BorderBrush="#00DCFF" Foreground="#00DCFF" Margin="0,0,10,8"/>
                      <Button x:Name="BtnExportCache" Content="EXPORT SHARE PACK" Style="{StaticResource OutlineBtn}" BorderBrush="#20E389" Foreground="#20E389" Margin="0,0,10,8"/>
                      <Button x:Name="BtnSyncLocal" Content="SYNC LOCAL CACHE" Style="{StaticResource OutlineBtn}" Margin="0,0,10,8"/>
                      <Button x:Name="BtnPrecompileMgr" Content="PRECOMPILE PIPELINES" Style="{StaticResource OutlineBtn}" Margin="0,0,10,8"/>
                      <Button x:Name="BtnOpenCacheMgr" Content="OPEN FOLDER" Style="{StaticResource OutlineBtn}" Margin="0,0,0,8"/>
                    </WrapPanel>
                  </StackPanel>
                </Grid>
              </Border>

              <Border Background="#08101C" BorderBrush="#1C3450" BorderThickness="1" Padding="12">
                <StackPanel>
                  <TextBlock Text="CACHE OPERATIONS LOG" FontFamily="Consolas" FontSize="10.5" Foreground="#00DCFF" Margin="0,0,0,6"/>
                  <TextBox x:Name="TxtCacheLog" Height="130" IsReadOnly="True" VerticalScrollBarVisibility="Auto" TextWrapping="Wrap" BorderThickness="0" Background="#060C14" Foreground="#A9D4F5"/>
                </StackPanel>
              </Border>
            </StackPanel>
          </ScrollViewer>

          <!-- PAGE 5: CONTROLS & MODS -->
          <ScrollViewer x:Name="PageMods" Visibility="Collapsed" VerticalScrollBarVisibility="Auto">
            <StackPanel>
              <TextBlock Text="05 // CONTROLS, MODS &amp; UTILITIES" FontFamily="Consolas" FontSize="17" FontWeight="Bold" Foreground="#FFFFFF" Margin="0,0,0,12"/>

              <Border Background="{StaticResource BgCard}" BorderBrush="{StaticResource LineSoft}" BorderThickness="1" Margin="0,0,0,14">
                <Grid>
                  <Rectangle Width="3" Fill="#00DCFF" HorizontalAlignment="Left"/>
                  <StackPanel Margin="16,14">
                    <TextBlock Text="INPUT &amp; EXTENSIONS" FontFamily="Consolas" FontSize="11.5" FontWeight="Bold" Foreground="#00DCFF" Margin="0,0,0,10"/>
                    <UniformGrid Columns="2">
                      <StackPanel Margin="0,0,14,10"><TextBlock Text="Controls Mode" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbControls"/></StackPanel>
                      <StackPanel Margin="0,0,0,10"><TextBlock Text="Button Prompts" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbPrompts"/></StackPanel>
                      <StackPanel Margin="0,0,14,10"><TextBlock Text="Cheat Menu (Thanos Larp / Kerosene)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbModMenu"/></StackPanel>
                      <StackPanel Margin="0,0,0,10"><TextBlock Text="Ultrawide" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbUltrawide"/></StackPanel>
                      <StackPanel Margin="0,0,14,0"><TextBlock Text="Vehicle Camera Auto-Center (F8)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbVehicleAutoCenter"/></StackPanel>
                      <StackPanel Margin="0,0,0,0"><TextBlock Text="Font Spacing (launcher text)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,0,0,4"/><ComboBox x:Name="CmbFontSpacing"/></StackPanel>
                    </UniformGrid>
                    <Border Background="#0C192A" BorderBrush="#1C4669" BorderThickness="1" Padding="10,8" Margin="0,2,0,10">
                      <StackPanel>
                        <TextBlock Text="CHEAT MENU ENGINE  //  CREDITS: KEROSENE &amp; VICEHOOK" FontFamily="Consolas" FontSize="11" FontWeight="Bold" Foreground="#00DCFF"/>
                        <TextBlock Text="In-game controls: Press F3 for the 3-column Thanos Larp Hub (Cheat Menu / Settings / Real-Time Keybinds) or F5 to jump directly into the Kerosene-powered Cheat Menu (Kerosene hotkeys: F2 Ghost Observer, F4 Clean Recording, F6 Noclip, F12 First Person, so F7-F11 stay Thanos Larp's; F9 is the Performance / Diagnostics overlay). Credits: Kerosene 0.9.1-alpha (kerosene.gg / github.com/ACDevkit/Kerosene) &amp; ViceHook." FontSize="11" Foreground="#A5C2DF" TextWrapping="Wrap" Margin="0,3,0,0"/>
                      </StackPanel>
                    </Border>
                    <TextBlock Text="Extra Runtime Overrides (semicolon-separated advanced flags)" FontSize="11.5" Foreground="#9AB4CF" Margin="0,4,0,4"/>
                    <TextBox x:Name="TxtExtra"/>
                  </StackPanel>
                </Grid>
              </Border>

              <Border Background="{StaticResource BgCard}" BorderBrush="{StaticResource LineSoft}" BorderThickness="1" Margin="0,0,0,14">
                <Grid>
                  <Rectangle Width="3" Fill="#00DCFF" HorizontalAlignment="Left"/>
                  <StackPanel Margin="16,14">
                    <TextBlock Text="KEY BINDINGS (bin\bindings.ini)" FontFamily="Consolas" FontSize="11.5" FontWeight="Bold" Foreground="#00DCFF" Margin="0,0,0,4"/>
                    <TextBlock Text="Used with Mouse and keyboard controls. Separate multiple keys with commas (e.g. Space, Enter). Also editable live in-game via F3." FontSize="11" Foreground="#8BA5C2" TextWrapping="Wrap" Margin="0,0,0,10"/>
                    <UniformGrid x:Name="BindingsGrid" Columns="2"/>
                  </StackPanel>
                </Grid>
              </Border>

              <Border Background="{StaticResource BgCard}" BorderBrush="{StaticResource LineSoft}" BorderThickness="1">
                <Grid>
                  <Rectangle Width="3" Fill="#00DCFF" HorizontalAlignment="Left"/>
                  <StackPanel Margin="16,14">
                    <TextBlock Text="QUICK FOLDERS &amp; DIAGNOSTICS" FontFamily="Consolas" FontSize="11.5" FontWeight="Bold" Foreground="#00DCFF" Margin="0,0,0,10"/>
                    <WrapPanel>
                      <Button x:Name="BtnOpenLogs" Content="OPEN LOGS" Style="{StaticResource OutlineBtn}" Margin="0,0,10,6"/>
                      <Button x:Name="BtnOpenData" Content="OPEN SAVES / DATA" Style="{StaticResource OutlineBtn}" Margin="0,0,10,6"/>
                      <Button x:Name="BtnOpenRoot" Content="OPEN INSTALL DIR" Style="{StaticResource OutlineBtn}" Margin="0,0,10,6"/>
                      <Button x:Name="BtnZipLogs" Content="ZIP LOGS FOR REPORT" Style="{StaticResource OutlineBtn}" BorderBrush="#00DCFF" Foreground="#00DCFF" Margin="0,0,10,6"/>
                      <Button x:Name="BtnExportSettings" Content="EXPORT SETTINGS.INI" Style="{StaticResource OutlineBtn}" BorderBrush="#20E389" Foreground="#20E389" Margin="0,0,0,6"/>
                    </WrapPanel>
                  </StackPanel>
                </Grid>
              </Border>
            </StackPanel>
          </ScrollViewer>
        </Grid>
      </Grid>

      <!-- BOTTOM STATUS STRIP -->
      <Border Grid.Row="2" Background="#0A121F" BorderBrush="#1B324E" BorderThickness="0,1,0,0" Padding="18,0">
        <DockPanel VerticalAlignment="Center">
          <TextBlock x:Name="FooterRight" DockPanel.Dock="Right" Text="READY" FontFamily="Consolas" FontSize="10.5" Foreground="#00DCFF" Margin="14,0,0,0"/>
          <TextBlock x:Name="FooterLeft" FontFamily="Consolas" FontSize="10.5" Foreground="#7EA0C4" TextTrimming="CharacterEllipsis"/>
        </DockPanel>
      </Border>
    </Grid>
  </Border>
</Window>
'@

$Reader = New-Object System.Xml.XmlNodeReader $Xaml
$Win    = [Windows.Markup.XamlReader]::Load($Reader)
if (Test-Path -LiteralPath $IcoPath) {
    try { $Win.Icon = [Windows.Media.Imaging.BitmapFrame]::Create([Uri]::new($IcoPath)) } catch { }
}

function Find($name) { $Win.FindName($name) }

$Ui = @{}
foreach ($n in @(
    'TitleBar','HdrHwLabel','BtnMin','BtnClose',
    'NavCore','NavTex','NavPerf','NavCache','NavMods',
    'SideCacheBadge','SideCacheStats','SideEngineStatus',
    'PageCore','PageTex','PagePerf','PageCache','PageMods',
    'TxtGameDir','BtnBrowseGame','LblTitleDetected',
    'TxtCacheDirCore','BtnBrowseCacheCore','BtnMakeCompatCore','BtnOpenCacheCore','CoreCompatBanner','LblCoreCacheSummary',
    'CmbProfile','CmbConsole','CmbResolution','CmbWindow','CmbIntro','CmbCompileCore','CmbPrecompileScope',
    'LblLaunchSummary','BtnLaunch','BtnPrecompileCore','BtnSaveCore','BtnStabilityFirst','BtnCheckUpdates','BtnOpenLogsCore','BtnExportLauncher','BtnImportLauncher',
    'CmbUpscaler','CmbUpscaleQuality','CmbSharpening','CmbFsrVersion','CmbTexDetail','CmbTexStreaming','CmbAniso','CmbMipBias',
    'CmbGI','CmbRT','CmbRTDyn','CmbFirstPerson','CmbUltimate','CmbMotionBlur','CmbDistantDetail','CmbEffectsPreset','CmbLightingPreset','CmbReflectionQuality','CmbVignette','CmbDepthOfField','CmbLanguage',
    'CmbFrameRate','CmbFrameGen','CmbAntiLag','CmbEvenPacing','CmbCloseRecover','CmbOverlay',
    'CmbHighRam','CmbDirectFeed','CmbDStorageMB','CmbKeptMipMB','CmbCrashFix','CmbAsyncSaves','CmbCrashData',
    'CmbSwapBuffers','CmbBufferAhead','CmbSendAsPrepared','LblFrameGenVersion','CmbFsrFgVersion','CmbWaveLanes','CmbPreloadThreads','CmbCpuCores','CmbKeepDrawn',
    'TxtCacheDirMgr','BtnBrowseCacheMgr','BtnDefaultCacheMgr','BtnRefreshCache',
    'StatShaders','StatPipes','StatBlobs','StatDStorage','LblMgrVerdict','LblMgrIssues',
    'ChkStripBlobs','ChkAdoptFlags','ChkExportBlobs','ChkExportDStorage',
    'BtnMakeCompatMgr','BtnImportCache','BtnExportCache','BtnSyncLocal','BtnPrecompileMgr','BtnOpenCacheMgr','TxtCacheLog',
    'CmbControls','CmbPrompts','CmbVehicleAutoCenter','CmbModMenu','CmbUltrawide','CmbFontSpacing','TxtExtra','BindingsGrid',
    'BtnOpenLogs','BtnOpenData','BtnOpenRoot','BtnZipLogs','BtnExportSettings','FooterLeft','FooterRight'
)) { $Ui[$n] = Find $n }

function Set-Combo {
    param($Combo, [string[]]$Items, [string]$Value)
    $Combo.Items.Clear()
    foreach ($it in $Items) { [void]$Combo.Items.Add($it) }
    $idx = [Array]::IndexOf($Items, $Value)
    $Combo.SelectedIndex = if ($idx -ge 0) { $idx } else { 0 }
}

function Update-FrameGenVersionUi {
    param([string]$FrameGenChoice)
    $prevApplying = $script:ThanosApplyingUi
    $script:ThanosApplyingUi = $true
    try {
        if ($FrameGenChoice -like 'FSR*') {
            $Ui.LblFrameGenVersion.Text = 'FSR Frame Gen Version'
            Set-Combo $Ui.CmbFsrFgVersion @('Auto','3.1','4.0') $Settings.FsrFgVersion
            $Ui.CmbFsrFgVersion.IsEnabled = $true
            $Ui.CmbFsrFgVersion.ToolTip = if ($script:Tooltips -and $script:Tooltips.ContainsKey('CmbFsrFgVersion')) { $script:Tooltips['CmbFsrFgVersion'] } else { 'FSR Frame Generation version: 3.1 includes moving-car and shadow de-ghosting; 4.0 disables car de-ghosting.' }
        } elseif ($FrameGenChoice -like 'XeSS*') {
            $Ui.LblFrameGenVersion.Text = 'XeSS FG (Experimental)'
            Set-Combo $Ui.CmbFsrFgVersion @('XeSS 3.0 / FG 1.3.1 (Experimental)') 'XeSS 3.0 / FG 1.3.1 (Experimental)'
            $Ui.CmbFsrFgVersion.IsEnabled = $false
            $Ui.CmbFsrFgVersion.ToolTip = 'Experimental: Intel XeSS Frame Generation (XeSS 3.0.2 / libxess_fg 1.3.1). Requires launching directly from the Launcher with XeSS Frame Gen selected. 2x on AMD (RX 5000+) and NVIDIA (GTX 10+), up to 4x on Intel Arc. Uses Intel XeLL in place of Anti-Lag 2.'
        } elseif ($FrameGenChoice -like 'DLSS*') {
            $Ui.LblFrameGenVersion.Text = 'DLSS Frame Gen Version'
            Set-Combo $Ui.CmbFsrFgVersion @('Driver / Bundled') 'Driver / Bundled'
            $Ui.CmbFsrFgVersion.IsEnabled = $false
            $Ui.CmbFsrFgVersion.ToolTip = 'DLSS Frame Generation uses the NVIDIA Streamline / DLSS-G runtime.'
        } else {
            $Ui.LblFrameGenVersion.Text = 'Frame Gen Version'
            Set-Combo $Ui.CmbFsrFgVersion @('Frame Gen Off') 'Frame Gen Off'
            $Ui.CmbFsrFgVersion.IsEnabled = $false
            $Ui.CmbFsrFgVersion.ToolTip = 'Turn Frame Generation on to choose or view its backend version.'
        }
    } finally {
        $script:ThanosApplyingUi = $prevApplying
    }
}

# Font Spacing (launcher text only; saved as FontSpacing): Normal leaves the text as designed;
# Relaxed and Wide add space between letters (WPF has no letter-spacing property, so a hair or
# thin space goes between the characters of the launcher's fixed labels) and between lines.
# Named labels the launcher rewrites at run time, combo boxes and text boxes are left alone.
$script:ThanosFontOriginal = New-Object 'System.Collections.Generic.Dictionary[object,string]'
function Get-ThanosFixedTextBlocks {
    param($Node)
    if ($null -eq $Node -or $Node -is [string]) { return }
    if ($Node -is [System.Windows.Controls.ComboBox] -or $Node -is [System.Windows.Controls.TextBox]) { return }
    if ($Node -is [System.Windows.Controls.TextBlock]) {
        if ([string]::IsNullOrEmpty($Node.Name) -and -not [string]::IsNullOrEmpty($Node.Text)) { $Node }
        return
    }
    if ($Node -is [System.Windows.DependencyObject]) {
        foreach ($child in [System.Windows.LogicalTreeHelper]::GetChildren($Node)) { Get-ThanosFixedTextBlocks $child }
    }
}
function Apply-ThanosFontSpacing {
    param([string]$Mode)
    $gap = switch ($Mode) { 'Relaxed' { [string][char]0x200A } 'Wide' { [string][char]0x2009 } default { '' } }
    $line = switch ($Mode) { 'Relaxed' { 1.3 } 'Wide' { 1.5 } default { 0 } }
    foreach ($tb in @(Get-ThanosFixedTextBlocks $Win)) {
        if (-not $script:ThanosFontOriginal.ContainsKey($tb)) { $script:ThanosFontOriginal[$tb] = $tb.Text }
        $orig = $script:ThanosFontOriginal[$tb]
        $tb.Text = if ($gap) { ($orig.ToCharArray() | ForEach-Object { [string]$_ }) -join $gap } else { $orig }
        if ($line -gt 0) {
            $tb.LineStackingStrategy = [System.Windows.LineStackingStrategy]::BlockLineHeight
            $tb.LineHeight = [Math]::Round($tb.FontSize * $line, 1)
        } else {
            $tb.ClearValue([System.Windows.Controls.TextBlock]::LineHeightProperty)
            $tb.ClearValue([System.Windows.Controls.TextBlock]::LineStackingStrategyProperty)
        }
    }
}

# Fills every launcher control from $Settings (at start and after IMPORT SETTINGS).
$script:ThanosApplyingUi = $false
function Apply-ThanosUiFromSettings {
    # Filling a combo fires Refresh-LaunchSummary, which pulls the controls back into
    # $Settings: held off until every control shows $Settings.
    $script:ThanosApplyingUi = $true
    try {
        Set-Combo $Ui.CmbProfile        @('High end','Low end','Auto') $Settings.Profile
        Set-Combo $Ui.CmbConsole        @('Series X','Series S','Profile') $Settings.Console
        Set-Combo $Ui.CmbResolution     @('1080p','1440p','4K','936p','720p','Game','Profile') $Settings.Resolution
        Set-Combo $Ui.CmbWindow         @('Fullscreen','Borderless','Windowed') $Settings.Window
        Set-Combo $Ui.CmbIntro          @('Skip','Play') $Settings.Intro
        Set-Combo $Ui.CmbCompileCore    @('Complete','Smooth (8 ms)','Smooth (4 ms)') $(if ($Settings.Compile -eq 'Smooth') { 'Smooth (8 ms)' } else { $Settings.Compile })
        Set-Combo $Ui.CmbPrecompileScope @('Every Game Shader','Played Pipelines Only') $Settings.PrecompileScope

        Set-Combo $Ui.CmbUpscaler       @('Auto','FSR','DLSS','XeSS','Off','Game') $Settings.Upscaler
        Set-Combo $Ui.CmbUpscaleQuality @('Native','Quality','Balanced','Performance','Profile') $Settings.UpscaleQuality
        Set-Combo $Ui.CmbSharpening     @('off','0.2','0.4','0.6','0.8','1','Profile') $Settings.D_upscaler_sharpening
        Set-Combo $Ui.CmbFsrVersion     @('Auto (3.1; 4 on RX 9000)','FSR 3.1','FSR 4') $Settings.FsrVersion
        Set-Combo $Ui.CmbTexDetail      @('full','1 level down','2 levels down','Profile') $Settings.D_texture_detail
        Set-Combo $Ui.CmbTexStreaming   @('ultra','high','default','low','Profile') $Settings.D_texture_streaming_quality
        Set-Combo $Ui.CmbAniso          @('16x (Sharp)','8x','4x','Game Default') $Settings.Anisotropy
        Set-Combo $Ui.CmbMipBias        @('default','-0.25','-0.5','-0.75','-1.0') $Settings.D_manual_mip_bias
        Set-Combo $Ui.CmbGI             @('Profile','high','medium','low','default') $Settings.D_global_illumination_quality
        Set-Combo $Ui.CmbRT             @('Profile','On','Off') $Settings.RayTracing
        Set-Combo $Ui.CmbRTDyn          @('on','off','Profile') $Settings.D_rt_dynamic_shadows
        Set-Combo $Ui.CmbFirstPerson    @('Off','On') $Settings.FirstPerson
        Set-Combo $Ui.CmbUltimate       @('On','Off') $Settings.Ultimate
        Set-Combo $Ui.CmbMotionBlur     @('Profile','on','off') $Settings.D_motion_blur
        Set-Combo $Ui.CmbDistantDetail  @('Balanced (Far LODs)','Performance (Far LODs)','Profile Default') $Settings.DistantDetail
        Set-Combo $Ui.CmbEffectsPreset     @('Off','Balanced','Performance') $Settings.EffectsPreset
        Set-Combo $Ui.CmbLightingPreset    @('Off','Reduced','Minimal') $Settings.LightingPreset
        Set-Combo $Ui.CmbReflectionQuality @('Profile','high','ultra','medium','low','default') $Settings.D_reflection_quality
        Set-Combo $Ui.CmbVignette          @('On','Off') $Settings.Vignette
        Set-Combo $Ui.CmbDepthOfField      @('On','Off') $Settings.DepthOfField
        Set-Combo $Ui.CmbLanguage          @('default','en','de','fr','pl','tr','zh-CN','zh-TW') $Settings.D_language

        Set-Combo $Ui.CmbFrameRate      @('60','30','40','30 game, 60 shown','Uncapped','Profile') $Settings.FrameRate
        Set-Combo $Ui.CmbFrameGen       @('Off','FSR 2x','DLSS 2x','DLSS 3x','DLSS 4x','XeSS 2x','XeSS 3x','XeSS 4x') $Settings.FrameGen
        Set-Combo $Ui.CmbAntiLag        @('On','Off') $Settings.AntiLag
        Set-Combo $Ui.CmbEvenPacing     @('On','Off') $Settings.EvenPacing
        Set-Combo $Ui.CmbCloseRecover   @('On','Off') $Settings.CloseRecover
        Set-Combo $Ui.CmbOverlay        @('Off','On') $Settings.Overlay
        Set-Combo $Ui.CmbHighRam        @('On','Off') $Settings.HighRamPerf
        Set-Combo $Ui.CmbDirectFeed     @('On','Off') $Settings.DirectFeed
        Set-Combo $Ui.CmbDStorageMB     @('128','256','64','32') $Settings.DStorageStagingMB
        Set-Combo $Ui.CmbKeptMipMB      @('2048','3072','1024','512','128') $Settings.KeptMipMB
        Set-Combo $Ui.CmbCrashFix       @('On (all AMD cards)','Auto','Off') $Settings.CrashFix
        Set-Combo $Ui.CmbAsyncSaves     @('On','Off') $Settings.AsyncSaves
        Set-Combo $Ui.CmbCrashData      @('Off','On') $Settings.CrashData
        Set-Combo $Ui.CmbSwapBuffers    @('Auto (3 buffers)','2 (Lower Latency)','3 (Smooth FG)') $Settings.SwapBuffers
        Set-Combo $Ui.CmbBufferAhead    @('Off','Measure','On') $Settings.BufferAhead
        Set-Combo $Ui.CmbSendAsPrepared @('Off','Measure','On') $Settings.SendAsPrepared
        Update-FrameGenVersionUi $Settings.FrameGen
        Set-Combo $Ui.CmbWaveLanes      @('Auto','32','64') $Settings.WaveLanes
        Set-Combo $Ui.CmbPreloadThreads @('Auto','Max','High (3/4 CPU)','Medium (1/2 CPU)','Low (1/4 CPU)') $Settings.PreloadThreads
        Set-Combo $Ui.CmbCpuCores       @('Fast cores','Free (Windows decides)','Title') $Settings.CpuCores
        Set-Combo $Ui.CmbKeepDrawn      @('On','All (32 GB+ RAM)','Off') $Settings.KeepDrawn

        Set-Combo $Ui.CmbControls          @('Mouse and keyboard','Auto','Controller only') $Settings.Controls
        if ($Settings.Controls -eq 'Controller only' -and $Settings.Prompts -eq 'Keyboard') {
            $Settings.Prompts = 'Xbox'
        }
        Set-Combo $Ui.CmbPrompts           @('Keyboard','Auto (active control scheme)','PlayStation','Xbox') $(if ($Settings.Prompts -eq 'Auto') { 'Auto (active control scheme)' } else { $Settings.Prompts })
        Set-Combo $Ui.CmbVehicleAutoCenter @('Off','Auto (1.5s)','On') $Settings.VehicleAutoCenter
        Set-Combo $Ui.CmbFontSpacing    @('Normal','Relaxed','Wide') $Settings.FontSpacing
        Set-Combo $Ui.CmbModMenu        @('On','Off') $Settings.ModMenu
        Set-Combo $Ui.CmbUltrawide      @('Off','Auto','Fill / Stretch (Full Screen)','2560x1080 (21:9)','3440x1440 (21:9)','3840x1600 (24:10)','3840x1200 (16:5)','3840x1080 (32:9)','5120x1440 (32:9)') $Settings.Ultrawide
        $Ui.TxtGameDir.Text      = $Settings.GameDir
        $Ui.TxtCacheDirCore.Text = $Settings.CacheDir
        $Ui.TxtCacheDirMgr.Text  = $Settings.CacheDir
        $Ui.TxtExtra.Text        = $Settings.Extra
    } finally {
        $script:ThanosApplyingUi = $false
    }
    Apply-ThanosFontSpacing $Settings.FontSpacing
}

# Key Bindings Editor (bin\bindings.ini)
$BindingsPath = Join-Path $BinDir 'bindings.ini'
$RootBindingsPath = Join-Path $RootDir 'bindings.ini'
if (-not (Test-Path -LiteralPath $BindingsPath) -and (Test-Path -LiteralPath $RootBindingsPath)) {
    Copy-Item -LiteralPath $RootBindingsPath -Destination $BindingsPath -Force
}
$BindLines = [System.Collections.Generic.List[string]]::new()
if (Test-Path -LiteralPath $BindingsPath) { $BindLines.AddRange([string[]]@(Get-Content -LiteralPath $BindingsPath)) }
$BindNames = [ordered]@{
    MoveUp = 'Move forward'; MoveDown = 'Move back'; MoveLeft = 'Move left'; MoveRight = 'Move right'
    RT = 'RT (right trigger)'; LT = 'LT (left trigger)'; A = 'A button'; B = 'B button'; X = 'X button'; Y = 'Y button'
    LB = 'LB (left bumper)'; RB = 'RB (right bumper)'; LS = 'Left stick click'; RS = 'Right stick click'
    Handbrake = 'Handbrake'; Focus = 'Focus / ability'; Menu = 'Menu button'; View = 'View button'
    DpadUp = 'D-pad up'; DpadDown = 'D-pad down'; DpadLeft = 'D-pad left'; DpadRight = 'D-pad right'
}
$BindBoxes = @{}
foreach ($bk in $BindNames.Keys) {
    $curVal = ''
    foreach ($bl in $BindLines) { if ($bl -match "^\s*$([regex]::Escape($bk))\s*=\s*(.*?)\s*(#.*)?$") { $curVal = $Matches[1]; break } }
    $sp = New-Object System.Windows.Controls.StackPanel
    $sp.Margin = '0,0,12,8'
    $lbl = New-Object System.Windows.Controls.TextBlock
    $lbl.Text = "$($BindNames[$bk]) ($bk)"; $lbl.FontSize = 11; $lbl.Foreground = (New-Object Windows.Media.BrushConverter).ConvertFromString('#9AB4CF'); $lbl.Margin = '0,0,0,3'
    [void]$sp.Children.Add($lbl)
    $tb = New-Object System.Windows.Controls.TextBox
    $tb.Text = $curVal
    [void]$sp.Children.Add($tb)
    [void]$Ui.BindingsGrid.Children.Add($sp)
    $BindBoxes[$bk] = $tb
}
$ValidKeyRegex = '^([A-Za-z0-9]|Space|Enter|Esc|Tab|Shift|Ctrl|Alt|CapsLock|Backspace|Up|Down|Left|Right|Mouse[1-5]|WheelUp|WheelDown|F([1-9]|1[0-2])|0x[0-9A-Fa-f]+)$'
function Save-ThanosKeyBindings {
    if (-not (Test-Path -LiteralPath $BindingsPath) -and -not (@($BindBoxes.Values | Where-Object { $_.Text.Trim() }).Count)) { return }
    foreach ($bk in $BindBoxes.Keys) {
        $keys = @($BindBoxes[$bk].Text -split ',' | ForEach-Object { $_.Trim() } | Where-Object { $_ })
        $bad = @($keys | Where-Object { $_ -notmatch $ValidKeyRegex })
        if ($bad.Count) { throw "$($BindNames[$bk]): unsupported key name: $($bad -join ', ')" }
        $set = "$bk = " + ($keys -join ', ')
        $at = -1
        for ($j = 0; $j -lt $BindLines.Count; $j++) { if ($BindLines[$j] -match "^\s*$([regex]::Escape($bk))\s*=") { $at = $j; break } }
        if ($at -ge 0) { $BindLines[$at] = $set } else { $BindLines.Add($set) }
    }
    $vac = switch ($Settings.VehicleAutoCenter) { 'Auto (1.5s)' { 'auto' } 'On' { 'on' } default { 'off' } }
    $vacAt = -1
    for ($j = 0; $j -lt $BindLines.Count; $j++) { if ($BindLines[$j] -match '^\s*VehicleAutoCenter\s*=') { $vacAt = $j; break } }
    if ($vacAt -ge 0) { $BindLines[$vacAt] = "VehicleAutoCenter = $vac" }
    [IO.File]::WriteAllLines($BindingsPath, [string[]]$BindLines, (New-Object System.Text.UTF8Encoding($false)))
}



$Ui.HdrHwLabel.Text = "$($Hw.Cpu)  |  $($Hw.RamGB) GB RAM  |  $($Hw.Gpu) ($($Hw.VramGB) GB)"
$ThanosVersionFile = Join-Path $RootDir 'version.txt'
$ThanosVersionText = if (Test-Path -LiteralPath $ThanosVersionFile) { ([IO.File]::ReadAllText($ThanosVersionFile)).Trim() } else { '' }
$Ui.FooterLeft.Text = if ($ThanosVersionText) { "THANOS LARP $ThanosVersionText  //  INSTALL: $RootDir" } else { "THANOS LARP  //  INSTALL: $RootDir" }
$Ui.SideEngineStatus.Text = if (Test-Path -LiteralPath $ExePath) { "bin\Thanos Larp.exe [ONLINE]" } else { "bin\Thanos Larp.exe [MISSING]" }

# Standard 0.5-second hover tooltips explaining every control in plain English
$Tooltips = @{
    NavCore            = 'Main game folder, shared cache path, core launch settings, and Launch Game button.'
    NavTex             = 'Upscaler, sharpening, texture detail, anisotropic filtering, ray tracing, and camera options.'
    NavPerf            = 'Frame rate cap, frame generation, pacing, High-RAM residency, DirectStorage staging, and AMD stability.'
    NavCache           = 'Inspect, convert, merge, export, and precompile shader & pipeline caches for your PC or friends.'
    NavMods            = 'Keyboard/mouse controls, button prompts, Thanos Larp Cheat Menu (Kerosene), ultrawide, and quick folders.'
    TxtGameDir         = 'Folder containing your game executable and MicrosoftGame.Config.'
    BtnBrowseGame      = 'Pick the folder where your game files (MicrosoftGame.Config) are installed.'
    TxtCacheDirCore    = 'Active shader & pipeline cache folder. You can point this to your own cache or a shared folder.'
    BtnBrowseCacheCore = 'Choose any cache directory (yours or a friend''s shared cache folder).'
    BtnMakeCompatCore  = 'Checks, repairs, deduplicates, and converts the selected cache so it matches your GPU and settings.'
    BtnOpenCacheCore   = 'Open the active cache directory in Windows Explorer.'
    CmbProfile         = 'Base quality preset: High end for 12+ GB GPUs, Low end for lower VRAM/RAM, or Auto.'
    CmbConsole         = 'Emulated console hardware profile. Series X gives higher fidelity; Series S uses lower budgets.'
    CmbResolution      = 'Target output resolution. Higher resolutions are sharper but require more GPU power.'
    CmbWindow          = 'Fullscreen (exclusive/borderless flip), Borderless window, or resizable Windowed mode.'
    CmbIntro           = 'Skip jumps straight past the startup logos to the main menu; Play shows the full intro.'
    CmbPrecompileScope = 'Every Game Shader (default): PRECOMPILE PIPELINES translates every shader in the game files (shaders.rpf), even ones you have never come across, builds every compute pipeline, then creates EVERY remembered pipeline plus the quad variant of every graphics pipeline (about 190,000 on a full cache), also those already on disk, so your GPU driver has them all compiled before the game loads. The first run can take 10+ minutes, later runs are quick. Graphics pipelines of never-seen shaders still compile once when the game first asks for them (their render state comes from the game), but skip the translation. Played Pipelines Only: the old, faster precompile of what you have played.'
    CmbCompileCore     = 'Complete (recommended, most stable) waits for missing pipelines so nothing pops in; Smooth avoids hard pauses by deferring unseen draws. Getting crashes? Use Complete and run PRECOMPILE PIPELINES.'
    BtnLaunch          = 'Saves settings, ensures cache & Cheat Menu are ready, and starts the game.'
    BtnPrecompileCore  = 'Compiles all remembered pipelines in your cache offline at adaptive full CPU speed to eliminate in-game stutters.'
    BtnSaveCore        = 'Writes your current launcher configuration to Thanos Larp.ini without launching.'
    BtnStabilityFirst  = 'Sets the most stable mix from the analysed logs and saves it: Frame Generation Off, Low Latency On, Upscale Quality = Quality, High-RAM Residency Off below 40 GB of RAM. A 30 game, 60 shown cap becomes 30 (it turns frame generation on); resolution and everything else stay as they are.'
    CmbUpscaler        = 'Temporal upscaler: Auto (DLSS on NVIDIA if installed, XeSS on Intel Arc, FSR on AMD), FSR, DLSS (NVIDIA RTX), XeSS (all GPUs), or Off (native). Set before launch: locked in the in-game menu (switching mid-game keeps memory).'
    CmbUpscaleQuality  = 'Internal render scale before upscaling: Native (100% crispest), Quality (67%), Balanced (58%), Performance (50%). Set before launch: locked in the in-game menu. With frame generation, Quality leaves the GPU the headroom it needs; Native keeps it at ~100%.'
    CmbSharpening      = 'Post-upscale sharpening strength (0.4 is crisp without ringing; off disables extra sharpening).'
    CmbFsrVersion      = 'FidelityFX Super Resolution provider version (3.1 eliminates moving-car/shadow ghosting and is faster; FSR 4 adds ML upscaling on RX 9000 at a slight ghosting & FPS cost).'
    CmbTexDetail       = 'Texture resolution tier. Full keeps maximum texture clarity; stepping down saves VRAM.'
    CmbTexStreaming    = 'How aggressively high-resolution world textures stream in. Ultra reduces pop-in.'
    CmbAniso           = 'Minimum anisotropic filtering level on oblique surfaces like roads and walls. 16x gives crisp textures at zero FPS cost.'
    CmbMipBias         = 'Manual texture mip LOD bias. Negative values (-0.25 to -0.5) sharpen distant textures slightly; default is safest.'
    CmbGI              = 'Global illumination lighting quality override (Profile uses your chosen preset).'
    CmbRT              = 'Master Ray Tracing switch (Profile keeps the console default; Off boosts FPS on weaker GPUs).'
    CmbRTDyn           = 'Ray-traced dynamic shadows on characters and moving objects.'
    CmbUltimate        = "On: the game gets the Ultimate edition's content (the Ultimate upgrade and its add-on pack; saves made with their items need them). Off: the standard edition only. If the map, menus, cutscenes or vehicles hang, try Off."
    CmbFirstPerson     = 'Start with First-Person camera enabled (you can also toggle anytime in-game with F7).'
    CmbMotionBlur      = 'Camera and object motion blur toggle.'
    CmbDistantDetail   = 'Trims distant & sub-pixel detail (imposters, far texture mips, distant RT light shadows) without affecting nearby objects or 1% lows.'
    CmbEffectsPreset   = 'Runtime GPU effects scaler (Balanced or Performance lowers SSRO samples, POM, tessellation, particles, and soft shadows without modifying settings.ini).'
    CmbLightingPreset  = 'Runtime ray-tracing scaler (Reduced or Minimal lowers RT dynamic/local/GI lighting cost without modifying settings.ini).'
    CmbReflectionQuality = 'Vehicle and surface reflection resolution tier (Profile uses the console default; high/ultra sharpen pixelated car reflections at a GPU cost).'
    CmbVignette        = 'Darkened screen-edge vignette tint. Off removes edge darkening at zero FPS cost without rebuilding your shader cache.'
    CmbDepthOfField    = 'Cinematic camera depth-of-field blur. Off removes distance/cinematic blur cleanly without rebuilding your shader cache.'
    CmbLanguage        = 'UI & advisor language (default keeps English).'
    CmbFsrFgVersion    = 'FSR Frame Generation version: 3.1 (default for FSR 2x) includes moving-car and shadow de-ghosting; 4.0 disables car de-ghosting.'
    CmbWaveLanes       = 'Host wave lane width (32 forces RDNA shaders to translate as 32-lane waves; Auto uses widest supported).'
    CmbPreloadThreads  = 'Worker threads for offline/background pipeline compilation.'
    CmbCpuCores        = 'CPU affinity mode: Fast cores pins performance/large-cache cores; Free lets Windows schedule freely (try if stuttering on Intel E-cores).'
    CmbKeepDrawn       = 'On (default): keep previously drawn graphics pipelines warm in memory on launch. All (32 GB+ RAM): keep EVERY remembered pipeline in memory and build the quad variant of every graphics pipeline at the menu, so nothing is made from disk in play (Kestrel-style compile-all: longer menu wait, around 12 GB more RAM). Off: make pipelines from disk when first drawn.'
    BtnCheckUpdates    = 'Checks GitHub for a newer Thanos Larp release and opens its download page.'
    BtnOpenLogsCore    = 'Open the logs folder (run logs, launch settings and crash reports) in Windows Explorer.'
    BtnExportLauncher  = 'Saves every launcher setting and your key bindings into one .ini file (backup, another PC, or sharing).'
    BtnImportLauncher  = 'Loads a file made with EXPORT SETTINGS: applies every launcher setting and key binding at once (the old Thanos Larp.ini is kept as .bak).'
    BtnZipLogs         = 'Bundles logs\*, Thanos Larp.ini, and settings.ini into an anonymized zip archive for sharing.'
    BtnExportSettings  = 'Exports complete F10/F3 settings.ini with comments alongside Thanos Larp launcher settings.'
    CmbFrameRate       = 'Frame rate cap. 60 is smoothest for standard monitors; Uncapped removes the FPS ceiling.'
    CmbFrameGen        = 'Frame Generation inserts generated frames for smoother motion: FSR 2x (all GPUs), DLSS 2x/3x/4x (NVIDIA RTX), or XeSS 2x/3x/4x (Experimental: can only be used if enabled in the Launcher before pressing LAUNCH GAME; 2x on AMD/NVIDIA, 3x/4x on Intel Arc only). FSR/DLSS frame generation can also be changed in-game (F10).'
    CmbAntiLag         = 'Low-latency pipeline pacing: enables AMD Anti-Lag 2 on Radeon GPUs or NVIDIA Reflex on GeForce RTX GPUs automatically. Anti-Lag 2 pauses while frame generation is on (paired, they caused the lock-ups in the logs); AntiLagWithFG=On in Thanos Larp.ini pairs them again.'
    CmbEvenPacing      = 'Smooths frame delivery by preventing below-cap catch-up bursts (improves 1% and 0.1% lows).'
    CmbCloseRecover    = 'Attempts safe recovery if a D3D12 command list hits a close error instead of immediately crashing.'
    CmbOverlay         = 'Start with the in-game FPS, frametime graph, RAM, and VRAM telemetry panel visible (toggle anytime with F9).'
    CmbHighRam         = 'Uses extra system RAM to keep textures, shadow copies, upload arenas, and 768 MB snapshot pool resident longer for smoother FPS. Needs 40 GB of RAM or more: below that it runs Off whatever is set here.'
    CmbDirectFeed      = 'Writes the fed graphics heap directly over GPU_UPLOAD heaps on SAM/ReBAR GPUs (auto-falls back to staging copies without ReBAR).'
    CmbDStorageMB      = 'DirectStorage streaming staging buffer size in MB. 128 MB speeds up asset streaming while driving fast.'
    CmbKeptMipMB       = 'Maximum RAM cache (in MB) for kept texture mips. 2048 MB prevents repeated disk reloads during city traversal.'
    CmbCrashFix        = 'AMD-only GPU crash fix (ignored on NVIDIA and Intel). On (default) applies every AMD fix, incl. exact mesh counts; Auto does the same on RX 6000/7000/9000 only; Off disables it. Keep consistent with your cache.'
    CmbAsyncSaves      = 'Writes autosaves on a background thread in ticket order so disk flushes never hitch gameplay.'
    CmbCrashData       = 'Enables D3D12 DRED crash diagnostics for troubleshooting (leave Off during normal play for best speed).'
    CmbSwapBuffers     = 'DXGI swap chain buffer count (default 2: lower queued latency; pick 3 if Frame Generation stutters).'
    CmbBufferAhead     = 'Pre-copies written buffer views on a worker thread before draws read them (experimental).'
    CmbSendAsPrepared  = 'Submits command list groups as soon as prepared so the GPU overlaps with CPU recording (default On; set Off to rule it out if you see crashes).'
    TxtCacheDirMgr     = 'Active shader & pipeline cache folder managed by Thanos Larp.'
    BtnBrowseCacheMgr  = 'Select a different cache folder (such as a shared cache from another PC).'
    BtnDefaultCacheMgr = 'Reset the cache path back to this install''s local \cache directory.'
    BtnRefreshCache    = 'Rescan shaders, pipeline lists, GPU PSO blobs, and compatibility verdict.'
    ChkStripBlobs      = 'Moves incompatible GPU/driver PSO blobs to a safe backup folder when importing a cache from another PC, keeping all shaders & pipeline recipes.'
    ChkAdoptFlags      = 'Automatically matches your CrashFix setting to an imported cache manifest so existing shaders are reused instead of recompiled.'
    ChkExportBlobs     = 'Off = compact portable Share Pack for any GPU. On = also exports GPU blobs and AMD DxcCache archives so friends with the same GPU + driver skip compiling.'
    ChkExportDStorage  = 'Off = compact Share Pack. On = also copies decompressed DirectStorage textures (much larger; rebuilds automatically on demand).'
    BtnMakeCompatMgr   = 'Repairs, deduplicates, cleans foreign blobs/stubs, adopts matching AMD DxcCache, aligns CrashFix, and stamps the cache manifest for your PC.'
    BtnImportCache     = 'Pick another player''s cache or Share Pack to convert & union-merge all their remembered pipelines (and auto-transfer matching AMD DxcCache if GPU & driver match).'
    BtnExportCache     = 'Exports your shaders, remembered pipeline lists, and manifest into a clean Share Pack folder for others to use.'
    BtnSyncLocal       = 'Copies any missing cache files from your Windows LocalAppData cache folder into the active cache directory.'
    BtnPrecompileMgr   = 'Adapts and precompiles all remembered pipelines in your cache offline at adaptive CPU/RAM speed to prevent in-game stutters.'
    BtnOpenCacheMgr    = 'Open the active cache folder in Windows Explorer.'
    CmbControls        = 'Input mode: Mouse and keyboard (native 1:1 mouse + custom binds), Auto, or Controller only. Changing this updates Button Prompts to match.'
    CmbPrompts         = 'On-screen button icons in-game. Keyboard: keycaps of your bindings. Auto (active control scheme): follows the device you used last - keycaps for mouse & keyboard, PlayStation symbols for a DualSense/DualShock, Xbox icons for other pads (icons already on screen switch when the game next loads them). PlayStation / Xbox: always that pad.'
    CmbFontSpacing     = 'Space between letters and lines of the launcher''s own text. Normal: as designed. Relaxed: a little more. Wide: more, for easier reading on large or high-DPI screens. Launcher only; the game is unchanged.'
    CmbVehicleAutoCenter = 'Controls vehicle camera auto-centering while driving (Off disables auto-center completely; F8 also toggles in-game).'
    CmbModMenu         = 'Enables or disables the Thanos Larp Cheat Menu (powered by Kerosene & ViceHook). Press F3 for Hub or F5 for Cheat Menu in-game.'
    CmbUltrawide       = 'Ultrawide screen mode: Off keeps 16:9 with side bars; Auto enables full-screen ultrawide on >16:9 displays; Fill / Stretch fills your ultrawide display edge-to-edge without black bars; 21:9 / 32:9 sizes render natively at that size (the HUD stays 16:9 in the middle), or use ultrawide\ultrawide-mod.dll if present.'
    TxtExtra           = 'Optional advanced environment overrides separated by semicolons (leave blank for defaults).'
    BtnOpenLogs        = 'Open the logs folder containing launch settings and runtime logs.'
    BtnOpenData        = 'Open the data folder containing saves, in-game settings.ini, and bindings.'
    BtnOpenRoot        = 'Open the Thanos Larp installation directory.'
}
foreach ($tk in $Tooltips.Keys) {
    if ($Ui.ContainsKey($tk) -and $Ui[$tk]) {
        $ctrl = $Ui[$tk]
        $ctrl.ToolTip = $Tooltips[$tk]
        [System.Windows.Controls.ToolTipService]::SetInitialShowDelay($ctrl, 500)
        [System.Windows.Controls.ToolTipService]::SetShowDuration($ctrl, 15000)
        [System.Windows.Controls.ToolTipService]::SetBetweenShowDelay($ctrl, 150)
    }
}
Apply-ThanosUiFromSettings

# Anti-Lag 2 and FSR frame generation together on an AMD card (DLSS picks fall back to FSR there).
# XeSS frame generation brings its own latency library (XeLL), for which Anti-Lag 2 steps aside.
function Test-ThanosAntiLagFgPair {
    $fg = [string]$Ui.CmbFrameGen.SelectedItem
    ($Hw.Vendor -eq 'AMD') -and ([string]$Ui.CmbAntiLag.SelectedItem -eq 'On') -and $fg -and ($fg -ne 'Off') -and ($fg -notlike 'XeSS*')
}

$ThanosAntiLagFgHint = 'Anti-Lag + frame generation slows memory cleanup a lot and can cause FPS drops.'

# The hover tooltips of Low Latency and Frame Generation lead with the hint while both are on.
function Update-ThanosPairingTips {
    if (-not $Tooltips) { return }
    $paired = Test-ThanosAntiLagFgPair
    foreach ($name in 'CmbAntiLag', 'CmbFrameGen') {
        $base = $Tooltips[$name]
        $Ui[$name].ToolTip = if ($paired) { "⚠ $ThanosAntiLagFgHint`r`n`r`n$base" } else { $base }
    }
}

# A small tooltip that pops up under $Control for 7 s, in the launcher's tooltip style with an amber border.
function Show-ThanosHint {
    param($Control, [string]$Text)
    try {
        if ($script:ThanosHintTip) { $script:ThanosHintTip.IsOpen = $false }
        $tip = New-Object System.Windows.Controls.ToolTip
        $style = $Win.TryFindResource([System.Windows.Controls.ToolTip])
        if ($style) { $tip.Style = $style }
        $tip.BorderBrush = (New-Object Windows.Media.BrushConverter).ConvertFromString('#FFB020')
        $tip.Content = "⚠ $Text"
        $tip.PlacementTarget = $Control
        $tip.Placement = [System.Windows.Controls.Primitives.PlacementMode]::Bottom
        $tip.IsOpen = $true
        $script:ThanosHintTip = $tip
        if (-not $script:ThanosHintTimer) {
            $script:ThanosHintTimer = New-Object System.Windows.Threading.DispatcherTimer
            $script:ThanosHintTimer.Interval = [TimeSpan]::FromSeconds(7)
            $script:ThanosHintTimer.Add_Tick({
                $script:ThanosHintTimer.Stop()
                if ($script:ThanosHintTip) { $script:ThanosHintTip.IsOpen = $false }
            })
        }
        $script:ThanosHintTimer.Stop()
        $script:ThanosHintTimer.Start()
    } catch { }
}

function Append-CacheLog {
    param([string]$Msg)
    $ts = Get-Date -Format 'HH:mm:ss'
    $Ui.TxtCacheLog.AppendText("[$ts] $Msg`r`n")
    $Ui.TxtCacheLog.ScrollToEnd()
}

function Pull-UiToSettings {
    $Settings.GameDir                       = $Ui.TxtGameDir.Text.Trim()
    $Settings.CacheDir                      = $Ui.TxtCacheDirCore.Text.Trim()
    $Settings.Profile                       = [string]$Ui.CmbProfile.SelectedItem
    $Settings.Console                       = [string]$Ui.CmbConsole.SelectedItem
    $Settings.Resolution                    = [string]$Ui.CmbResolution.SelectedItem
    $Settings.Window                        = [string]$Ui.CmbWindow.SelectedItem
    $Settings.Intro                         = [string]$Ui.CmbIntro.SelectedItem
    $Settings.Compile                       = [string]$Ui.CmbCompileCore.SelectedItem
    $Settings.PrecompileScope               = [string]$Ui.CmbPrecompileScope.SelectedItem
    $Settings.Upscaler                      = [string]$Ui.CmbUpscaler.SelectedItem
    $Settings.UpscaleQuality                = [string]$Ui.CmbUpscaleQuality.SelectedItem
    $Settings.D_upscaler_sharpening         = [string]$Ui.CmbSharpening.SelectedItem
    $Settings.FsrVersion                    = [string]$Ui.CmbFsrVersion.SelectedItem
    $Settings.D_texture_detail              = [string]$Ui.CmbTexDetail.SelectedItem
    $Settings.D_texture_streaming_quality   = [string]$Ui.CmbTexStreaming.SelectedItem
    $Settings.Anisotropy                    = [string]$Ui.CmbAniso.SelectedItem
    $Settings.D_manual_mip_bias             = [string]$Ui.CmbMipBias.SelectedItem
    $Settings.D_global_illumination_quality = [string]$Ui.CmbGI.SelectedItem
    $Settings.RayTracing                    = [string]$Ui.CmbRT.SelectedItem
    $Settings.D_rt_dynamic_shadows          = [string]$Ui.CmbRTDyn.SelectedItem
    $Settings.FirstPerson                   = [string]$Ui.CmbFirstPerson.SelectedItem
    $Settings.Ultimate                      = [string]$Ui.CmbUltimate.SelectedItem
    $Settings.D_motion_blur                 = [string]$Ui.CmbMotionBlur.SelectedItem
    $Settings.DistantDetail                 = [string]$Ui.CmbDistantDetail.SelectedItem
    $Settings.EffectsPreset                 = [string]$Ui.CmbEffectsPreset.SelectedItem
    $Settings.LightingPreset                = [string]$Ui.CmbLightingPreset.SelectedItem
    $Settings.D_reflection_quality          = [string]$Ui.CmbReflectionQuality.SelectedItem
    $Settings.Vignette                      = [string]$Ui.CmbVignette.SelectedItem
    $Settings.DepthOfField                  = [string]$Ui.CmbDepthOfField.SelectedItem
    $Settings.D_language                    = [string]$Ui.CmbLanguage.SelectedItem
    $Settings.FrameRate                     = [string]$Ui.CmbFrameRate.SelectedItem
    $Settings.FrameGen                      = [string]$Ui.CmbFrameGen.SelectedItem
    $Settings.AntiLag                       = [string]$Ui.CmbAntiLag.SelectedItem
    $Settings.EvenPacing                    = [string]$Ui.CmbEvenPacing.SelectedItem
    $Settings.CloseRecover                  = [string]$Ui.CmbCloseRecover.SelectedItem
    $Settings.Overlay                       = [string]$Ui.CmbOverlay.SelectedItem
    $Settings.HighRamPerf                   = [string]$Ui.CmbHighRam.SelectedItem
    $Settings.DirectFeed                    = [string]$Ui.CmbDirectFeed.SelectedItem
    $Settings.DStorageStagingMB             = [string]$Ui.CmbDStorageMB.SelectedItem
    $Settings.KeptMipMB                     = [string]$Ui.CmbKeptMipMB.SelectedItem
    $Settings.CrashFix                      = [string]$Ui.CmbCrashFix.SelectedItem
    $Settings.AsyncSaves                    = [string]$Ui.CmbAsyncSaves.SelectedItem
    $Settings.CrashData                     = [string]$Ui.CmbCrashData.SelectedItem
    $Settings.SwapBuffers                   = [string]$Ui.CmbSwapBuffers.SelectedItem
    $Settings.BufferAhead                   = [string]$Ui.CmbBufferAhead.SelectedItem
    $Settings.SendAsPrepared                = [string]$Ui.CmbSendAsPrepared.SelectedItem
    if ([string]$Ui.CmbFrameGen.SelectedItem -like 'FSR*' -and [string]$Ui.CmbFsrFgVersion.SelectedItem -in 'Auto','3.1','4.0') {
        $Settings.FsrFgVersion              = [string]$Ui.CmbFsrFgVersion.SelectedItem
    }
    $Settings.WaveLanes                     = [string]$Ui.CmbWaveLanes.SelectedItem
    $Settings.PreloadThreads                = [string]$Ui.CmbPreloadThreads.SelectedItem
    $Settings.CpuCores                      = [string]$Ui.CmbCpuCores.SelectedItem
    $Settings.KeepDrawn                     = [string]$Ui.CmbKeepDrawn.SelectedItem
    $Settings.Controls                      = [string]$Ui.CmbControls.SelectedItem
    $Settings.Prompts                       = [string]$Ui.CmbPrompts.SelectedItem
    $Settings.VehicleAutoCenter             = [string]$Ui.CmbVehicleAutoCenter.SelectedItem
    $Settings.FontSpacing                   = [string]$Ui.CmbFontSpacing.SelectedItem
    $Settings.ModMenu                       = [string]$Ui.CmbModMenu.SelectedItem
    $Settings.Ultrawide                     = [string]$Ui.CmbUltrawide.SelectedItem
    $Settings.Extra                         = $Ui.TxtExtra.Text.Trim()
}

$script:LastCacheStatus = $null

function Refresh-LaunchSummary {
    if ($script:ThanosApplyingUi) { return }
    Pull-UiToSettings
    $title = Read-ThanosTitleInfo $Settings.GameDir
    if ($title) {
        $Ui.LblTitleDetected.Text = "◆ VERIFIED: $($title.Exe)  [TitleId $($title.TitleId)]"
        $Ui.LblTitleDetected.Foreground = [Windows.Media.Brushes]::MediumSpringGreen
    } else {
        $Ui.LblTitleDetected.Text = "▲ Game directory missing MicrosoftGame.Config — click BROWSE"
        $Ui.LblTitleDetected.Foreground = [Windows.Media.Brushes]::Orange
    }

    $spec = Get-ThanosLaunchSpec -Hardware $Hw -Settings $Settings -RootDir $RootDir
    $Ui.LblLaunchSummary.Text = (@($spec.Summary, "CACHE: $($spec.CacheDir)") + @($spec.Advice | ForEach-Object { "▲ $_" })) -join "`r`n"
    Update-ThanosPairingTips
}

function Refresh-AllStatus {
    Refresh-LaunchSummary
    $st = Get-ThanosCacheStatus -CacheDir $Settings.CacheDir -Hardware $Hw -Settings $Settings
    $script:LastCacheStatus = $st
    $color = switch ($st.Verdict) {
        'COMPATIBLE'                  { '#20E389' }
        'UNSTAMPED (READY TO VERIFY)' { '#00DCFF' }
        'NEEDS COMPATIBILITY'         { '#FFB020' }
        default                       { '#8BA5C2' }
    }
    $brush = (New-Object Windows.Media.BrushConverter).ConvertFromString($color)
    $Ui.SideCacheBadge.Text = $st.Verdict
    $Ui.SideCacheBadge.Foreground = $brush
    $Ui.LblMgrVerdict.Text = $st.Verdict
    $Ui.LblMgrVerdict.Foreground = $brush

    $Ui.SideCacheStats.Text = "Shaders: $($st.ShaderCount) ($(Format-ThanosBytes $st.ShaderBytes))`r`nBlobs: $($st.BlobCount) | Drawn: $($st.DrawnCount)"
    $Ui.StatShaders.Text    = "$($st.ShaderCount) ($(Format-ThanosBytes $st.ShaderBytes))"
    $Ui.StatPipes.Text      = if ($st.PipelinesValid -and $st.ShadersBinValid) { "OK ($(Format-ThanosBytes ($st.PipelinesBytes + $st.ShadersBinBytes)))" } elseif ($st.PipelinesBytes -gt 0) { 'CHECK' } else { 'EMPTY' }
    $Ui.StatBlobs.Text      = "$($st.BlobCount) ($(Format-ThanosBytes $st.BlobBytes))"
    $Ui.StatDStorage.Text   = Format-ThanosBytes $st.DStorageBytes

    $issueText = if ($st.Issues.Count -gt 0) { ($st.Issues | ForEach-Object { "• $_" }) -join "`r`n" } else { "• Cache verified and compatible with $($Hw.Gpu) (driver $($Hw.Driver)) and current settings." }
    $Ui.LblMgrIssues.Text = $issueText
    $Ui.LblCoreCacheSummary.Text = "[$($st.Verdict)]  Shaders: $($st.ShaderCount) ($(Format-ThanosBytes $st.ShaderBytes))  |  Blobs: $($st.BlobCount)  |  Drawn recipes: $($st.DrawnCount)"
}

function Browse-Folder {
    param([string]$Title, [string]$Initial)
    $dlg = New-Object System.Windows.Forms.FolderBrowserDialog
    $dlg.Description = $Title
    if ($Initial -and (Test-Path -LiteralPath $Initial)) { $dlg.SelectedPath = $Initial }
    if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { return $dlg.SelectedPath }
    return $null
}

function Set-CachePathBoth {
    param([string]$Path)
    $resolved = Resolve-ThanosCacheRoot -Path $Path
    $Ui.TxtCacheDirCore.Text = $resolved
    $Ui.TxtCacheDirMgr.Text  = $resolved
    $Settings.CacheDir       = $resolved
    Save-ThanosSettings $Settings
    Refresh-AllStatus
}

function Run-MakeCompatible {
    Pull-UiToSettings
    $res = Repair-ThanosCache -CacheDir $Settings.CacheDir -Hardware $Hw -Settings $Settings -ExePath $ExePath `
        -ArchiveMismatchedBlobs:([bool]$Ui.ChkStripBlobs.IsChecked) `
        -AdoptManifestFlags:([bool]$Ui.ChkAdoptFlags.IsChecked)
    if ($res.Ok) {
        if ($res.AdoptedSettings.ContainsKey('CrashFix')) {
            Set-Combo $Ui.CmbCrashFix @('On (all AMD cards)','Auto','Off') $res.AdoptedSettings['CrashFix']
            $Settings.CrashFix = $res.AdoptedSettings['CrashFix']
        }
        Set-CachePathBoth $res.ResolvedPath
        foreach ($a in $res.Actions) { Append-CacheLog $a }
        $Ui.FooterRight.Text = 'CACHE COMPATIBILITY VERIFIED'
        [Windows.MessageBox]::Show("Cache prepared and verified for your game & GPU.`n`n" + ($res.Actions -join "`n"), 'Thanos Larp — Cache Ready', 'OK', 'Information') | Out-Null
    } else {
        Append-CacheLog "ERROR: $($res.Actions -join '; ')"
        [Windows.MessageBox]::Show(($res.Actions -join "`n"), 'Thanos Larp', 'OK', 'Warning') | Out-Null
    }
}

function Run-Precompile {
    Pull-UiToSettings
    Save-ThanosSettings $Settings
    if (-not (Test-Path -LiteralPath $ExePath)) {
        [Windows.MessageBox]::Show("Missing $ExePath", 'Thanos Larp', 'OK', 'Error') | Out-Null
        return
    }
    # Auto-adapt & verify cache compatibility before precompiling so foreign caches work seamlessly
    $compat = Repair-ThanosCache -CacheDir $Settings.CacheDir -Hardware $Hw -Settings $Settings `
        -ArchiveMismatchedBlobs:([bool]$Ui.ChkStripBlobs.IsChecked) `
        -AdoptManifestFlags:([bool]$Ui.ChkAdoptFlags.IsChecked)
    if ($compat.Ok) {
        if ($compat.AdoptedSettings.ContainsKey('CrashFix')) {
            Set-Combo $Ui.CmbCrashFix @('On (all AMD cards)','Auto','Off') $compat.AdoptedSettings['CrashFix']
            $Settings.CrashFix = $compat.AdoptedSettings['CrashFix']
        }
        Set-CachePathBoth $compat.ResolvedPath
    }
    $spec = Get-ThanosLaunchSpec -Hardware $Hw -Settings $Settings -RootDir $RootDir
    $running = @(Get-Process -Name 'Thanos Larp' -ErrorAction SilentlyContinue)
    if ($running) {
        $ans = [Windows.MessageBox]::Show("Thanos Larp.exe is still running (saving/closing in background). Wait up to 10s for it to finish cleanly before precompiling?", 'Thanos Larp', 'YesNo', 'Warning')
        if ($ans -ne 'Yes') { return }
        $running | Wait-Process -Timeout 10 -ErrorAction SilentlyContinue
        if (@(Get-Process -Name 'Thanos Larp' -ErrorAction SilentlyContinue).Count -gt 0) {
            [Windows.MessageBox]::Show("Thanos Larp.exe is still running. Close the game completely first, then run PRECOMPILE PIPELINES.", 'Thanos Larp', 'OK', 'Warning') | Out-Null
            return
        }
    }
    $cpCheck = Join-Path $spec.CacheDir 'pipelines\created-pipelines.bin'
    $hasCreatedPipelines = (Test-Path -LiteralPath $cpCheck) -and ((Get-Item -LiteralPath $cpCheck).Length -gt 64)
    if (-not $hasCreatedPipelines) {
        $ans = [Windows.MessageBox]::Show("No recorded graphics pipeline catalog found yet (`created-pipelines.bin` is missing or empty).`n`nPrecompiling before launching can only translate shaders & compute pipelines from game archives — graphics pipelines still require launching into the Main Menu (or gameplay) once first.`n`nContinue shader/compute precompile anyway?", 'Thanos Larp — No Graphics Pipeline List Yet', 'YesNo', 'Warning')
        if ($ans -ne 'Yes') { return }
    }
    New-Item -ItemType Directory -Force -Path $spec.CacheDir | Out-Null
    $envLines = @(
        "`$Host.UI.RawUI.WindowTitle = 'THANOS LARP — ADAPTIVE PIPELINE PRECOMPILER'",
        "try { [System.Diagnostics.Process]::GetCurrentProcess().PriorityClass = 'AboveNormal' } catch {}",
        "Write-Host '============================================================' -ForegroundColor Cyan",
        "Write-Host '  THANOS LARP // ADAPTIVE PIPELINE PRECOMPILER' -ForegroundColor Cyan",
        "Write-Host '  CPU: $($Hw.Cpu) ($($Hw.Threads) threads, $($Hw.RamGB) GB RAM) | GPU: $($Hw.Gpu)' -ForegroundColor Gray",
        "Write-Host '  CACHE: $($spec.CacheDir)' -ForegroundColor Gray",
        "Write-Host '============================================================' -ForegroundColor Cyan",
        "Write-Host ''",
        "`$env:THANOS_CACHE_DIR = '$($spec.CacheDir)'",
        "`$env:THANOS_DATA_DIR = '$(Join-Path $RootDir 'data')'",
        "`$env:THANOS_GAME_DIR = '$($Settings.GameDir)'",
        "`$env:THANOS_LOG = 'warn'"
    )
    foreach ($k in $spec.Env.Keys) {
        if ($k -ne 'THANOS_LOG') {
            $envLines += "`$env:$k = '$($spec.Env[$k])'"
        }
    }
    $precompileArgs = if ($Settings.PrecompileScope -eq 'Played Pipelines Only') { 'precompile' } else { 'precompile --all' }
    $markerBlock = "if (`$LASTEXITCODE -eq 0 -and (Test-Path -LiteralPath '$FirstStartLaunched') -and (Test-Path -LiteralPath '$cpCheck') -and ((Get-Item -LiteralPath '$cpCheck').Length -gt 64)) { try { New-Item -ItemType Directory -Force -Path '$(Split-Path -Parent $FirstStartDone)' | Out-Null; Set-Content -LiteralPath '$FirstStartDone' -Value (Get-Date -Format 's') -Encoding UTF8 } catch {} }"
    $envLines += "& '$ExePath' $precompileArgs; $markerBlock; Write-Host ''; Read-Host '[Thanos Larp] Precompile finished. Press Enter to close'"
    $cmdScript = $envLines -join '; '
    Start-Process powershell.exe -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-Command', $cmdScript) -WorkingDirectory $RootDir
    Append-CacheLog "Started adaptive Thanos Larp pipeline precompile targeting $($spec.CacheDir)."
}

function Save-AllConfig {
    Pull-UiToSettings
    Save-ThanosSettings $Settings
    try { Save-ThanosKeyBindings } catch {
        [Windows.MessageBox]::Show("Key Bindings: $($_.Exception.Message)", 'Thanos Larp', 'OK', 'Warning') | Out-Null
    }
}

function Save-ThanosLogZip {
    $tmp = Join-Path $env:TEMP ('thanos-logs-' + [guid]::NewGuid().ToString('n'))
    New-Item -ItemType Directory -Force -Path $tmp | Out-Null
    try {
        $files = @()
        $logsPath = Join-Path $RootDir 'logs'
        if (Test-Path -LiteralPath $logsPath) {
            $files += @(Get-ChildItem -LiteralPath $logsPath -File | Where-Object { $_.Extension -in '.log', '.err', '.txt' })
        }
        if (Test-Path -LiteralPath $IniPath) { $files += @(Get-Item -LiteralPath $IniPath) }
        $dataPath = Join-Path $RootDir 'data'
        if (Test-Path -LiteralPath $dataPath) {
            $files += @(Get-ChildItem -LiteralPath $dataPath -Recurse -Include settings.ini, crashes.log -ErrorAction SilentlyContinue)
        }
        if (-not $files.Count) {
            [Windows.MessageBox]::Show('No logs or settings found yet: launch the game once first.', 'Thanos Larp', 'OK', 'Information') | Out-Null
            return
        }
        foreach ($f in $files) {
            $text = [IO.File]::ReadAllText($f.FullName)
            $text = $text.Replace("\Users\$env:USERNAME", '\Users\<user>').Replace("/Users/$env:USERNAME", '/Users/<user>')
            [IO.File]::WriteAllText((Join-Path $tmp $f.Name), $text)
        }
        $made = Join-Path $RootDir ('thanos-logs-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '.zip')
        Compress-Archive -Path (Join-Path $tmp '*') -DestinationPath $made -Force
        Start-Process explorer.exe "/select,`"$made`""
        $Ui.FooterRight.Text = "LOGS ZIPPED: $(Split-Path -Leaf $made)"
        Append-CacheLog "Created anonymized log zip: $made"
    } finally {
        Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }
}

function Export-ThanosFullSettings {
    Save-AllConfig
    $pick = New-Object System.Windows.Forms.SaveFileDialog
    $pick.Title = 'Export Full Settings (settings.ini)'
    $pick.Filter = 'Settings (*.ini)|*.ini|All files (*.*)|*.*'
    $pick.FileName = 'thanos-settings-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '.ini'
    $pick.InitialDirectory = $RootDir
    if ($pick.ShowDialog() -ne 'OK') { return }
    $title = Read-ThanosTitleInfo $Settings.GameDir
    $tid = if ($title -and $title.TitleId) { $title.TitleId } else { '7952987A' }
    $srcIni = Join-Path $RootDir "data\$tid\settings.ini"
    $spec = Get-ThanosLaunchSpec -Hardware $Hw -Settings $Settings -RootDir $RootDir
    $now = [ordered]@{}
    if (Test-Path -LiteralPath $srcIni) {
        foreach ($line in [IO.File]::ReadAllLines($srcIni)) {
            $t = ($line -replace '^\uFEFF', '' -replace ';.*$', '').Trim()
            if (-not $t -or $t.StartsWith('[')) { continue }
            $kv = $t -split '=', 2
            if ($kv.Count -eq 2) { $now[$kv[0].Trim().ToLowerInvariant()] = $kv[1].Trim() }
        }
    }
    foreach ($k in $spec.Game.Keys) { $now[$k] = $spec.Game[$k] }
    $out = [System.Collections.Generic.List[string]]::new()
    $out.Add("; Thanos Larp exported settings ($(Get-Date -Format 'yyyy-MM-dd HH:mm'))")
    $out.Add("; Hardware: $($Hw.Cpu) | $($Hw.RamGB) GB RAM | $($Hw.Gpu) (driver $($Hw.Driver))")
    $out.Add("; Copy over data\$tid\settings.ini with the game closed.")
    $out.Add('')
    $out.Add('[settings]')
    foreach ($k in ($now.Keys | Sort-Object)) { $out.Add("$k = $($now[$k])") }
    $out.Add('')
    $out.Add('; Thanos Larp.ini settings (for reference):')
    foreach ($k in $Settings.Keys) { $out.Add("; $k = $($Settings[$k])") }
    [IO.File]::WriteAllLines($pick.FileName, [string[]]$out, (New-Object System.Text.UTF8Encoding($false)))
    Start-Process explorer.exe "/select,`"$($pick.FileName)`""
    $Ui.FooterRight.Text = 'SETTINGS EXPORTED'
    Append-CacheLog "Exported settings to $($pick.FileName)"
}

# EXPORT / IMPORT SETTINGS: every launcher setting (Thanos Larp.ini) and the key bindings
# (bin\bindings.ini) in one file, to back up, move to another PC or share.
function Export-ThanosLauncherSettings {
    Save-AllConfig
    $pick = New-Object System.Windows.Forms.SaveFileDialog
    $pick.Title = 'Export Launcher Settings'
    $pick.Filter = 'Thanos Larp settings (*.ini)|*.ini|All files (*.*)|*.*'
    $pick.FileName = 'thanos-launcher-settings-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '.ini'
    $pick.InitialDirectory = $RootDir
    if ($pick.ShowDialog() -ne 'OK') { return }
    $out = [System.Collections.Generic.List[string]]::new()
    $ver = if ($ThanosVersionText) { $ThanosVersionText } else { 'unknown' }
    $out.Add("; Thanos Larp launcher settings ($ver, exported $(Get-Date -Format 'yyyy-MM-dd HH:mm'))")
    $out.Add('; Load with IMPORT SETTINGS in the launcher. Game and cache folders that do not exist on')
    $out.Add('; the importing PC are skipped there; the folders below name this PC''s paths.')
    $out.Add('')
    $out.Add('[launcher]')
    foreach ($k in $Settings.Keys) { $out.Add("$k=$($Settings[$k])") }
    $out.Add('')
    $out.Add('[bindings]')
    foreach ($bk in $BindBoxes.Keys) { $out.Add("$bk=$($BindBoxes[$bk].Text.Trim())") }
    [IO.File]::WriteAllLines($pick.FileName, [string[]]$out, (New-Object System.Text.UTF8Encoding($false)))
    Start-Process explorer.exe "/select,`"$($pick.FileName)`""
    $Ui.FooterRight.Text = 'LAUNCHER SETTINGS EXPORTED'
    Append-CacheLog "Exported launcher settings and key bindings to $($pick.FileName)"
}

function Import-ThanosLauncherSettings {
    $pick = New-Object System.Windows.Forms.OpenFileDialog
    $pick.Title = 'Import Launcher Settings'
    $pick.Filter = 'Thanos Larp settings (*.ini)|*.ini|All files (*.*)|*.*'
    $pick.InitialDirectory = $RootDir
    if ($pick.ShowDialog() -ne 'OK') { return }
    $launcher = [ordered]@{}; $binds = [ordered]@{}; $section = ''
    foreach ($line in [IO.File]::ReadAllLines($pick.FileName)) {
        $t = ($line -replace '^\uFEFF', '').Trim()
        if (-not $t -or $t.StartsWith(';') -or $t.StartsWith('#')) { continue }
        if ($t -match '^\[(.+)\]$') { $section = $Matches[1].Trim().ToLowerInvariant(); continue }
        if ($t -notmatch '^([A-Za-z0-9_]+)\s*=(.*)$') { continue }
        $k = $Matches[1]; $v = $Matches[2].Trim()
        if ($section -eq 'launcher' -and $Settings.Contains($k)) { $launcher[$k] = $v }
        elseif ($section -eq 'bindings' -and $BindBoxes.ContainsKey($k)) { $binds[$k] = $v }
    }
    if (-not $launcher.Count -and -not $binds.Count) {
        [Windows.MessageBox]::Show("No Thanos Larp launcher settings found in:`r`n$($pick.FileName)`r`n`r`nPick a file made with EXPORT SETTINGS.", 'Thanos Larp — Import', 'OK', 'Warning') | Out-Null
        return
    }
    $kept = @()
    # The game folder must exist on this PC; a cache folder may be new, inside a folder that does.
    if ($launcher.Contains('GameDir') -and $launcher.GameDir -and -not (Test-Path -LiteralPath $launcher.GameDir)) {
        $kept += "GameDir ($($launcher.GameDir) does not exist here)"; $launcher.Remove('GameDir')
    }
    if ($launcher.Contains('CacheDir') -and $launcher.CacheDir) {
        $parent = Split-Path -Parent $launcher.CacheDir
        if (-not (Test-Path -LiteralPath $launcher.CacheDir) -and -not ($parent -and (Test-Path -LiteralPath $parent))) {
            $kept += "CacheDir ($($launcher.CacheDir) cannot be made here)"; $launcher.Remove('CacheDir')
        }
    }
    $msg = "Import $($launcher.Count) launcher settings and $($binds.Count) key bindings from:`r`n$($pick.FileName)`r`n`r`nYour current settings are replaced (the old Thanos Larp.ini is kept as Thanos Larp.ini.bak)."
    if ($kept.Count) { $msg += "`r`n`r`nKept as they are:`r`n  " + ($kept -join "`r`n  ") }
    if ([Windows.MessageBox]::Show($msg, 'Thanos Larp — Import Settings', 'YesNo', 'Question') -ne 'Yes') { return }
    if (Test-Path -LiteralPath $IniPath) { Copy-Item -LiteralPath $IniPath -Destination "$IniPath.bak" -Force }
    foreach ($k in $launcher.Keys) { $Settings[$k] = $launcher[$k] }
    foreach ($k in $binds.Keys) { $BindBoxes[$k].Text = $binds[$k] }
    Apply-ThanosUiFromSettings
    Save-AllConfig
    Refresh-AllStatus
    $Ui.FooterRight.Text = 'LAUNCHER SETTINGS IMPORTED'
    Append-CacheLog "Imported $($launcher.Count) launcher settings and $($binds.Count) key bindings from $($pick.FileName)"
    [Windows.MessageBox]::Show("Imported $($launcher.Count) launcher settings and $($binds.Count) key bindings.", 'Thanos Larp — Import Settings', 'OK', 'Information') | Out-Null
}

# CHECK FOR UPDATES: compares version.txt with the latest release on GitHub (pre-releases are
# not "latest") and offers its download page.
$ThanosReleasesApi  = 'https://api.github.com/repos/LovelyCrybaby/thanos-larp/releases/latest'
$ThanosReleasesPage = 'https://github.com/LovelyCrybaby/thanos-larp/releases'

function Get-ThanosInstalledVersion {
    $p = Join-Path $RootDir 'version.txt'
    if (Test-Path -LiteralPath $p) { return ([IO.File]::ReadAllText($p)).Trim() }
    return ''
}

function ConvertTo-ThanosVersion([string]$Text) {
    if ($Text -match '(\d+(?:\.\d+){1,3})') { return [version]$Matches[1] }
    return $null
}

function Invoke-ThanosUpdateCheck {
    $installedText = Get-ThanosInstalledVersion
    $installed = ConvertTo-ThanosVersion $installedText
    $shown = if ($installedText) { $installedText } else { 'unknown' }
    $Ui.FooterRight.Text = 'CHECKING FOR UPDATES...'
    $Win.Cursor = [Windows.Input.Cursors]::Wait
    try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
        $rel = Invoke-RestMethod -Uri $ThanosReleasesApi -UseBasicParsing -TimeoutSec 15 `
            -Headers @{ 'User-Agent' = 'Thanos-Larp-Launcher'; 'Accept' = 'application/vnd.github+json' }
    } catch {
        $Win.Cursor = $null
        $Ui.FooterRight.Text = 'UPDATE CHECK FAILED'
        $r = [Windows.MessageBox]::Show("Could not reach GitHub to check for updates:`r`n$($_.Exception.Message)`r`n`r`nOpen the releases page in your browser instead?", 'Thanos Larp — Updates', 'YesNo', 'Warning')
        if ($r -eq 'Yes') { Start-Process $ThanosReleasesPage }
        return
    }
    $Win.Cursor = $null
    $latest = ConvertTo-ThanosVersion ([string]$rel.tag_name)
    if (-not $latest) { $latest = ConvertTo-ThanosVersion ([string]$rel.name) }
    $page = [string]$rel.html_url
    if ($page -notlike 'https://github.com/LovelyCrybaby/thanos-larp/*') { $page = $ThanosReleasesPage }
    if ($latest -and $installed -and $latest -le $installed) {
        $Ui.FooterRight.Text = "UP TO DATE ($shown)"
        [Windows.MessageBox]::Show("You have the latest version ($shown).", 'Thanos Larp — Updates', 'OK', 'Information') | Out-Null
        return
    }
    $name = if ($latest) { "v$latest" } else { [string]$rel.name }
    $Ui.FooterRight.Text = "UPDATE AVAILABLE: $name"
    $msg = "A newer Thanos Larp is available: $name ($($rel.name)).`r`nInstalled: $shown.`r`n`r`nOpen the download page?`r`n`r`nTo update, download the UPDATE zip and extract it over this folder: your settings, cache and saves are kept."
    if ([Windows.MessageBox]::Show($msg, 'Thanos Larp — Update Available', 'YesNo', 'Information') -eq 'Yes') { Start-Process $page }
}

# First-start guide: shown on LAUNCH GAME until the player has launched once and then run
# PRECOMPILE PIPELINES (or ticks "don't show again"). Markers live in data\.
$FirstStartLaunched = Join-Path $RootDir 'data\first-start-launched.txt'
$FirstStartDone     = Join-Path $RootDir 'data\first-start-done.txt'

function Set-ThanosMarker([string]$Path) {
    try {
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $Path) | Out-Null
        Set-Content -LiteralPath $Path -Value (Get-Date -Format 's') -Encoding UTF8
    } catch {}
}

function Show-ThanosFirstStartGuide {
    # Returns $true to go on launching, $false to cancel.
    if (Test-Path -LiteralPath $FirstStartDone) { return $true }
    $xaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="Thanos Larp — First Start" Width="640" SizeToContent="Height"
        WindowStartupLocation="CenterOwner" WindowStyle="None" ResizeMode="NoResize"
        Background="#0B1220" FontFamily="Segoe UI" ShowInTaskbar="False" Topmost="True">
  <Border BorderBrush="#FF3B3B" BorderThickness="3" Background="#0B1220">
    <StackPanel>
      <Border Background="#C81E1E" Padding="18,14">
        <TextBlock Text="⚠  FIRST START? READ THIS BEFORE YOU PLAY  ⚠" FontFamily="Consolas" FontSize="20"
                   FontWeight="Bold" Foreground="#FFFFFF" HorizontalAlignment="Center" TextWrapping="Wrap"/>
      </Border>
      <StackPanel Margin="26,20,26,8">
        <TextBlock Foreground="#FF4D4D" FontSize="16" FontWeight="Bold" TextWrapping="Wrap" Margin="0,0,0,14"
                   Text="If this is your FIRST time starting the game with Thanos Larp, do these 4 steps in order. Skipping them causes heavy stutter."/>
        <Grid Margin="0,0,0,4">
          <Grid.ColumnDefinitions><ColumnDefinition Width="44"/><ColumnDefinition Width="*"/></Grid.ColumnDefinitions>
          <Grid.RowDefinitions><RowDefinition/><RowDefinition/><RowDefinition/><RowDefinition/></Grid.RowDefinitions>
          <TextBlock Grid.Row="0" Grid.Column="0" Text="1" FontFamily="Consolas" FontSize="26" FontWeight="Bold" Foreground="#FF3B3B"/>
          <TextBlock Grid.Row="0" Grid.Column="1" FontSize="17" Foreground="#FF6B6B" TextWrapping="Wrap" Margin="0,4,0,12">
            <Run FontWeight="Bold" Text="LAUNCH THE GAME"/><Run Text=" (press the button below)."/></TextBlock>
          <TextBlock Grid.Row="1" Grid.Column="0" Text="2" FontFamily="Consolas" FontSize="26" FontWeight="Bold" Foreground="#FF3B3B"/>
          <TextBlock Grid.Row="1" Grid.Column="1" FontSize="17" Foreground="#FF6B6B" TextWrapping="Wrap" Margin="0,4,0,12">
            <Run FontWeight="Bold" Text="LET IT REACH THE MAIN MENU"/><Run Text=" (or load into the world once so all render-phase pipelines are recorded too), then close it ("/><Run FontWeight="Bold" Text="Alt+F4"/><Run Text=") and wait ~5s."/></TextBlock>
          <TextBlock Grid.Row="2" Grid.Column="0" Text="3" FontFamily="Consolas" FontSize="26" FontWeight="Bold" Foreground="#FF3B3B"/>
          <TextBlock Grid.Row="2" Grid.Column="1" FontSize="17" Foreground="#FF6B6B" TextWrapping="Wrap" Margin="0,4,0,12">
            <Run Text="Back in this launcher, press "/><Run FontWeight="Bold" Text="PRECOMPILE PIPELINES"/><Run Text=" and "/><Run FontWeight="Bold" Text="WAIT"/><Run Text=" until its window says it is finished."/></TextBlock>
          <TextBlock Grid.Row="3" Grid.Column="0" Text="4" FontFamily="Consolas" FontSize="26" FontWeight="Bold" Foreground="#FF3B3B"/>
          <TextBlock Grid.Row="3" Grid.Column="1" FontSize="17" Foreground="#FF6B6B" TextWrapping="Wrap" Margin="0,4,0,12">
            <Run Text="Now press "/><Run FontWeight="Bold" Text="LAUNCH GAME"/><Run Text=" again and play."/></TextBlock>
        </Grid>
        <Border x:Name="NextStep" Visibility="Collapsed" Background="#3A0D0D" BorderBrush="#FF3B3B" BorderThickness="2" Padding="12,10" Margin="0,0,0,12">
          <TextBlock Foreground="#FFFFFF" FontSize="15" FontWeight="Bold" TextWrapping="Wrap"
                     Text="Pipeline list recorded! NEXT: press CANCEL, then PRECOMPILE PIPELINES (step 3) and wait until it finishes."/>
        </Border>
        <TextBlock Foreground="#8BA5C2" FontSize="12.5" TextWrapping="Wrap" Margin="0,0,0,12"
                   Text="This message clears automatically once PRECOMPILE PIPELINES finishes cleanly with a recorded catalog."/>
        <CheckBox x:Name="ChkNever" Foreground="#D4E6FA" FontSize="13" Margin="0,0,0,6"
                  Content="I have already done this — don't show this message again"/>
      </StackPanel>
      <StackPanel Orientation="Horizontal" HorizontalAlignment="Right" Margin="26,6,26,20">
        <Button x:Name="BtnCancel" Content="CANCEL" Width="120" Height="40" Margin="0,0,12,0" FontFamily="Consolas" FontSize="14"
                Foreground="#D4E6FA" Background="#13243A" BorderBrush="#2E4F75" BorderThickness="1" Cursor="Hand"/>
        <Button x:Name="BtnGo" Content="OK, LAUNCH GAME (STEP 1)" Width="260" Height="40" FontFamily="Consolas" FontSize="14" FontWeight="Bold"
                Foreground="#FFFFFF" Background="#C81E1E" BorderBrush="#FF3B3B" BorderThickness="1" Cursor="Hand" IsDefault="True"/>
      </StackPanel>
    </StackPanel>
  </Border>
</Window>
'@
    try {
        $dlg = [Windows.Markup.XamlReader]::Parse($xaml)
    } catch {
        $ans = [Windows.MessageBox]::Show("FIRST START?`n`n1. Launch the game.`n2. Wait until the Main Menu (or load into the world once), then press Alt+F4 and wait ~5s.`n3. Press PRECOMPILE PIPELINES and wait until it finishes.`n4. Launch the game again.`n`nLaunch now?", 'Thanos Larp — First Start', 'OKCancel', 'Warning')
        return ($ans -eq 'OK')
    }
    try { $dlg.Owner = $Win } catch {}
    $chk = $dlg.FindName('ChkNever')
    $resolvedCache = Resolve-ThanosCacheRoot $Settings.CacheDir
    $cpFile = if ($resolvedCache) { Join-Path $resolvedCache 'pipelines\created-pipelines.bin' } else { '' }
    $hasCatalog = $cpFile -and (Test-Path -LiteralPath $cpFile) -and ((Get-Item -LiteralPath $cpFile).Length -gt 64)
    # Launched before with a recorded pipeline catalog: point at step 3.
    if ((Test-Path -LiteralPath $FirstStartLaunched) -and $hasCatalog) {
        $dlg.FindName('NextStep').Visibility = 'Visible'
        $dlg.FindName('BtnGo').Content = 'LAUNCH ANYWAY'
        $dlg.FindName('BtnGo').IsDefault = $false
        $dlg.FindName('BtnCancel').IsDefault = $true
    }
    $dlg.FindName('BtnGo').Add_Click({ $dlg.DialogResult = $true })
    $dlg.FindName('BtnCancel').Add_Click({ $dlg.DialogResult = $false })
    $dlg.Add_MouseLeftButtonDown({ try { $dlg.DragMove() } catch {} })
    $go = [bool]$dlg.ShowDialog()
    if ($chk.IsChecked) { Set-ThanosMarker $FirstStartDone }
    return $go
}

function Start-ThanosGame {
    Save-AllConfig
    if (-not (Show-ThanosFirstStartGuide)) { return }
    if (-not (Test-Path -LiteralPath $ExePath)) {
        [Windows.MessageBox]::Show("bin\Thanos Larp.exe not found in $BinDir.", 'Thanos Larp', 'OK', 'Error') | Out-Null
        return
    }
    $title = Read-ThanosTitleInfo $Settings.GameDir
    if (-not $title -or -not (Test-Path -LiteralPath (Join-Path $Settings.GameDir $title.Exe))) {
        [Windows.MessageBox]::Show("Pick a valid Game Directory containing MicrosoftGame.Config and the game's executable.", 'Thanos Larp', 'OK', 'Warning') | Out-Null
        return
    }
    $running = @(Get-Process -Name 'Thanos Larp' -ErrorAction SilentlyContinue)
    if ($running) {
        $ans = [Windows.MessageBox]::Show("Thanos Larp.exe is already running. Terminate it and relaunch?", 'Thanos Larp', 'YesNo', 'Question')
        if ($ans -ne 'Yes') { return }
        $running | Stop-Process -Force -ErrorAction SilentlyContinue
        $running | Wait-Process -Timeout 10 -ErrorAction SilentlyContinue
    }

    # Auto-ensure cache folders & compatibility manifest exist before launch
    $compat = Repair-ThanosCache -CacheDir $Settings.CacheDir -Hardware $Hw -Settings $Settings -ArchiveMismatchedBlobs
    if ($compat.Ok) { Set-CachePathBoth $compat.ResolvedPath }

    Set-ThanosModMenu ($Settings.ModMenu -eq 'On')
    $spec = Get-ThanosLaunchSpec -Hardware $Hw -Settings $Settings -RootDir $RootDir

    if (($spec.Game['upscaler'] -eq 'xess' -or $spec.Env.Contains('THANOS_XESS_FG')) -and -not (Ensure-ThanosXess)) {
        [Windows.MessageBox]::Show("Intel XeSS SDK could not be downloaded. Falling back to FSR for this launch.", 'Thanos Larp', 'OK', 'Warning') | Out-Null
        if ($spec.Game['upscaler'] -eq 'xess') { $spec.Game['upscaler'] = 'fsr' }
        if ($spec.Env.Contains('THANOS_XESS_FG')) {
            $spec.Env.Remove('THANOS_XESS_FG'); $spec.Game['frame_generation'] = '2x'; $spec.Game['frame_generator'] = 'fsr'
            # As Get-ThanosLaunchSpec sets it for FSR frame generation on Radeon.
            if ($Hw.Vendor -eq 'AMD') { $spec.Env['THANOS_FSR_FG_PROXY'] = '1' }
        }
    }

    Write-GameSettingsFile -TitleId $title.TitleId -GameMap $spec.Game
    if ($spec.Env.Contains('THANOS_ULTRAWIDE_DLL') -and $spec.UwSize -match '^(\d+)x(\d+)$') {
        $uwIni = Join-Path (Split-Path -Parent $spec.Env['THANOS_ULTRAWIDE_DLL']) 'uw-options.ini'
        [IO.File]::WriteAllText($uwIni, "[Options]`r`nWidth=$($Matches[1])`r`nHeight=$($Matches[2])`r`n")
    }

    Get-ChildItem env: | Where-Object Name -match '^THANOS_' | ForEach-Object { Remove-Item "env:$($_.Name)" }
    $env:THANOS_GAME_DIR  = $Settings.GameDir
    $env:THANOS_CACHE_DIR = $spec.CacheDir
    $env:THANOS_DATA_DIR  = Join-Path $RootDir 'data'
    $env:THANOS_FSR_PATH  = Join-Path $BinDir 'fsr'
    $env:THANOS_DLSS_PATH = Join-Path $BinDir 'dlss'
    $env:THANOS_XESS_PATH = Join-Path $BinDir 'xess'
    foreach ($k in $spec.Env.Keys) { Set-Item "env:$k" ([string]$spec.Env[$k]) }

    $logsDir = Join-Path $RootDir 'logs'
    New-Item -ItemType Directory -Force -Path $logsDir, (Join-Path $RootDir 'data'), $spec.CacheDir | Out-Null
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $logFile = Join-Path $logsDir "run-$stamp.log"

    @(
        "Thanos Larp | $($Hw.Cpu) | $($Hw.Threads) threads | $($Hw.RamGB) GB RAM | $($Hw.Gpu) $($Hw.Gen) $($Hw.VramGB) GB",
        $spec.Summary,
        "cache: $($spec.CacheDir)",
        "command: $($spec.Cmd -join ' ')",
        "memory limit: $($Hw.CommitLimitGB) GB (RAM + page file) | page file grows: $($Hw.PagefileGrows)"
    ) +
    @($spec.Advice | ForEach-Object { "advice: $_" }) +
    ($spec.Game.GetEnumerator() | Sort-Object Name | ForEach-Object { "game: $($_.Name) = $($_.Value)" }) +
    (Get-ChildItem env: | Where-Object Name -match '^THANOS_' | Sort-Object Name | ForEach-Object { "$($_.Name)=$($_.Value)" }) |
    Set-Content -LiteralPath (Join-Path $logsDir "settings-$stamp.txt") -Encoding UTF8

    $argsList = @('run', "`"$(Join-Path $Settings.GameDir $title.Exe)`"", '--execute') + $spec.Cmd + @('--')
    if ($Settings.Intro -eq 'Skip') { $argsList += '-skipToIIS' }

    Start-Process -FilePath $ExePath -WorkingDirectory $RootDir -ArgumentList $argsList -WindowStyle Hidden `
        -RedirectStandardOutput $logFile -RedirectStandardError "$logFile.err"
    if (-not (Test-Path -LiteralPath $FirstStartLaunched)) { Set-ThanosMarker $FirstStartLaunched }
    $Ui.FooterRight.Text = "LAUNCHED // LOG: run-$stamp.log"
    Append-CacheLog "Launched game with cache $($spec.CacheDir)."
    foreach ($a in @($spec.Advice)) { if ($a -notlike 'UPSCALER:*') { Append-CacheLog $a } }
}

# Wire navigation
function Show-Page($active) {
    foreach ($p in @($Ui.PageCore, $Ui.PageTex, $Ui.PagePerf, $Ui.PageCache, $Ui.PageMods)) {
        $p.Visibility = if ($p -eq $active) { 'Visible' } else { 'Collapsed' }
    }
    Refresh-LaunchSummary
}
$Ui.NavCore.Add_Checked({ Show-Page $Ui.PageCore })
$Ui.NavTex.Add_Checked({ Show-Page $Ui.PageTex })
$Ui.NavPerf.Add_Checked({ Show-Page $Ui.PagePerf })
$Ui.NavCache.Add_Checked({ Show-Page $Ui.PageCache })
$Ui.NavMods.Add_Checked({ Show-Page $Ui.PageMods })

# Window chrome events
$Ui.TitleBar.Add_MouseLeftButtonDown({ try { $Win.DragMove() } catch { } })
$Ui.BtnMin.Add_Click({ $Win.WindowState = 'Minimized' })
$Ui.BtnClose.Add_Click({ Save-AllConfig; $Win.Close() })

# Directory & Cache actions
$Ui.BtnBrowseGame.Add_Click({
    $p = Browse-Folder 'Select Game Folder (contains MicrosoftGame.Config)' $Ui.TxtGameDir.Text
    if ($p) { $Ui.TxtGameDir.Text = $p; Pull-UiToSettings; Save-ThanosSettings $Settings; Refresh-AllStatus }
})
$Ui.BtnBrowseCacheCore.Add_Click({
    $p = Browse-Folder 'Select Cache Directory (yours or a shared cache folder)' $Ui.TxtCacheDirCore.Text
    if ($p) { Set-CachePathBoth $p; Append-CacheLog "Selected cache directory: $p" }
})
$Ui.BtnBrowseCacheMgr.Add_Click({
    $p = Browse-Folder 'Select Cache Directory (yours or a shared cache folder)' $Ui.TxtCacheDirMgr.Text
    if ($p) { Set-CachePathBoth $p; Append-CacheLog "Selected cache directory: $p" }
})
$Ui.BtnDefaultCacheMgr.Add_Click({
    Set-CachePathBoth (Join-Path $RootDir 'cache')
    Append-CacheLog "Reset cache directory to local \cache."
})
$Ui.BtnRefreshCache.Add_Click({ Set-CachePathBoth $Ui.TxtCacheDirMgr.Text; Append-CacheLog 'Rescanned cache directory.' })
$Ui.BtnMakeCompatCore.Add_Click({ Run-MakeCompatible })
$Ui.BtnMakeCompatMgr.Add_Click({ Run-MakeCompatible })
$Ui.BtnOpenCacheCore.Add_Click({ $d = Resolve-ThanosCacheRoot $Ui.TxtCacheDirCore.Text; if ($d) { New-Item -ItemType Directory -Force -Path $d | Out-Null; Start-Process explorer.exe "`"$d`"" } })
$Ui.BtnOpenCacheMgr.Add_Click({ $d = Resolve-ThanosCacheRoot $Ui.TxtCacheDirMgr.Text; if ($d) { New-Item -ItemType Directory -Force -Path $d | Out-Null; Start-Process explorer.exe "`"$d`"" } })

$Ui.BtnImportCache.Add_Click({
    Pull-UiToSettings
    $src = Browse-Folder "Select External Cache or Share Pack to Convert & Merge into Your Cache" ''
    if (-not $src) { return }
    $Ui.FooterRight.Text = 'CONVERTING & MERGING EXTERNAL CACHE...'
    $res = Import-ThanosExternalCache -SourceDir $src -TargetCache $Settings.CacheDir -ExePath $ExePath -Hardware $Hw -Settings $Settings
    foreach ($a in $res.Actions) { Append-CacheLog $a }
    Refresh-AllStatus
    $Ui.FooterRight.Text = if ($res.Ok) { 'EXTERNAL CACHE MERGED & ADAPTED' } else { 'MERGE FAILED' }
    if ($res.Ok) {
        $ans = [Windows.MessageBox]::Show(
            "External cache converted and merged into your cache!`n`n$($res.Message)`n`nPrecompile all pipelines for your GPU now?",
            'Thanos Larp — Cache Merged', 'YesNo', 'Information'
        )
        if ($ans -eq 'Yes') { Run-Precompile }
    } else {
        [Windows.MessageBox]::Show($res.Message, 'Thanos Larp — Import Cache', 'OK', 'Warning') | Out-Null
    }
})

$Ui.BtnExportCache.Add_Click({
    Pull-UiToSettings
    $dst = Browse-Folder 'Choose Destination Folder for Shareable Cache Pack' ''
    if (-not $dst) { return }
    $Ui.FooterRight.Text = 'EXPORTING SHAREABLE CACHE...'
    $res = Export-ThanosShareableCache -SourceCache $Settings.CacheDir -DestDir $dst -Hardware $Hw -Settings $Settings `
        -IncludeBlobs:([bool]$Ui.ChkExportBlobs.IsChecked) -IncludeDStorage:([bool]$Ui.ChkExportDStorage.IsChecked)
    Append-CacheLog $res.Message
    $Ui.FooterRight.Text = if ($res.Ok) { 'SHARE PACK EXPORTED' } else { 'EXPORT FAILED' }
    [Windows.MessageBox]::Show($res.Message, 'Thanos Larp — Export Cache', 'OK', $(if ($res.Ok) { 'Information' } else { 'Warning' })) | Out-Null
})

$Ui.BtnSyncLocal.Add_Click({
    Pull-UiToSettings
    $res = Sync-ThanosLocalAppDataCache -TargetCache $Settings.CacheDir
    Append-CacheLog $res.Message
    Refresh-AllStatus
    [Windows.MessageBox]::Show($res.Message, 'Thanos Larp — Sync Cache', 'OK', $(if ($res.Ok) { 'Information' } else { 'Warning' })) | Out-Null
})

function Update-ChamferButton {
    param([System.Windows.Controls.Button]$Btn, [double]$Cut = 11.0)
    $w = $Btn.ActualWidth
    $h = $Btn.ActualHeight
    if ($w -le 2 -or $h -le 2) { return }
    $path = $Btn.Template.FindName('Bd', $Btn)
    if (-not $path) { return }
    $c = [Math]::Min($Cut, [Math]::Min($w, $h) * 0.4)
    $p = 0.5
    $g = New-Object System.Windows.Media.StreamGeometry
    $ctx = $g.Open()
    $ctx.BeginFigure((New-Object System.Windows.Point($c, $p)), $true, $true)
    $ctx.LineTo((New-Object System.Windows.Point(($w - $p), $p)), $true, $false)
    $ctx.LineTo((New-Object System.Windows.Point(($w - $p), ($h - $c))), $true, $false)
    $ctx.LineTo((New-Object System.Windows.Point(($w - $c), ($h - $p))), $true, $false)
    $ctx.LineTo((New-Object System.Windows.Point($p, ($h - $p))), $true, $false)
    $ctx.LineTo((New-Object System.Windows.Point($p, $c)), $true, $false)
    $ctx.Close()
    $g.Freeze()
    $path.Data = $g
}
foreach ($cbBtn in @($Ui.BtnLaunch, $Ui.BtnMakeCompatMgr)) {
    $cbBtn.Add_Loaded({ param($s, $e) Update-ChamferButton $s })
    $cbBtn.Add_SizeChanged({ param($s, $e) Update-ChamferButton $s })
}

$Ui.BtnLaunch.Add_Click({ Start-ThanosGame })
$Ui.BtnPrecompileCore.Add_Click({ Run-Precompile })
$Ui.BtnPrecompileMgr.Add_Click({ Run-Precompile })
$Ui.BtnSaveCore.Add_Click({ Save-AllConfig; Refresh-AllStatus; $Ui.FooterRight.Text = "CONFIG SAVED TO Thanos Larp.ini" })
$Ui.BtnStabilityFirst.Add_Click({
    # The settings with no lock-up in the analysed logs: no frame generation (no generated-frame
    # work or Anti-Lag 2 pairing), GPU headroom from the Quality render scale, and High-RAM
    # residency only where 40 GB of RAM can carry it.
    $script:ThanosApplyingUi = $true
    try {
        $Ui.CmbFrameGen.SelectedItem       = 'Off'
        Update-FrameGenVersionUi 'Off'
        $Ui.CmbAntiLag.SelectedItem        = 'On'
        $Ui.CmbUpscaleQuality.SelectedItem = 'Quality'
        if ($Hw.RamGB -lt 40) { $Ui.CmbHighRam.SelectedItem = 'Off' }
        # '30 game, 60 shown' turns frame generation on by itself: the same game rate without it.
        $fg30Cap = ([string]$Ui.CmbFrameRate.SelectedItem -eq '30 game, 60 shown')
        if ($fg30Cap) { $Ui.CmbFrameRate.SelectedItem = '30' }
    } finally {
        $script:ThanosApplyingUi = $false
    }
    Save-AllConfig
    Refresh-AllStatus
    $Ui.FooterRight.Text = "STABILITY FIRST: FG OFF, LOW LATENCY ON, QUALITY$(if ($Hw.RamGB -lt 40) { ', RAM PERF OFF' })$(if ($fg30Cap) { ', 30 FPS CAP' }) // SAVED"
})

$Ui.BtnOpenLogs.Add_Click({ $d = Join-Path $RootDir 'logs'; New-Item -ItemType Directory -Force -Path $d | Out-Null; Start-Process explorer.exe "`"$d`"" })
$Ui.BtnOpenData.Add_Click({ $d = Join-Path $RootDir 'data'; New-Item -ItemType Directory -Force -Path $d | Out-Null; Start-Process explorer.exe "`"$d`"" })
$Ui.BtnOpenRoot.Add_Click({ Start-Process explorer.exe "`"$RootDir`"" })
$Ui.BtnZipLogs.Add_Click({ try { Save-ThanosLogZip } catch { [Windows.MessageBox]::Show("Log zip error: $($_.Exception.Message)", 'Thanos Larp', 'OK', 'Warning') | Out-Null } })
$Ui.BtnExportSettings.Add_Click({ try { Export-ThanosFullSettings } catch { [Windows.MessageBox]::Show("Export error: $($_.Exception.Message)", 'Thanos Larp', 'OK', 'Warning') | Out-Null } })
$Ui.BtnCheckUpdates.Add_Click({ Invoke-ThanosUpdateCheck })
$Ui.BtnExportLauncher.Add_Click({ try { Export-ThanosLauncherSettings } catch { [Windows.MessageBox]::Show("Export error: $($_.Exception.Message)", 'Thanos Larp', 'OK', 'Warning') | Out-Null } })
$Ui.BtnImportLauncher.Add_Click({ try { Import-ThanosLauncherSettings } catch { [Windows.MessageBox]::Show("Import error: $($_.Exception.Message)", 'Thanos Larp', 'OK', 'Warning') | Out-Null } })
$Ui.BtnOpenLogsCore.Add_Click({ $d = Join-Path $RootDir 'logs'; New-Item -ItemType Directory -Force -Path $d | Out-Null; Start-Process explorer.exe "`"$d`"" })

# Live summary refresh on combo changes (0 disk I/O — instant!)
$Ui.CmbControls.Add_SelectionChanged({
    if (-not $script:ThanosApplyingUi) {
        $script:ThanosApplyingUi = $true
        try {
            $pairedPrompt = switch ([string]$Ui.CmbControls.SelectedItem) {
                'Mouse and keyboard' { 'Keyboard' }
                'Auto'               { 'Auto (active control scheme)' }
                'Controller only'    { 'Xbox' }
                default              { $null }
            }
            if ($pairedPrompt) { $Ui.CmbPrompts.SelectedItem = $pairedPrompt }
        } finally {
            $script:ThanosApplyingUi = $false
        }
    }
    Refresh-LaunchSummary
})
$Ui.CmbFrameGen.Add_SelectionChanged({
    if (-not $script:ThanosApplyingUi) {
        Update-FrameGenVersionUi ([string]$Ui.CmbFrameGen.SelectedItem)
        Refresh-LaunchSummary
    }
})
# Turning Anti-Lag on with frame generation, or frame generation on with Anti-Lag: the hint pops up
# under the control just changed (Test-ThanosAntiLagFgPair).
foreach ($pairName in 'CmbAntiLag', 'CmbFrameGen') {
    $Ui[$pairName].Add_SelectionChanged({
        param($sender, $e)
        if ($script:ThanosApplyingUi) { return }
        if (Test-ThanosAntiLagFgPair) { Show-ThanosHint $sender $ThanosAntiLagFgHint }
    })
}
foreach ($cbName in @(
    'CmbProfile','CmbConsole','CmbResolution','CmbWindow','CmbIntro','CmbCompileCore','CmbPrecompileScope',
    'CmbUpscaler','CmbUpscaleQuality','CmbSharpening','CmbFsrVersion','CmbTexDetail','CmbTexStreaming','CmbAniso','CmbMipBias',
    'CmbGI','CmbRT','CmbRTDyn','CmbFirstPerson','CmbUltimate','CmbMotionBlur','CmbDistantDetail','CmbEffectsPreset','CmbLightingPreset','CmbReflectionQuality','CmbVignette','CmbDepthOfField','CmbLanguage',
    'CmbFrameRate','CmbAntiLag','CmbEvenPacing','CmbCloseRecover','CmbOverlay',
    'CmbHighRam','CmbDirectFeed','CmbDStorageMB','CmbKeptMipMB','CmbCrashFix','CmbAsyncSaves','CmbCrashData',
    'CmbSwapBuffers','CmbBufferAhead','CmbSendAsPrepared','CmbFsrFgVersion','CmbWaveLanes','CmbPreloadThreads','CmbCpuCores','CmbKeepDrawn',
    'CmbPrompts','CmbVehicleAutoCenter','CmbModMenu','CmbUltrawide'
)) {
    $Ui[$cbName].Add_SelectionChanged({ Refresh-LaunchSummary })
}

$Ui.CmbFontSpacing.Add_SelectionChanged({
    if ($script:ThanosApplyingUi) { return }
    $Settings.FontSpacing = [string]$Ui.CmbFontSpacing.SelectedItem
    Apply-ThanosFontSpacing $Settings.FontSpacing
})

$Ui.TxtCacheDirCore.Add_LostFocus({ if ($Ui.TxtCacheDirMgr.Text -ne $Ui.TxtCacheDirCore.Text) { $Ui.TxtCacheDirMgr.Text = $Ui.TxtCacheDirCore.Text }; Refresh-AllStatus })
$Ui.TxtCacheDirMgr.Add_LostFocus({ if ($Ui.TxtCacheDirCore.Text -ne $Ui.TxtCacheDirMgr.Text) { $Ui.TxtCacheDirCore.Text = $Ui.TxtCacheDirMgr.Text }; Refresh-AllStatus })

Refresh-AllStatus
Append-CacheLog "Thanos Larp initialized. Active cache: $($Settings.CacheDir)"

if ($SelfTest) {
    Write-Output "SELFTEST_OK Title='$($Win.Title)' Summary='$($Ui.LblLaunchSummary.Text -replace '\r?\n', ' | ')' Verdict='$($Ui.SideCacheBadge.Text)' Binds=$($BindBoxes.Count)"
    $Win.Close()
    exit 0
}

[void]$Win.ShowDialog()
