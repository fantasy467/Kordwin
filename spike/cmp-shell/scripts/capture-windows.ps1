param(
    [string]$Exe = "",
    [string]$OutDir = "cmp-spike-shots",
    [string]$ScaleLabel = ""
)

# One-click Windows screenshot script for the CMP spike.
# 1) Set Windows Settings -> System -> Display -> Scale to 100% / 125% / 150% / 200% (sign out/in if Windows asks).
# 2) Run this script at each scale (optionally pass -ScaleLabel 125).
# It captures real-window screenshots (light + dark, main + fonts) at the current OS scale.

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($Exe)) {
    $candidates = Get-ChildItem -Path $root -Recurse -Filter "KordwinCmpSpike.exe" -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -match "\\app\\" } | Select-Object -First 1
    if ($null -eq $candidates) {
        $candidates = Get-ChildItem -Path $root -Recurse -Filter "KordwinCmpSpike.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
    }
    if ($null -eq $candidates) { throw "KordwinCmpSpike.exe not found; pass -Exe <path-to-exe>." }
    $Exe = $candidates.FullName
}
if (-not (Test-Path $Exe)) { throw "Exe not found: $Exe" }

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$dpi = 96
try {
    $applied = (Get-ItemProperty -Path "HKCU:\Control Panel\Desktop\WindowMetrics" -Name "AppliedDPI" -ErrorAction SilentlyContinue).AppliedDPI
    if ($applied) { $dpi = [int]$applied }
} catch { }
if ([string]::IsNullOrWhiteSpace($ScaleLabel)) {
    $ScaleLabel = [string]([math]::Round($dpi / 96.0 * 100))
}
Write-Host "DPI=$dpi Scale=$ScaleLabel% Exe=$Exe OutDir=$OutDir"

Add-Type -AssemblyName System.Windows.Forms
$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$w = [Math]::Min(1280, [Math]::Max(900, $screen.Width - 80))
$h = [Math]::Min(860, [Math]::Max(620, $screen.Height - 120))
Write-Host "Screen=$($screen.Width)x$($screen.Height) Window=${w}x${h}"

foreach ($page in @("main", "fonts")) {
    foreach ($theme in @("light", "dark")) {
        $out = Join-Path $OutDir "cmp-window-$page-$theme-${ScaleLabel}pct.png"
        if (Test-Path $out) { Remove-Item $out -Force }
        $args = @(
            "--page", $page, "--theme", $theme,
            "--window-width=$w", "--window-height=$h",
            "--window-capture=$out"
        )
        $p = Start-Process -FilePath $Exe -ArgumentList $args -PassThru
        if (-not $p.WaitForExit(30000)) { try { $p.Kill() } catch { } ; throw "Capture timed out: $out" }
        if (Test-Path $out) {
            $len = (Get-Item $out).Length
            Write-Host "CAPTURED $out bytes=$len"
        } else {
            Write-Warning "WINDOW_CAPTURE_FAILED $out"
        }
    }
}
Write-Host "DONE. Files in $OutDir"
