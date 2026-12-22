param(
    [Parameter(Mandatory=$true)][string]$AppDir,
    [Parameter(Mandatory=$true)][string]$SidecarExe,
    [Parameter(Mandatory=$true)][string]$OutDir,
    [Parameter(Mandatory=$true)][string]$Reports
)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $OutDir, $Reports | Out-Null

Copy-Item -Force $SidecarExe (Join-Path $AppDir 'kordwin-sidecar.exe')
$lic = Join-Path $PSScriptRoot '..\licenses'
if (Test-Path $lic) { Copy-Item -Recurse -Force $lic (Join-Path $AppDir 'licenses') }
$rd = Join-Path $PSScriptRoot '..\README.txt'
if (Test-Path $rd) { Copy-Item -Force $rd (Join-Path $AppDir 'README.txt') }

$exe = Join-Path $AppDir 'Kordwin.exe'
if (-not (Test-Path $exe)) { throw "Kordwin.exe not found in $AppDir" }

function Get-DirBytes([string]$path) {
    $sum = 0L
    Get-ChildItem -Path $path -Recurse -File | ForEach-Object { $sum += $_.Length }
    return $sum
}

$zip = Join-Path $OutDir 'kordwin-cmp-win.zip'
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path (Join-Path $AppDir '*') -DestinationPath $zip -CompressionLevel Optimal

$sizeLines = @()
$sizeLines += "APP_IMAGE_BYTES=$(Get-DirBytes $AppDir)"
$sizeLines += "PORTABLE_ZIP_BYTES=$((Get-Item $zip).Length)"
$sizeLines += "SIDECAR_BYTES=$((Get-Item (Join-Path $AppDir 'kordwin-sidecar.exe')).Length)"
$msi = Get-ChildItem "desktop/build/compose/binaries" -Recurse -Filter '*.msi' -ErrorAction SilentlyContinue | Select-Object -First 1
$inst = Get-ChildItem "desktop/build/compose/binaries" -Recurse -Filter 'Kordwin-0.*.exe' -ErrorAction SilentlyContinue | Select-Object -First 1
if ($msi) { $sizeLines += "MSI_BYTES=$($msi.Length)" } else { $sizeLines += "MSI_BYTES=MISSING" }
if ($inst) { $sizeLines += "INSTALLER_EXE_BYTES=$($inst.Length)" } else { $sizeLines += "INSTALLER_EXE_BYTES=MISSING" }
$sizeLines | Set-Content -Path (Join-Path $Reports 'sizes.txt') -Encoding UTF8
$sizeLines | ForEach-Object { Write-Host $_ }

# Offscreen Compose renders (light/dark x 100/125/150/200% density overrides; NOT OS scaling)
$renderDir = Join-Path $Reports 'render'
& $exe --render-dir $renderDir | Out-Host
Write-Host "RENDER_COUNT=$((Get-ChildItem $renderDir -Filter *.png -ErrorAction SilentlyContinue | Measure-Object).Count)"

# Cold start (AOT ON release app-image, 3 runs: process creation -> first frame visible)
$starts = @()
for ($i = 0; $i -lt 3; $i++) {
    $dd = Join-Path $env:TEMP "kordwin-cold-$i"
    Remove-Item -Recurse -Force $dd -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force $dd | Out-Null
    $ff = Join-Path $Reports "first-frame-$i.txt"
    Remove-Item -Force $ff -ErrorAction SilentlyContinue
    $env:KORDWIN_DATA_DIR = $dd
    $p = Start-Process -FilePath $exe -ArgumentList @('--smoke', '--first-frame-out', $ff, '--data-dir', $dd) -PassThru
    Wait-Process -Id $p.Id -Timeout 40 -ErrorAction SilentlyContinue
    if (Test-Path $ff) {
        $line = Get-Content $ff | Select-Object -First 1
        if ($line -match 'cold_from_process_ms=(\d+)') { $starts += [int]$Matches[1] }
        Write-Host "COLD_START_RUN_$i=$($starts[-1])"
    }
    $klog = Join-Path $dd 'logs\kordwin.log'
    if (Test-Path $klog) {
        $logText = Get-Content $klog -Raw
        $scStart = $logText -match 'kordwin-sidecar starting'
        $scStage = $logText -match 'stage=P8-R1'
        Write-Host "SIDECAR_LOG_RUN_$i started=$scStart stage_p8r1=$scStage"
        if ($i -eq 0 -and (-not $scStart -or -not $scStage)) { throw "sidecar did not launch during smoke run; log=$klog" }
    } else {
        Write-Host "SIDECAR_LOG_RUN_$i missing=$klog"
        if ($i -eq 0) { throw "missing sidecar log after smoke: $klog" }
    }
    Start-Sleep -Milliseconds 400
    Get-Process -Name 'Kordwin','kordwin-sidecar' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
}
$coldLines = @()
$coldLines += "COLD_START_RUNS=$($starts -join ',')"
if ($starts.Count -gt 0) {
    $sorted = $starts | Sort-Object
    $median = if ($sorted.Count % 2 -eq 1) { $sorted[[int]($sorted.Count / 2)] } else { [int](($sorted[$sorted.Count / 2 - 1] + $sorted[$sorted.Count / 2]) / 2) }
    $coldLines += "COLD_START_MEDIAN_MS=$median"
}
$coldLines | Set-Content -Path (Join-Path $Reports 'cold-start.txt') -Encoding UTF8
$coldLines | ForEach-Object { Write-Host $_ }

# Process-tree memory while app + sidecar are alive (no playback/login => hidden WebView2 bridge not spawned in CI)
$dd = Join-Path $env:TEMP 'kordwin-mem'
Remove-Item -Recurse -Force $dd -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $dd | Out-Null
$env:KORDWIN_DATA_DIR = $dd
$p = Start-Process -FilePath $exe -ArgumentList @('--hold-seconds', '7', '--data-dir', $dd) -PassThru
Start-Sleep -Seconds 4
$memLines = @()
$wsTotal = 0L
$privTotal = 0L
$procs = Get-Process -Name 'Kordwin','kordwin-sidecar' -ErrorAction SilentlyContinue
foreach ($proc in $procs) {
    $memLines += "MEMORY_PROCESS name=$($proc.ProcessName) pid=$($proc.Id) workingset=$($proc.WorkingSet64) private=$($proc.PrivateMemorySize64)"
    $wsTotal += $proc.WorkingSet64
    $privTotal += $proc.PrivateMemorySize64
}
$memLines += "MEMORY_TREE_WORKINGSET_BYTES=$wsTotal"
$memLines += "MEMORY_TREE_PRIVATE_BYTES=$privTotal"
$memLines += "MEMORY_WEBVIEW2_NOTE=not_spawned_in_ci_no_login_or_playback"
$memLines | Set-Content -Path (Join-Path $Reports 'memory.txt') -Encoding UTF8
$memLines | ForEach-Object { Write-Host $_ }
Wait-Process -Id $p.Id -Timeout 20 -ErrorAction SilentlyContinue
Get-Process -Name 'Kordwin','kordwin-sidecar' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
