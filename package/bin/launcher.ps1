# The larp hybrid V2 launcher: Foolery Larp's window (its theme, header, module rail and cards, from foolery-larp
# v2026.12.07.1 release\Foolery Larp.ps1) over the hybrid's files. Started by launcher.cmd.
#   - Game: the in-game menu's (F10) settings, read from and written to data\7952987A\settings.ini, so the
#     launcher and F10 always agree; the console (launcher.ini) and the game's folder (game-dir.txt).
#   - Performance and Troubleshooting: options.ini (bin\launch.ps1 turns it into larp.exe's switches).
#   - Controls: bindings.ini.  Benchmark: bin\benchmark.ps1 (after Jaxe's Tune).  Tools: logs, export.
# Comments in every file are kept. launcher-classic.cmd starts the plain launcher of earlier versions.
param([string]$Root = (Split-Path -Parent $PSScriptRoot), [switch]$NoStart, [switch]$SelfTest)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName PresentationFramework, PresentationCore, WindowsBase, System.Windows.Forms, System.Drawing
if (-not $SelfTest) {
    # The console this runs in is hidden here, not by `-WindowStyle Hidden` in launcher.cmd: Windows hands that
    # "hidden" to the first window the process shows, which could be this window.
    Add-Type -Namespace LarpLauncher -Name Native -MemberDefinition @'
[DllImport("kernel32.dll")] public static extern System.IntPtr GetConsoleWindow();
[DllImport("user32.dll")] public static extern bool ShowWindow(System.IntPtr window, int show);
'@
    [void][LarpLauncher.Native]::ShowWindow([LarpLauncher.Native]::GetConsoleWindow(), 0)
}
. (Join-Path $PSScriptRoot 'benchmark.ps1')

$ini = Join-Path $Root 'options.ini'
$state = Join-Path $Root 'launcher.ini'
$gameDirFile = Join-Path $Root 'game-dir.txt'
$settingsFile = Join-Path $Root 'data\7952987A\settings.ini'
$bindFile = Join-Path $Root 'bindings.ini'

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

# --- the PC: the card (for defaults and the header), memory ---
$card = try {
    # The card the game runs on: a dedicated one before a CPU's built-in graphics (larp asks Windows for the
    # high-performance adapter; the first one Windows lists can be the built-in one).
    $all = @(Get-CimInstance Win32_VideoController | Where-Object { $_.Name -notmatch 'Basic|Virtual|Remote' })
    $builtIn = '^(AMD )?Radeon\(TM\) Graphics$|^AMD Radeon Graphics$|Radeon(\(TM\))? [0-9]+M|Vega [0-9]+ Graphics|Intel\(R\) (UHD|HD|Iris|Arc\(TM\) Graphics$)|^Intel\(R\) Graphics'
    $dedicated = @($all | Where-Object { $_.Name -notmatch $builtIn })
    if ($dedicated.Count -gt 0) { $dedicated | Select-Object -First 1 } else { $all | Select-Object -First 1 }
} catch { $null }
$gpu = if ($card) { $card.Name } else { 'unknown' }
$driver = if ($card) { $card.DriverVersion } else { '' }
$isAmd = $gpu -match 'AMD|Radeon'
$isNvidia = $gpu -match 'NVIDIA|GeForce|RTX|GTX'
$ramGB = try { [Math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB) } catch { 0 }
$cpuName = try { ((Get-CimInstance Win32_Processor | Select-Object -First 1).Name -replace '\s+', ' ').Trim() } catch { '' }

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

[xml]$Xaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="LARP HYBRID V2" Width="1140" Height="780" MinWidth="1020" MinHeight="680"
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
  <Border Background="{StaticResource TacticalGridBrush}" BorderBrush="#00DCFF" BorderThickness="1.5">
    <Grid>
      <Grid.RowDefinitions>
        <RowDefinition Height="52"/>
        <RowDefinition Height="*"/>
        <RowDefinition Height="34"/>
      </Grid.RowDefinitions>

      <Border x:Name="TitleBar" Grid.Row="0" Background="#0D1626" BorderBrush="#1D3654" BorderThickness="0,0,0,1">
        <Grid Margin="18,0,12,0">
          <StackPanel Orientation="Horizontal" VerticalAlignment="Center">
            <Polygon Points="0,8 8,0 16,8 8,16" Fill="#00DCFF" VerticalAlignment="Center" Margin="0,0,10,0"/>
            <TextBlock Text="LARP HYBRID V2" FontFamily="Consolas" FontWeight="Bold" FontSize="18" Foreground="#FFFFFF" VerticalAlignment="Center"/>
            <Border Background="#112C44" BorderBrush="#00DCFF" BorderThickness="1" Margin="14,0,0,0" Padding="8,2" VerticalAlignment="Center">
              <TextBlock Text="ICE 4.5.1 // FOOLERY // JAXE" FontFamily="Consolas" FontSize="10.5" Foreground="#00DCFF"/>
            </Border>
          </StackPanel>
          <StackPanel Orientation="Horizontal" HorizontalAlignment="Right" VerticalAlignment="Center">
            <TextBlock x:Name="HdrHwLabel" FontFamily="Consolas" FontSize="11" Foreground="#8BA5C2" VerticalAlignment="Center" Margin="0,0,18,0"/>
            <Button x:Name="BtnMin" Content="—" Width="32" Height="28" Style="{StaticResource OutlineBtn}" Padding="0" Margin="0,0,6,0"/>
            <Button x:Name="BtnClose" Content="✕" Width="32" Height="28" Style="{StaticResource OutlineBtn}" Padding="0" Foreground="#FF6B7B"/>
          </StackPanel>
        </Grid>
      </Border>

      <Grid Grid.Row="1">
        <Grid.ColumnDefinitions>
          <ColumnDefinition Width="236"/>
          <ColumnDefinition Width="*"/>
        </Grid.ColumnDefinitions>

        <Border Grid.Column="0" Background="{StaticResource BgRail}" BorderBrush="#1B324E" BorderThickness="0,0,1,0" Padding="12,16">
          <DockPanel LastChildFill="True">
            <StackPanel DockPanel.Dock="Top">
              <TextBlock Text="MODULES" FontFamily="Consolas" FontSize="10.5" Foreground="#4E7399" Margin="8,0,0,8"/>
              <RadioButton x:Name="Nav1" Content="01 // GAME"            Style="{StaticResource NavBtn}" IsChecked="True"/>
              <RadioButton x:Name="Nav2" Content="02 // PERFORMANCE"     Style="{StaticResource NavBtn}"/>
              <RadioButton x:Name="Nav3" Content="03 // TROUBLESHOOTING" Style="{StaticResource NavBtn}"/>
              <RadioButton x:Name="Nav4" Content="04 // CONTROLS"        Style="{StaticResource NavBtn}"/>
              <RadioButton x:Name="Nav5" Content="05 // BENCHMARK"       Style="{StaticResource NavBtn}"/>
              <RadioButton x:Name="Nav6" Content="06 // TOOLS"           Style="{StaticResource NavBtn}"/>
            </StackPanel>
            <Border DockPanel.Dock="Bottom" VerticalAlignment="Bottom" Background="#0D192A" BorderBrush="#1E3654" BorderThickness="1" Padding="12">
              <StackPanel>
                <TextBlock Text="SHADER CACHE" FontFamily="Consolas" FontSize="10" Foreground="#6D8FB3"/>
                <TextBlock x:Name="SideCache" FontFamily="Consolas" FontSize="10.5" Foreground="#D4E6FA" TextWrapping="Wrap" Margin="0,2,0,8"/>
                <Separator Background="#1B324E" Margin="0,0,0,8"/>
                <TextBlock Text="ACTIVE ENGINE" FontFamily="Consolas" FontSize="10" Foreground="#6D8FB3"/>
                <TextBlock x:Name="SideEngine" FontFamily="Consolas" FontSize="10.5" Foreground="#20E389" TextWrapping="Wrap" Margin="0,2,0,0"/>
              </StackPanel>
            </Border>
          </DockPanel>
        </Border>

        <Grid Grid.Column="1" Margin="20,16,20,16">
          <ScrollViewer x:Name="Page1" VerticalScrollBarVisibility="Auto"><StackPanel x:Name="Body1"/></ScrollViewer>
          <ScrollViewer x:Name="Page2" VerticalScrollBarVisibility="Auto" Visibility="Collapsed"><StackPanel x:Name="Body2"/></ScrollViewer>
          <ScrollViewer x:Name="Page3" VerticalScrollBarVisibility="Auto" Visibility="Collapsed"><StackPanel x:Name="Body3"/></ScrollViewer>
          <ScrollViewer x:Name="Page4" VerticalScrollBarVisibility="Auto" Visibility="Collapsed"><StackPanel x:Name="Body4"/></ScrollViewer>
          <ScrollViewer x:Name="Page5" VerticalScrollBarVisibility="Auto" Visibility="Collapsed"><StackPanel x:Name="Body5"/></ScrollViewer>
          <ScrollViewer x:Name="Page6" VerticalScrollBarVisibility="Auto" Visibility="Collapsed"><StackPanel x:Name="Body6"/></ScrollViewer>
        </Grid>
      </Grid>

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

$Win = [Windows.Markup.XamlReader]::Load((New-Object System.Xml.XmlNodeReader $Xaml))
$Ui = @{}
foreach ($n in 'TitleBar', 'HdrHwLabel', 'BtnMin', 'BtnClose', 'SideCache', 'SideEngine', 'FooterLeft', 'FooterRight',
    'Nav1', 'Nav2', 'Nav3', 'Nav4', 'Nav5', 'Nav6', 'Page1', 'Page2', 'Page3', 'Page4', 'Page5', 'Page6',
    'Body1', 'Body2', 'Body3', 'Body4', 'Body5', 'Body6') { $Ui[$n] = $Win.FindName($n) }
$brush = { param($hex) (New-Object System.Windows.Media.BrushConverter).ConvertFromString($hex) }

# --- building blocks: a page title, a card (cyan edge, title), a two-column grid of choices ---
$Choices = @{}
function Add-PageTitle($body, [string]$text, [string]$sub) {
    $t = New-Object System.Windows.Controls.TextBlock
    $t.Text = $text; $t.FontFamily = 'Consolas'; $t.FontSize = 17; $t.FontWeight = 'Bold'; $t.Foreground = & $brush '#FFFFFF'
    $t.Margin = '0,0,0,4'
    [void]$body.Children.Add($t)
    if ($sub) {
        $s = New-Object System.Windows.Controls.TextBlock
        $s.Text = $sub; $s.FontSize = 11.5; $s.Foreground = & $brush '#8BA5C2'; $s.TextWrapping = 'Wrap'; $s.Margin = '0,0,0,12'
        [void]$body.Children.Add($s)
    }
}
function New-Card($body, [string]$title, [string]$accent = '#00DCFF') {
    $b = New-Object System.Windows.Controls.Border
    $b.Background = $Win.FindResource('BgCard'); $b.BorderBrush = $Win.FindResource('LineSoft'); $b.BorderThickness = 1; $b.Margin = '0,0,0,14'
    $g = New-Object System.Windows.Controls.Grid
    $r = New-Object System.Windows.Shapes.Rectangle
    $r.Width = 3; $r.Fill = & $brush $accent; $r.HorizontalAlignment = 'Left'
    [void]$g.Children.Add($r)
    $sp = New-Object System.Windows.Controls.StackPanel
    $sp.Margin = '16,14'
    $h = New-Object System.Windows.Controls.TextBlock
    $h.Text = $title; $h.FontFamily = 'Consolas'; $h.FontSize = 11.5; $h.FontWeight = 'Bold'; $h.Foreground = & $brush $accent; $h.Margin = '0,0,0,10'
    [void]$sp.Children.Add($h)
    [void]$g.Children.Add($sp)
    $b.Child = $g
    [void]$body.Children.Add($b)
    $sp
}
function New-Grid($card, [int]$columns = 2) {
    $u = New-Object System.Windows.Controls.Primitives.UniformGrid
    $u.Columns = $columns
    [void]$card.Children.Add($u)
    $u
}
function Add-Note($card, [string]$text, [string]$color = '#8BA5C2') {
    $t = New-Object System.Windows.Controls.TextBlock
    $t.Text = $text; $t.FontSize = 11.5; $t.Foreground = & $brush $color; $t.TextWrapping = 'Wrap'; $t.Margin = '0,2,0,6'
    [void]$card.Children.Add($t)
    $t
}
function New-Button([string]$text, [string]$style = 'OutlineBtn') {
    $b = New-Object System.Windows.Controls.Button
    $b.Content = $text; $b.Style = $Win.FindResource($style); $b.Margin = '0,0,10,0'
    $b
}
# A choice: label above, the list, the hint below (and as the tooltip). $items: @(label, value) pairs.
function Add-Choice($grid, [string]$id, [string]$label, [object[]]$items, [string]$current, [string]$hint, $page) {
    $sp = New-Object System.Windows.Controls.StackPanel
    $sp.Margin = '0,0,14,12'
    $l = New-Object System.Windows.Controls.TextBlock
    $l.Text = $label; $l.FontSize = 11.5; $l.Foreground = & $brush '#9AB4CF'; $l.Margin = '0,0,0,4'
    [void]$sp.Children.Add($l)
    $c = New-Object System.Windows.Controls.ComboBox
    foreach ($i in $items) { [void]$c.Items.Add($i[0]) }
    $at = 0
    for ($i = 0; $i -lt $items.Count; $i++) { if ($items[$i][1] -eq $current) { $at = $i; break } }
    $c.SelectedIndex = $at
    $c.Tag = $page
    # The wheel scrolls the page, not the choice under the pointer (a stray turn changed choices such as the
    # RX 6000 fix, which builds every shader again); open the list to pick by wheel.
    $c.Add_PreviewMouseWheel({
        param($s, $e)
        if ($s.IsDropDownOpen) { return }
        $e.Handled = $true
        $s.Tag.ScrollToVerticalOffset($s.Tag.VerticalOffset - $e.Delta / 2)
    })
    $c.Add_SelectionChanged({ Update-Summary })
    [void]$sp.Children.Add($c)
    if ($hint) {
        $c.ToolTip = $hint
        $h = New-Object System.Windows.Controls.TextBlock
        $h.Text = $hint; $h.FontSize = 10.5; $h.Foreground = & $brush '#6D8FB3'; $h.TextWrapping = 'Wrap'; $h.Margin = '0,3,0,0'
        [void]$sp.Children.Add($h)
    }
    [void]$grid.Children.Add($sp)
    $Choices[$id] = @{ Items = $items; Combo = $c }
}
function V([string]$id) { $x = $Choices[$id]; $x.Items[[Math]::Max(0, $x.Combo.SelectedIndex)][1] }
function Set-V([string]$id, [string]$value) {
    $x = $Choices[$id]
    for ($i = 0; $i -lt $x.Items.Count; $i++) { if ($x.Items[$i][1] -eq $value) { $x.Combo.SelectedIndex = $i; return } }
}

# ============================== 01 // GAME ==============================
$b = $Ui.Body1; $pg = $Ui.Page1
Add-PageTitle $b '01 // GAME' 'The same settings as F10 in the game: a change in either shows in the other. The fixes for your card are chosen automatically.'

$card = New-Card $b 'PATHS'
Add-Note $card 'Game folder (the one with game_scarlett_master.exe)' '#9AB4CF' | Out-Null
$row = New-Object System.Windows.Controls.Grid
[void]$row.ColumnDefinitions.Add((New-Object System.Windows.Controls.ColumnDefinition))
$cd = New-Object System.Windows.Controls.ColumnDefinition; $cd.Width = 'Auto'; [void]$row.ColumnDefinitions.Add($cd)
$gameBox = New-Object System.Windows.Controls.TextBox
$gameBox.IsReadOnly = $true
$gameBox.Text = if (Test-Path $gameDirFile) { (Get-Content $gameDirFile -TotalCount 1).Trim() } else { '(not chosen yet: Browse)' }
[void]$row.Children.Add($gameBox)
$browse = New-Button 'BROWSE'; $browse.Margin = '8,0,0,0'
[System.Windows.Controls.Grid]::SetColumn($browse, 1)
[void]$row.Children.Add($browse)
[void]$card.Children.Add($row)
function Select-GameFolder {
    $pick = New-Object System.Windows.Forms.FolderBrowserDialog
    $pick.Description = 'The game''s folder: the one with game_scarlett_master.exe'
    if ($pick.ShowDialog() -ne 'OK') { return }
    if (Test-Path (Join-Path $pick.SelectedPath 'game_scarlett_master.exe')) {
        Set-Content -Path $gameDirFile -Value $pick.SelectedPath -Encoding utf8
        $gameBox.Text = $pick.SelectedPath
    } else {
        [System.Windows.MessageBox]::Show('There is no game_scarlett_master.exe in that folder.', 'larp hybrid') | Out-Null
    }
}
$browse.Add_Click({ Select-GameFolder })
$cacheDir = if ((Get-Opt 'cache_dir' 'default') -ne 'default') { Get-Opt 'cache_dir' 'default' } else { Join-Path $Root 'cache' }
Add-Note $card "Shader and pipeline cache: $cacheDir (options.ini cache_dir)" | Out-Null

$card = New-Card $b 'DISPLAY'
$g = New-Grid $card
Add-Choice $g 'console' 'Console' @(@('Xbox Series X (best picture, 12 GB+ video memory)', 'x'), @('Xbox Series S (for cards with 8 GB)', 's')) $console '' $pg
Add-Choice $g 'resolution' 'Resolution' @(@('The game''s (default)', 'default'), @('3840x2160', '3840x2160'), @('2560x1440', '2560x1440'), @('1920x1080', '1920x1080'), @('1664x936', '1664x936'), @('1280x720', '1280x720')) (Get-Set 'resolution' 'default') '' $pg
Add-Choice $g 'borderless' 'Display' @(@('Window', 'off'), @('Borderless fullscreen', 'on')) (Get-Set 'borderless' 'off') '' $pg
Add-Choice $g 'frame_rate' 'Frame-rate cap' @(@('30 (the game''s own)', '30'), @('40', '40'), @('60 (default)', '60')) (Get-Set 'frame_rate' '60') 'A cap the card holds every frame is smoother than a higher one it misses.' $pg

$card = New-Card $b 'UPSCALING & FRAME GENERATION'
$g = New-Grid $card
$ownUpscaler = if ($isNvidia) { 'dlss' } else { 'fsr' }
Add-Choice $g 'upscaler' 'Upscaler' @(@('FSR (AMD)', 'fsr'), @('DLSS (NVIDIA cards only)', 'dlss'), @('The game''s own (no frame generation)', 'off')) (Get-Set 'upscaler' $ownUpscaler) '' $pg
Add-Choice $g 'upscaler_mode' 'Upscaler quality' @(@('Native (full resolution, upscaler smooths edges only)', 'native'), @('Quality', 'quality'), @('Balanced (default)', 'balanced'), @('Performance', 'performance'), @('Ultra performance (blurry)', 'ultra performance')) (Get-Set 'upscaler_mode' 'balanced') '' $pg
Add-Choice $g 'upscaler_sharpening' 'Sharpening' @(@('Off (default)', 'off'), @('0.2', '0.2'), @('0.4', '0.4'), @('0.6', '0.6'), @('0.8', '0.8'), @('1.0', '1')) (Get-Set 'upscaler_sharpening' 'off') '' $pg
Add-Choice $g 'fsr_version' 'FSR upscaler version' @(@('Auto (FSR 3.1; FSR 4 on RX 9000)', 'default'), @('FSR 3.1', '3.1'), @('FSR 4 (fast on RX 9000 only)', '4'), @('The runtime''s newest', 'auto')) (Get-Opt 'fsr_version' 'default') 'FSR 4 runs a slower path on an RX 7000 or older: 3.1 leaves more GPU time.' $pg
# Frame generation in one list: Intel XeSS (options.ini xess_fg, made at the start) or the game menu's FSR/DLSS.
$fgs = @(@('Off (default: a steady frame rate without generated frames)', 'off'),
    @('FSR 2x', 'fsr2'), @('FSR 3x (where the card offers it; else 2x)', 'fsr3'), @('FSR 4x (where the card offers it; else 2x)', 'fsr4'),
    @('DLSS 2x (NVIDIA cards only)', 'dlss2'), @('DLSS 3x (NVIDIA RTX 50)', 'dlss3'), @('DLSS 4x (NVIDIA RTX 50)', 'dlss4'),
    @('Intel XeSS 2x (failed on every frame on an RDNA 3 card)', 'xess2'), @('Intel XeSS 3x (Intel Arc; other cards show 2x)', 'xess3'), @('Intel XeSS 4x (Intel Arc; other cards show 2x)', 'xess4'))
$fgNow = switch -Regex ((Get-Opt 'xess_fg' 'off')) {
    '^[234]$' { 'xess' + $_; break }
    default {
        $n = Get-Set 'frame_generation' 'off'
        if ($n -match '^([234])x$') { if ((Get-Set 'frame_generator' 'fsr') -eq 'dlss') { 'dlss' + $Matches[1] } else { 'fsr' + $Matches[1] } } else { 'off' }
    }
}
Add-Choice $g 'framegen' 'Frame generation' $fgs $fgNow 'Needs FSR or DLSS as upscaler (set for you). XeSS downloads Intel''s files once (77 MB).' $pg
$lowLags = @(@($(if ($isNvidia) { 'AMD Anti-Lag 2 (AMD cards only)' } else { 'AMD Anti-Lag 2 (default)' }), 'antilag2'),
    @($(if ($isNvidia) { 'NVIDIA Reflex (default)' } else { 'NVIDIA Reflex (NVIDIA cards only)' }), 'reflex'),
    @('NVIDIA Reflex + Boost (NVIDIA cards only)', 'boost'), @('Off', 'off'))
$lagDefault = if ($isNvidia) { 'reflex' } elseif ($isAmd) { 'antilag2' } else { 'off' }
$lagNow = if ((Get-Set 'antilag2' '') -eq 'on') { 'antilag2' } elseif ((Get-Set 'reflex' '') -in 'on', 'boost') { if ($gameSet['reflex'] -eq 'boost') { 'boost' } else { 'reflex' } } elseif ((Get-Set 'antilag2' '') -eq 'off' -or (Get-Set 'reflex' '') -eq 'off') { 'off' } else { $lagDefault }
Add-Choice $g 'lowlag' 'Low latency' $lowLags $lagNow '' $pg

$card = New-Card $b 'PICTURE'
$g = New-Grid $card
Add-Choice $g 'texture_detail' 'Texture detail' @(@('Full (default)', 'full'), @('1 level down (8 GB cards)', '1 level down'), @('2 levels down', '2 levels down')) (Get-Set 'texture_detail' 'full') '' $pg
Add-Choice $g 'motion_blur' 'Motion blur' @(@('The game''s (default)', 'default'), @('Off', 'off'), @('On', 'on')) $(if ($gameSet.ContainsKey('motion_blur')) { $gameSet['motion_blur'] } else { 'default' }) '' $pg
Add-Choice $g 'first_person' 'First-person view' @(@('Off (default)', 'off'), @('On', 'on')) (Get-Set 'first_person' 'off') '' $pg

$card = New-Card $b 'INPUT & LANGUAGE'
$g = New-Grid $card
$mouseNow = if ((Get-Opt 'darner_mouse' 'default') -in 'on', 'off') { Get-Opt 'darner_mouse' 'off' } else { Get-Set 'darner_mouse' 'off' }
Add-Choice $g 'darner_mouse' 'Mouse and keyboard' @(@('Off (gamepad)', 'off'), @('On (1:1 mouse camera, keys on the Controls page)', 'on')) $mouseNow '' $pg
Add-Choice $g 'prompts' 'Button prompts' @(@('Auto (key caps with mouse and keyboard on, else PlayStation/Xbox)', 'auto'), @('Keyboard key caps', 'keys'), @('PlayStation symbols', 'playstation'), @('Xbox (the game''s own)', 'xbox')) (Get-Opt 'prompts' 'auto') 'Key caps show the keys you press, as your keyboard layout prints them; in a driver seat, the driving keys.' $pg
Add-Choice $g 'language' 'Menu language' @(@('English (default)', 'default'), @('Deutsch', 'de'), @('Francais', 'fr'), @('Polski', 'pl'), @('Turkce', 'tr'), @('Chinese (simplified)', 'zh-CN'), @('Chinese (traditional)', 'zh-TW')) $(if ($gameSet.ContainsKey('language')) { $gameSet['language'] } else { 'default' }) '' $pg

# Launch card: the summary and the main buttons.
$lb = New-Object System.Windows.Controls.Border
$lb.Background = & $brush '#0D192B'; $lb.BorderBrush = & $brush '#00DCFF'; $lb.BorderThickness = 1; $lb.Padding = 16
$ls = New-Object System.Windows.Controls.StackPanel
$lt = New-Object System.Windows.Controls.TextBlock
$lt.Text = 'LAUNCH SUMMARY'; $lt.FontFamily = 'Consolas'; $lt.FontSize = 10.5; $lt.Foreground = & $brush '#00DCFF'; $lt.Margin = '0,0,0,4'
[void]$ls.Children.Add($lt)
$summary = New-Object System.Windows.Controls.TextBlock
$summary.FontFamily = 'Consolas'; $summary.FontSize = 12; $summary.Foreground = & $brush '#F0F7FF'; $summary.TextWrapping = 'Wrap'; $summary.Margin = '0,0,0,14'
[void]$ls.Children.Add($summary)
$lr = New-Object System.Windows.Controls.StackPanel
$lr.Orientation = 'Horizontal'
$btnStart = New-Button '▶  START GAME' 'PrimaryBtn'; $btnStart.Width = 220; $btnStart.Height = 44; $btnStart.FontSize = 14; $btnStart.Margin = '0,0,12,0'
$btnSave = New-Button 'SAVE'; $btnSave.Height = 44; $btnSave.Margin = '0,0,12,0'
[void]$lr.Children.Add($btnStart); [void]$lr.Children.Add($btnSave)
[void]$ls.Children.Add($lr)
$lb.Child = $ls
[void]$b.Children.Add($lb)
Add-Note $b 'In the game: F10 opens these settings and more, F9 shows frame rate and memory. The first start after an update builds the shaders once; later starts take seconds.' | Out-Null

# ============================== 02 // PERFORMANCE ==============================
$b = $Ui.Body2; $pg = $Ui.Page2
Add-PageTitle $b '02 // PERFORMANCE' 'The hybrid''s additions. The presets set values only for this run and only where F10 leaves an option at default: what you set in F10 wins, and Off gives the game''s values back.'
$card = New-Card $b 'DETAIL PRESETS'
$g = New-Grid $card
Add-Choice $g 'effects_preset' 'Effects preset' @(@('Off (the game''s values and F10)', 'off'), @('Balanced (lighter effects, close look)', 'balanced'), @('Performance (cheapest effects)', 'performance')) (Get-Opt 'effects_preset' 'off') 'Screen-space samples, parallax, tessellation, volumetrics, particle, grass and soft shadows.' $pg
Add-Choice $g 'lighting_preset' 'Ray tracing preset' @(@('Off (the game''s values and F10)', 'off'), @('Reduced (moving and local RT shadows off)', 'reduced'), @('Minimal (also RT sun shadows, GI low)', 'minimal')) (Get-Opt 'lighting_preset' 'off') 'Ray-traced shadows and global illumination.' $pg
Add-Choice $g 'distant_preset' 'Distant detail' @(@('Off (the game''s values and F10)', 'off'), @('Balanced (small far objects culled, imposters medium)', 'balanced'), @('Performance (also object and grass distance lower)', 'performance')) (Get-Opt 'distant_preset' 'off') 'Culls small objects and lowers far detail: fewer draws in dense areas (foolery-larp''s Far LODs).' $pg
$card = New-Card $b 'FRAME PACING & SAVES'
$g = New-Grid $card
Add-Choice $g 'frame_pacing' 'Frame pacing' @(@('Even (default: frames one interval apart, no catch-up bursts)', 'even'), @('Grid (the clock''s ticks, as larp-amd 4.5)', 'grid')) (Get-Opt 'frame_pacing' 'even') 'Even keeps a 30 or 60 fps cap steady. Grid only to compare.' $pg
Add-Choice $g 'async_saves' 'Game saves' @(@('In the background (default: no stop at autosaves)', 'on'), @('On the game''s thread (as larp-amd 4.5)', 'off')) (Get-Opt 'async_saves' 'on') '' $pg
$card = New-Card $b 'EXPERIMENTAL (FROM FOOLERY)' '#FFB020'
$g = New-Grid $card
Add-Choice $g 'buffer_ahead' 'Buffer copies ahead' @(@('Off (default)', 'off'), @('Measure only (logs what it would save)', 'report'), @('On (experimental)', 'on')) (Get-Opt 'buffer_ahead' 'off') 'Makes buffer copies on a worker before draws need them, against draw-time stalls.' $pg
Add-Choice $g 'send_as_prepared' 'Send lists as prepared' @(@('Off (default)', 'off'), @('Measure only (logs the gain)', 'report'), @('On (experimental)', 'on')) (Get-Opt 'send_as_prepared' 'off') 'The card starts on the first lists while the rest are prepared.' $pg

# ============================== 03 // TROUBLESHOOTING ==============================
$b = $Ui.Body3; $pg = $Ui.Page3
Add-PageTitle $b '03 // TROUBLESHOOTING' 'Change these only to fix a problem, and one at a time. "Auto" is right for most PCs.'
$card = New-Card $b 'CRASHES & SHADERS' '#FFB020'
$g = New-Grid $card
Add-Choice $g 'gpu_debug' 'GPU crash data' @(@('On (default)', 'on'), @('Off', 'off')) (Get-Opt 'gpu_debug' 'on') 'Lets the crash fix learn after a "device removed" and names the cause in the log. Costs no measurable fps.' $pg
Add-Choice $g 'heap_first_lane' 'RX 6000 crash fix' @(@('Auto (on for RX 6000)', 'default'), @('On', 'on'), @('Off', 'off')) (Get-Opt 'heap_first_lane' 'default') 'Keep Auto. A change builds all shaders again (20 to 30 minutes).' $pg
Add-Choice $g 'wave_lanes' 'Shader wave width' @(@('Auto', 'default'), @('32', '32'), @('64', '64')) (Get-Opt 'wave_lanes' 'default') 'A change builds all shaders again.' $pg
Add-Choice $g 'compile_threads' 'Shader build threads' @(@('Max (all of the CPU, default)', 'max'), @('Fewer (3/4 of the CPU, at most 8 on AMD)', 'default')) (Get-Opt 'compile_threads' 'max') 'Fewer only if the first shader build crashes the driver.' $pg
$card = New-Card $b 'PIPELINES & CPU'
$g = New-Grid $card
Add-Choice $g 'pipeline_wait' 'Pipeline wait' @(@('Full (always right)', 'full'), @('8 ms (smoother)', '8'), @('4 ms (smoothest)', '4')) (Get-Opt 'pipeline_wait' 'full') 'Short stutters while driving: try 8 ms. Something can be missing for one frame.' $pg
Add-Choice $g 'pipeline_hold' 'Start waits for' @(@('All shaders (default)', 'all'), @('Only those used before (faster)', 'drawn')) (Get-Opt 'pipeline_hold' 'all') 'Faster to the menu; the rest is built while you play.' $pg
Add-Choice $g 'swap_buffers' 'Swap chain buffers' @(@('2 (default, least lag)', '2'), @('3 (evener when the GPU is the limit)', '3')) (Get-Opt 'swap_buffers' '2') 'larp-amd 4.6 uses 3: smoother frame times at full GPU load, up to one frame more input lag.' $pg
Add-Choice $g 'cpu_cores' 'CPU cores' @(@('Fast cores (default)', 'fast'), @('Free (Windows decides)', 'free')) (Get-Opt 'cpu_cores' 'fast') 'Intel CPUs with E-cores and stutter: try Free.' $pg
$card = New-Card $b 'FRAME GENERATION & ANTI-ALIASING'
$g = New-Grid $card
Add-Choice $g 'fg_proxy' 'Frame generation pacing' @(@('larp (default)', 'off'), @('AMD swap chain (less ghosting; stutter or flicker on some PCs)', 'on')) (Get-Opt 'fg_proxy' 'off') 'Only for FSR frame generation. Go back if it stutters, flickers or shows black frames.' $pg
Add-Choice $g 'fsr_fg_version' 'FSR frame generation version' @(@('Auto (3.1 with AMD''s swap chain)', 'default'), @('3.1', '3.1'), @('4.0 (RX 9000, untested)', '4.0')) (Get-Opt 'fsr_fg_version' 'default') '' $pg
Add-Choice $g 'game_taa' 'Game''s anti-aliasing' @(@('Auto (off while FSR, XeSS or DLSS upscales)', 'auto'), @('Keep the game''s own', 'keep')) (Get-Opt 'game_taa' 'auto') 'Lights or shadows flicker: try Keep (a little softer picture).' $pg

# ============================== 04 // CONTROLS ==============================
$b = $Ui.Body4
Add-PageTitle $b '04 // CONTROLS' 'Used with "Mouse and keyboard" on. Several keys: separate with commas. Keys: letters, digits, Space, Enter, Esc, Tab, Shift, Ctrl, Alt, Backspace, Up, Down, Left, Right, Mouse1 to Mouse5.'
$bindLines = [System.Collections.Generic.List[string]]::new()
if (Test-Path $bindFile) { $bindLines.AddRange([string[]]@(Get-Content $bindFile)) }
$names = [ordered]@{ MoveUp = 'Move forward'; MoveDown = 'Move back'; MoveLeft = 'Move left'; MoveRight = 'Move right'
    RT = 'RT (right trigger)'; LT = 'LT (left trigger)'; A = 'A button'; B = 'B button'; X = 'X button'; Y = 'Y button'
    LB = 'LB (left bumper)'; RB = 'RB (right bumper)'; LS = 'Left stick click'; RS = 'Right stick click'
    Menu = 'Menu button'; View = 'View button'; DpadUp = 'D-pad up'; DpadDown = 'D-pad down'; DpadLeft = 'D-pad left'; DpadRight = 'D-pad right' }
$card = New-Card $b 'KEY BINDINGS (bindings.ini)'
$g = New-Grid $card 2
$keyBoxes = @{}
foreach ($k in $names.Keys) {
    $cur = ''
    foreach ($line in $bindLines) { if ($line -match "^\s*$k\s*=\s*(.*?)\s*(#.*)?$") { $cur = $Matches[1]; break } }
    $sp = New-Object System.Windows.Controls.StackPanel
    $sp.Margin = '0,0,14,10'
    $l = New-Object System.Windows.Controls.TextBlock
    $l.Text = $names[$k]; $l.FontSize = 11.5; $l.Foreground = & $brush '#9AB4CF'; $l.Margin = '0,0,0,4'
    [void]$sp.Children.Add($l)
    $t = New-Object System.Windows.Controls.TextBox
    $t.Text = $cur
    [void]$sp.Children.Add($t)
    [void]$g.Children.Add($sp)
    $keyBoxes[$k] = $t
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

# ============================== 05 // BENCHMARK ==============================
$b = $Ui.Body5; $pg = $Ui.Page5
Add-PageTitle $b '05 // BENCHMARK' 'After Jaxe''s Tune: finds the most detail that holds your frame rate on this PC.'
$card = New-Card $b 'HOW IT RUNS' '#FFB020'
Add-Note $card ("The game starts and closes by itself up to $($BenchSteps.Count) times (about 3 to 4 minutes each). Each time it presses through the menus, loads your last save and turns the camera around the busiest view for 100 seconds, with a 60 fps cap so the room above your target shows. Your resolution, upscaler and F10 settings stay; the steps change only the detail presets:") | Out-Null
$i = 1
foreach ($st in $BenchSteps) { Add-Note $card "   $i. $($st.N)" '#D4E6FA' | Out-Null; $i++ }
Add-Note $card 'It stops at the first step that holds the target and keeps that step''s presets (Performance page). Don''t touch the mouse, keyboard or controller until the result shows. Each run''s log is kept in logs\bench-*.log.' | Out-Null
$card = New-Card $b 'RUN'
$g = New-Grid $card
Add-Choice $g 'bench_target' 'Target frame rate' @(@('30 fps', '30'), @('40 fps', '40'), @('60 fps', '60')) '30' '' $pg
$btnBench = New-Button '▶  START BENCHMARK' 'PrimaryBtn'; $btnBench.Width = 240; $btnBench.Height = 44; $btnBench.HorizontalAlignment = 'Left'
[void]$card.Children.Add($btnBench)
$benchOut = New-Object System.Windows.Controls.TextBox
$benchOut.IsReadOnly = $true; $benchOut.TextWrapping = 'Wrap'; $benchOut.MinHeight = 150; $benchOut.Margin = '0,12,0,0'; $benchOut.VerticalScrollBarVisibility = 'Auto'
$last = Get-ChildItem (Join-Path $Root 'logs') -Filter 'bench-*.txt' -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending | Select-Object -First 1
$benchOut.Text = if ($last) { "Last result ($($last.Name)):`r`n" + [IO.File]::ReadAllText($last.FullName) } else { 'No benchmark yet.' }
[void]$card.Children.Add($benchOut)

# ============================== 06 // TOOLS ==============================
$b = $Ui.Body6
Add-PageTitle $b '06 // TOOLS' ''
$card = New-Card $b 'LOGS & REPORTS'
$wp = New-Object System.Windows.Controls.WrapPanel
$btnLogs = New-Button 'OPEN LOGS'; $btnZip = New-Button 'ZIP LOGS FOR A REPORT'; $btnExport = New-Button 'EXPORT SETTINGS'
foreach ($x in $btnLogs, $btnZip, $btnExport) { [void]$wp.Children.Add($x) }
[void]$card.Children.Add($wp)
Add-Note $card 'Export settings writes every option of the in-game menu (F10), default included, as a complete settings.ini, with options.ini''s lines at the end as comments.' | Out-Null
$card = New-Card $b 'QUICK FOLDERS'
$wp = New-Object System.Windows.Controls.WrapPanel
$btnData = New-Button 'OPEN SAVES / DATA'; $btnRoot = New-Button 'OPEN INSTALL FOLDER'; $btnCache = New-Button 'OPEN CACHE'; $btnClassic = New-Button 'CLASSIC LAUNCHER'
foreach ($x in $btnData, $btnRoot, $btnCache, $btnClassic) { [void]$wp.Children.Add($x) }
[void]$card.Children.Add($wp)

# ============================== saving ==============================
function Save-Choices {
    try { Save-Keys } catch { [System.Windows.MessageBox]::Show("Controls: $($_.Exception.Message)", 'larp hybrid') | Out-Null }
    $fgPick = V 'framegen'
    $values = [ordered]@{}
    foreach ($k in 'heap_first_lane', 'wave_lanes', 'fsr_fg_version', 'gpu_debug', 'pipeline_wait', 'cpu_cores', 'compile_threads',
        'pipeline_hold', 'fg_proxy', 'game_taa', 'prompts', 'frame_pacing', 'fsr_version', 'async_saves', 'effects_preset',
        'lighting_preset', 'distant_preset', 'buffer_ahead', 'send_as_prepared', 'swap_buffers') { $values[$k] = V $k }
    $values['xess_fg'] = if ($fgPick -match '^xess([234])$') { $Matches[1] } else { 'off' }
    Write-Options $values
    # options.ini no longer fixes what the game's settings hold (it would win over F10 and this window).
    Write-Options ([ordered]@{ frame_rate = 'default'; darner_mouse = 'default'; antilag2 = 'menu' })
    $up = V 'upscaler'
    # Frame generation takes its inputs from larp's upscaler: with the game's own, FSR (or DLSS) is set.
    if ($fgPick -ne 'off' -and $up -eq 'off') { $up = $ownUpscaler; Set-V 'upscaler' $up }
    $lag = V 'lowlag'
    $game = [ordered]@{
        resolution          = V 'resolution'
        borderless          = V 'borderless'
        frame_rate          = V 'frame_rate'
        upscaler            = $up
        upscaler_mode       = V 'upscaler_mode'
        upscaler_sharpening = V 'upscaler_sharpening'
        frame_generation    = $(if ($fgPick -match '^(fsr|dlss)([234])$') { $Matches[2] + 'x' } else { 'off' })
        frame_generator     = $(if ($fgPick -like 'dlss*') { 'dlss' } else { 'fsr' })
        antilag2            = $(if ($lag -eq 'antilag2') { 'on' } else { 'off' })
        reflex              = $(if ($lag -eq 'reflex') { 'on' } elseif ($lag -eq 'boost') { 'boost' } else { 'off' })
        texture_detail      = V 'texture_detail'
        motion_blur         = V 'motion_blur'
        first_person        = V 'first_person'
        darner_mouse        = V 'darner_mouse'
        language            = V 'language'
    }
    Write-Settings $game
    Set-Content -Path $state -Value (V 'console') -Encoding ascii
    $Ui.FooterRight.Text = "SAVED $(Get-Date -Format 'HH:mm:ss')"
}

function Update-Summary {
    if (-not $summary -or $Choices.Count -lt 10) { return }
    try {
        $res = V 'resolution'; if ($res -eq 'default') { $res = 'game''s resolution' }
        $up = V 'upscaler'
        $upText = if ($up -eq 'off') { 'game''s upscaler' } else { "$($up.ToUpper()) $(V 'upscaler_mode')$(if ($up -eq 'fsr') { ' (' + $(switch (V 'fsr_version') { 'default' { 'auto version' } 'auto' { 'newest' } default { 'v' + $_ } }) + ')' })" }
        $presets = @(foreach ($p in 'effects_preset', 'lighting_preset', 'distant_preset') { $v = V $p; if ($v -ne 'off') { "$($p -replace '_preset', '') $v" } })
        $summary.Text = "Xbox Series $((V 'console').ToUpper()) // $res // $(V 'frame_rate') fps cap, $(V 'frame_pacing') pacing // $upText`n" +
            "Frame generation: $(V 'framegen') // presets: $(if ($presets) { $presets -join ', ' } else { 'off' }) // saves: $(if ((V 'async_saves') -eq 'on') { 'background' } else { 'game thread' })"
    } catch { }
}

# ============================== actions ==============================
# Every option of the in-game menu (F10), in the menu's order, from larp-game's settings table
# (crates\larp-game\src\settings.rs): key, page, label, values. For Export settings.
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
    $out.Add('; options.ini (the launcher''s Performance and Troubleshooting pages and the switches for larp.exe), as comments:')
    $out.Add('; to use them, put these lines into options.ini without the leading "; ".')
    foreach ($k in @($launcherOpts.Keys | Sort-Object)) { $out.Add("; $k = $($launcherOpts[$k])") }
    [IO.File]::WriteAllLines($pick.FileName, [string[]]$out, (New-Object System.Text.UTF8Encoding($false)))
    Start-Process explorer.exe "/select,`"$($pick.FileName)`""
    $Ui.FooterRight.Text = 'SETTINGS EXPORTED'
}

function Save-LogZip {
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
        [System.Windows.MessageBox]::Show('No logs yet: start the game once.', 'larp hybrid') | Out-Null
    }
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
function Open-Folder([string]$dir) { New-Item -ItemType Directory -Force $dir | Out-Null; Start-Process explorer.exe "`"$dir`"" }

function Start-Benchmark {
    if (Get-BenchGame $Root) { [System.Windows.MessageBox]::Show('Close the game first.', 'larp hybrid') | Out-Null; return }
    if (-not (Test-Path $gameDirFile)) { Select-GameFolder; if (-not (Test-Path $gameDirFile)) { return } }
    $target = [int](V 'bench_target')
    $ask = "BENCHMARK: this runs the game as a test, not to play.`n`nThe game starts and closes by itself up to $($BenchSteps.Count) times (about 3 to 4 minutes each). Each time it presses through the menus, loads your last save and turns the camera, to find the most detail that holds $target fps.`n`nDon't touch the mouse, keyboard or controller until the result shows. Start?"
    if ([System.Windows.MessageBox]::Show($ask, 'larp hybrid benchmark', 'YesNo', 'Warning') -ne 'Yes') { return }
    Save-Choices
    $Win.Hide()
    try {
        $r = Invoke-HybridBenchmark -Root $Root -Target $target -SeriesS ((V 'console') -eq 's') -Status { param($line) $null = $line }
    } catch {
        $Win.Show()
        [System.Windows.MessageBox]::Show("Benchmark: $($_.Exception.Message)", 'larp hybrid') | Out-Null
        return
    }
    $Win.Show(); $Win.Activate() | Out-Null
    if ($null -ne $r.Kept -and $BenchSteps[$r.Kept].Set) {
        foreach ($k in $BenchSteps[$r.Kept].Set.Keys) { Set-V $k $BenchSteps[$r.Kept].Set[$k] }
        Save-Choices
    }
    $benchOut.Text = $r.Report
    $Ui.FooterRight.Text = 'BENCHMARK DONE'
    [System.Windows.MessageBox]::Show($r.Report, 'larp hybrid benchmark') | Out-Null
}

function Start-Game {
    Save-Choices
    if (-not (Test-Path $gameDirFile)) {
        Select-GameFolder
        if (-not (Test-Path $gameDirFile)) { return }
    }
    if (-not $NoStart) {
        $cmd = if ((V 'console') -eq 's') { 'series-s.cmd' } else { 'series-x.cmd' }
        Start-Process -FilePath (Join-Path $Root $cmd) -WorkingDirectory $Root
    }
    $Win.Close()
}

# ============================== wiring ==============================
$pages = @($Ui.Page1, $Ui.Page2, $Ui.Page3, $Ui.Page4, $Ui.Page5, $Ui.Page6)
function Show-Page($active) { foreach ($p in $pages) { $p.Visibility = if ($p -eq $active) { 'Visible' } else { 'Collapsed' } } }
$Ui.Nav1.Add_Checked({ Show-Page $Ui.Page1 })
$Ui.Nav2.Add_Checked({ Show-Page $Ui.Page2 })
$Ui.Nav3.Add_Checked({ Show-Page $Ui.Page3 })
$Ui.Nav4.Add_Checked({ Show-Page $Ui.Page4 })
$Ui.Nav5.Add_Checked({ Show-Page $Ui.Page5 })
$Ui.Nav6.Add_Checked({ Show-Page $Ui.Page6 })
$Ui.TitleBar.Add_MouseLeftButtonDown({ try { $Win.DragMove() } catch { } })
$Ui.BtnMin.Add_Click({ $Win.WindowState = 'Minimized' })
$Ui.BtnClose.Add_Click({ $Win.Close() })
$btnStart.Add_Click({ Start-Game })
$btnSave.Add_Click({ Save-Choices })
$btnBench.Add_Click({ Start-Benchmark })
$btnLogs.Add_Click({ Open-Folder (Join-Path $Root 'logs') })
$btnZip.Add_Click({ try { Save-LogZip } catch { [System.Windows.MessageBox]::Show("Zip: $($_.Exception.Message)", 'larp hybrid') | Out-Null } })
$btnExport.Add_Click({ try { Export-Settings } catch { [System.Windows.MessageBox]::Show("Export: $($_.Exception.Message)", 'larp hybrid') | Out-Null } })
$btnData.Add_Click({ Open-Folder (Join-Path $Root 'data') })
$btnRoot.Add_Click({ Open-Folder $Root })
$btnCache.Add_Click({ Open-Folder $cacheDir })
$btnClassic.Add_Click({ Start-Process -FilePath (Join-Path $Root 'launcher-classic.cmd') -WorkingDirectory $Root; $Win.Close() })

# Foolery's chamfered main buttons: the corner cut drawn to each button's size.
function Update-ChamferButton([System.Windows.Controls.Button]$Btn, [double]$Cut = 11.0) {
    $w = $Btn.ActualWidth; $h = $Btn.ActualHeight
    if ($w -le 2 -or $h -le 2) { return }
    $path = $Btn.Template.FindName('Bd', $Btn)
    if (-not $path) { return }
    $c = [Math]::Min($Cut, [Math]::Min($w, $h) * 0.4); $p = 0.5
    $geo = New-Object System.Windows.Media.StreamGeometry
    $ctx = $geo.Open()
    $ctx.BeginFigure((New-Object System.Windows.Point($c, $p)), $true, $true)
    $ctx.LineTo((New-Object System.Windows.Point(($w - $p), $p)), $true, $false)
    $ctx.LineTo((New-Object System.Windows.Point(($w - $p), ($h - $c))), $true, $false)
    $ctx.LineTo((New-Object System.Windows.Point(($w - $c), ($h - $p))), $true, $false)
    $ctx.LineTo((New-Object System.Windows.Point($p, ($h - $p))), $true, $false)
    $ctx.LineTo((New-Object System.Windows.Point($p, $c)), $true, $false)
    $ctx.Close(); $geo.Freeze()
    $path.Data = $geo
}
foreach ($cb in $btnStart, $btnBench) {
    $cb.Add_Loaded({ param($s, $e) Update-ChamferButton $s })
    $cb.Add_SizeChanged({ param($s, $e) Update-ChamferButton $s })
}

$Ui.HdrHwLabel.Text = ("$gpu // $ramGB GB RAM" -replace 'AMD Radeon\(TM\) ', 'AMD ')
$shaders = Join-Path $cacheDir 'shaders'
$Ui.SideCache.Text = if (Test-Path $shaders) { "$cacheDir`nshaders ready" } else { "$cacheDir`nempty: the first start builds every shader (20 to 30 minutes)" }
$build = Join-Path $Root 'BUILD.txt'
$Ui.SideEngine.Text = 'bin\larp.exe' + $(if (Test-Path $build) { "`n" + ((Get-Content $build -TotalCount 1) -replace '^.*commit ([0-9a-f]+).*$', 'commit $1') } else { '' })
$Ui.FooterLeft.Text = "$cpuName // $Root"
Update-Summary

if ($SelfTest) {
    Write-Output "SELFTEST_OK choices=$($Choices.Count) keys=$($keyBoxes.Count) f10=$($f10Options.Count) summary='$($summary.Text -replace '\r?\n', ' | ')'"
    exit 0
}
[void]$Win.ShowDialog()
