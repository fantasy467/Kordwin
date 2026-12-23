param(
    [Parameter(Mandatory=$true)][string]$AppDir,
    [Parameter(Mandatory=$true)][string]$SidecarExe,
    [Parameter(Mandatory=$true)][string]$OutDir,
    [Parameter(Mandatory=$true)][string]$Reports
)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $OutDir, $Reports | Out-Null
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$appStage = (Get-Content (Join-Path $repoRoot 'APP_STAGE') -Raw).Trim()
if (-not $appStage) { throw "APP_STAGE file missing or empty at $repoRoot" }
Write-Host "PACKAGING_APP_STAGE=$appStage"

Copy-Item -Force $SidecarExe (Join-Path $AppDir 'kordwin-sidecar.exe')
$lic = Join-Path $PSScriptRoot '..\licenses'
if (Test-Path $lic) { Copy-Item -Recurse -Force $lic (Join-Path $AppDir 'licenses') }
$rd = Join-Path $PSScriptRoot '..\README.txt'
if (Test-Path $rd) { Copy-Item -Force $rd (Join-Path $AppDir 'README.txt') }

$exe = Join-Path $AppDir 'Kordwin.exe'
if (-not (Test-Path $exe)) { throw "Kordwin.exe not found in $AppDir" }
if (-not (Test-Path (Join-Path $AppDir 'kordwin-sidecar.exe'))) { throw "kordwin-sidecar.exe missing in $AppDir before packaging" }
if (-not (Test-Path (Join-Path $AppDir 'README.txt'))) { throw "README.txt missing in app-image" }

function Get-DirBytes([string]$path) {
    $sum = 0L
    Get-ChildItem -Path $path -Recurse -File | ForEach-Object { $sum += $_.Length }
    return $sum
}

# File list of app-image (verified to contain sidecar/README/licenses)
Get-ChildItem -Path $AppDir -Recurse -File | ForEach-Object { $_.FullName.Substring($AppDir.Length).TrimStart('\') } |
    Sort-Object | Set-Content -Path (Join-Path $Reports 'app-image-files.txt') -Encoding UTF8
$appList = Get-Content (Join-Path $Reports 'app-image-files.txt') -Raw
if ($appList -notmatch 'kordwin-sidecar\.exe') { throw "app-image-files.txt missing kordwin-sidecar.exe" }
Write-Host "APP_IMAGE_HAS_SIDECAR=True APP_IMAGE_HAS_README=$($appList -match 'README\.txt') APP_IMAGE_HAS_LICENSES=$($appList -match 'licenses')"

# Packaged font subset validation: the Material Symbols subset and its icon
# manifest must be inside the application jar, <= 1.5MB, and the licenses must
# be present in the app-image.
Add-Type -AssemblyName System.IO.Compression.FileSystem
$fontBytes = -1L
$iconsListed = 0
$fixtureMarkers = @('晚风穿过霓虹的街', '晨雾里的车站', '晚风与霓虹', 'kordwin/desktop/RenderData', 'kordwin.desktop.RenderData')
$fixtureHits = @()
$prodJarsChecked = 0
foreach ($jar in Get-ChildItem -Path $AppDir -Recurse -Filter '*.jar' -File) {
    $prodJarsChecked += 1
    $zip = [System.IO.Compression.ZipFile]::OpenRead($jar.FullName)
    try {
        $badEntries = $zip.Entries | Where-Object { $_.FullName -match 'RenderData|RenderPreview|RenderRegistration' }
        if ($badEntries) {
            throw "render-only classes leaked into packaged jar $($jar.Name): $($badEntries.FullName -join ', ')"
        }
        foreach ($entry in $zip.Entries) {
            if ($entry.Length -gt 5000000) { continue }
            $entryReader = New-Object System.IO.StreamReader($entry.Open(), [System.Text.Encoding]::UTF8, $true)
            try { $entryText = $entryReader.ReadToEnd() } finally { $entryReader.Dispose() }
            foreach ($marker in $fixtureMarkers) {
                if ($entryText.Contains($marker)) { $fixtureHits += "$($jar.Name)!$($entry.FullName):$marker" }
            }
        }
        $fontEntry = $zip.Entries | Where-Object { $_.FullName -eq 'fonts/MaterialSymbolsOutlined.ttf' } | Select-Object -First 1
        if ($null -ne $fontEntry) {
            $fontBytes = $fontEntry.Length
            $iconsEntry = $zip.Entries | Where-Object { $_.FullName -eq 'fonts/icons-used.txt' } | Select-Object -First 1
            if ($null -eq $iconsEntry) { throw "fonts/icons-used.txt missing next to subset font in $($jar.Name)" }
            $reader = New-Object System.IO.StreamReader($iconsEntry.Open())
            try { $iconsListed = ($reader.ReadToEnd() -split "`r?`n" | Where-Object { $_.Trim() -ne '' }).Count } finally { $reader.Dispose() }
        }
    } finally {
        $zip.Dispose()
    }
}
if ($fixtureHits.Count -gt 0) { throw "demo fixture lyrics/strings leaked into packaged jars: $($fixtureHits -join '; ')" }
Write-Host "PROD_JAR_RENDER_PURITY=PASS jars=$prodJarsChecked RenderData_absent=True fixture_hits=0"
if ($fontBytes -lt 0) { throw "fonts/MaterialSymbolsOutlined.ttf missing from packaged app jars" }
if ($fontBytes -gt 1500000) { throw "subset font too large: $fontBytes > 1500000" }
if ($iconsListed -lt 60) { throw "icons-used.txt too small/empty: $iconsListed" }
if (-not (Test-Path (Join-Path $AppDir 'licenses\MaterialSymbols-LICENSE.txt'))) { throw "MaterialSymbols license missing in app-image" }
if (-not (Test-Path (Join-Path $AppDir 'licenses\RobotoFlex-OFL.txt'))) { throw "RobotoFlex license missing in app-image" }
if (-not (Test-Path (Join-Path $AppDir 'licenses\MaterialColorUtilities-LICENSE.txt'))) { throw "MaterialColorUtilities license missing in app-image" }
if (-not (Test-Path (Join-Path $AppDir 'runtime\bin\server\classes.jsa'))) { throw "runtime/bin/server/classes.jsa missing in app-image" }
if (Test-Path (Join-Path $AppDir 'runtime\bin\server\classes_nocoops.jsa')) { throw "unused classes_nocoops.jsa still present in app-image" }
Write-Host "FONT_BUNDLED_BYTES=$fontBytes ICONS_LISTED=$iconsListed FONT_VERIFY=PASS"

# Locate installers produced by Gradle packageReleaseMsi/packageReleaseExe
$msi = Get-ChildItem "desktop/build/compose/binaries" -Recurse -Filter '*.msi' -ErrorAction SilentlyContinue | Select-Object -First 1
$instBuilt = Get-ChildItem "desktop/build/compose/binaries" -Recurse -Filter 'Kordwin-0.*.exe' -ErrorAction SilentlyContinue | Select-Object -First 1
if ($null -eq $instBuilt) { throw "jpackage installer EXE not found under desktop/build/compose/binaries" }
$setupOut = Join-Path $OutDir 'kordwin-cmp-r4h-setup.exe'
Copy-Item -Force $instBuilt.FullName $setupOut
$msiOut = $null
if ($msi) {
    $msiOut = Join-Path $OutDir 'kordwin-cmp-r4h.msi'
    Copy-Item -Force $msi.FullName $msiOut
}

# Installer PE header + optional 7z file list inspection
$hdr = ([System.IO.File]::ReadAllBytes($setupOut))[0..1]
$peOk = ($hdr[0] -eq 0x4D -and $hdr[1] -eq 0x5A)
Write-Host "INSTALLER_PE_MZ=$peOk SETUP_BYTES=$((Get-Item $setupOut).Length)"
if (-not $peOk) { throw "setup exe is not a PE (MZ header missing)" }
$sevenExe = $null
if (Test-Path "C:\Program Files\7-Zip\7z.exe") { $sevenExe = "C:\Program Files\7-Zip\7z.exe" }
else {
    $sevenCmd = Get-Command 7z.exe -ErrorAction SilentlyContinue
    if ($sevenCmd) { $sevenExe = $sevenCmd.Source }
}
if ($sevenExe) {
    $listFile = Join-Path $Reports 'installer-contents.txt'
    & $sevenExe l $setupOut | Out-File -FilePath $listFile -Encoding utf8
    $listText = Get-Content $listFile -Raw -ErrorAction SilentlyContinue
    Write-Host "INSTALLER_PE_TYPE_PRESENT=$($listText -match 'Kordwin Installer')"
} else {
    Write-Host "INSTALLER_7Z=unavailable; verified via app-image file list + install-layout smoke"
}
if ($msi) {
    # Administrative MSI extraction is the authoritative check that the
    # packaged Windows installer contains the sidecar + README + licenses.
    $extract = Join-Path $env:TEMP 'kordwin-msi-admin'
    Remove-Item -Recurse -Force $extract -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force $extract | Out-Null
    $msiProc = Start-Process msiexec.exe -ArgumentList @('/a', $msi.FullName, '/qn', "TARGETDIR=$extract") -PassThru -Wait
    $sidecarInMsi = Get-ChildItem $extract -Recurse -Filter 'kordwin-sidecar.exe' -ErrorAction SilentlyContinue | Select-Object -First 1
    $readmeInMsi = Get-ChildItem $extract -Recurse -Filter 'README.txt' -ErrorAction SilentlyContinue | Select-Object -First 1
    $licInMsi = Get-ChildItem $extract -Recurse -Filter 'MaterialSymbols-LICENSE.txt' -ErrorAction SilentlyContinue | Select-Object -First 1
    $robotoLicInMsi = Get-ChildItem $extract -Recurse -Filter 'RobotoFlex-OFL.txt' -ErrorAction SilentlyContinue | Select-Object -First 1
    $mcuLicInMsi = Get-ChildItem $extract -Recurse -Filter 'MaterialColorUtilities-LICENSE.txt' -ErrorAction SilentlyContinue | Select-Object -First 1
    $msiList = Join-Path $Reports 'msi-admin-files.txt'
    if (Test-Path $extract) {
        Get-ChildItem $extract -Recurse -File | ForEach-Object { $_.FullName.Substring($extract.Length).TrimStart('\') } | Sort-Object | Set-Content $msiList -Encoding UTF8
    }
    Write-Host "MSI_ADMIN_EXIT=$($msiProc.ExitCode) MSI_HAS_SIDECAR=$([bool]$sidecarInMsi) MSI_HAS_README=$([bool]$readmeInMsi) MSI_HAS_LICENSE=$([bool]$licInMsi) MSI_HAS_ROBOTO_OFL=$([bool]$robotoLicInMsi) MSI_HAS_MCU_LICENSE=$([bool]$mcuLicInMsi)"
    if (-not $sidecarInMsi) { throw "sidecar missing in MSI administrative install" }
    if (-not $readmeInMsi) { throw "README missing in MSI administrative install" }
    if (-not $licInMsi -or -not $robotoLicInMsi -or -not $mcuLicInMsi) { throw "licenses missing in MSI administrative install" }
    if ($msiProc.ExitCode -ne 0 -and $msiProc.ExitCode -ne 3010) { throw "msiexec /a failed exit=$($msiProc.ExitCode)" }
}

$zip = Join-Path $OutDir 'kordwin-cmp-r4h-win.zip'
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path (Join-Path $AppDir '*') -DestinationPath $zip -CompressionLevel Optimal

$sizeLines = @()
$sizeLines += "APP_IMAGE_BYTES=$(Get-DirBytes $AppDir)"
$sizeLines += "PORTABLE_ZIP_BYTES=$((Get-Item $zip).Length)"
$sizeLines += "SIDECAR_BYTES=$((Get-Item (Join-Path $AppDir 'kordwin-sidecar.exe')).Length)"
$sizeLines += "SETUP_EXE_BYTES=$((Get-Item $setupOut).Length)"
if ($msi) { $sizeLines += "MSI_BYTES=$($msi.Length)" } else { $sizeLines += "MSI_BYTES=MISSING" }
$sizeLines | Set-Content -Path (Join-Path $Reports 'sizes.txt') -Encoding UTF8
$sizeLines | ForEach-Object { Write-Host $_ }
if ((Get-DirBytes $AppDir) -gt 220000000) { throw "app-image exceeds 220MB target: $(Get-DirBytes $AppDir)" }
if ((Get-Item $zip).Length -gt 95000000) { throw "portable zip exceeds 95MB target: $((Get-Item $zip).Length)" }
if ((Get-Item $setupOut).Length -gt 95000000) { throw "setup exe exceeds 95MB target: $((Get-Item $setupOut).Length)" }
Write-Host "SIZE_TARGETS=PASS app_image<=220MB zip<=95MB setup<=95MB"

# Offscreen Compose renders (light/dark x 100/125/150/200% density overrides; NOT OS scaling)
$renderDir = [System.IO.Path]::GetFullPath((Join-Path $Reports 'render'))
Push-Location $repoRoot
try {
    & gradle -p desktop renderOffscreen --no-daemon "--args=--render-dir $renderDir" | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "renderOffscreen failed exit=$LASTEXITCODE" }
} finally {
    Pop-Location
}
$renderFiles = Get-ChildItem $renderDir -Filter *.png -ErrorAction SilentlyContinue
$renderCount = ($renderFiles | Measure-Object).Count
Write-Host "RENDER_COUNT=$renderCount"
if ($renderCount -lt 36) { throw "expected >=36 offscreen renders, got $renderCount" }
$requiredRenders = @(
    'kordwin-main-light-100pct.png', 'kordwin-main-dark-100pct.png',
    'kordwin-main-light-125pct.png', 'kordwin-main-dark-125pct.png',
    'kordwin-main-light-150pct.png', 'kordwin-main-dark-150pct.png',
    'kordwin-main-light-200pct.png', 'kordwin-main-dark-200pct.png',
    'kordwin-theme-light-100pct.png', 'kordwin-theme-dark-100pct.png',
    'kordwin-theme-light-125pct.png', 'kordwin-theme-dark-125pct.png',
    'kordwin-theme-light-150pct.png', 'kordwin-theme-dark-150pct.png',
    'kordwin-theme-light-200pct.png', 'kordwin-theme-dark-200pct.png',
    'kordwin-home-light-100pct.png', 'kordwin-home-dark-100pct.png',
    'kordwin-library-light-100pct.png', 'kordwin-library-dark-100pct.png',
    'kordwin-search-light-100pct.png', 'kordwin-search-dark-100pct.png',
    'kordwin-detail-light-100pct.png', 'kordwin-detail-dark-100pct.png',
    'kordwin-explore-light-100pct.png', 'kordwin-explore-dark-100pct.png',
    'kordwin-nowplaying-light-100pct.png', 'kordwin-nowplaying-dark-100pct.png',
    'kordwin-queue-light-100pct.png', 'kordwin-queue-dark-100pct.png',
    'kordwin-lyrics-light-100pct.png', 'kordwin-lyrics-dark-100pct.png',
    'kordwin-settings-light-100pct.png', 'kordwin-settings-dark-100pct.png',
    'kordwin-error-light-100pct.png', 'kordwin-error-dark-100pct.png'
)
foreach ($name in $requiredRenders) {
    $f = Join-Path $renderDir $name
    if (-not (Test-Path $f)) { throw "missing required render: $name" }
    if ((Get-Item $f).Length -lt 10000) { throw "render too small / blank: $name" }
}
Write-Host "RENDER_CHECK_OK required=$($requiredRenders.Count) total=$renderCount"

function Assert-SmokeLogs([string]$dd, [string]$label, [bool]$expectLegacy) {
    $cmpLog = Join-Path $dd 'logs\cmp-ui.log'
    $klog = Join-Path $dd 'logs\kordwin.log'
    $errLog = Join-Path $dd 'logs\sidecar-stderr.log'
    if (-not (Test-Path $cmpLog)) { throw "[$label] missing cmp-ui.log ($cmpLog)" }
    if (-not (Test-Path $klog)) { throw "[$label] missing kordwin.log ($klog)" }
    $cmpText = Get-Content $cmpLog -Raw
    $kText = Get-Content $klog -Raw
    $errText = if (Test-Path $errLog) { Get-Content $errLog -Raw } else { "" }
    $helloOk = $cmpText -match 'hello ok'
    $started = $kText -match 'kordwin-sidecar starting'
    $stagePattern = [regex]::Escape($appStage)
    $stage = $kText -match "stage=$stagePattern"
    $cmpStage = $cmpText -match "stage=$stagePattern"
    $panic = $errText -match '(?i)panic|thread .* panicked'
    $lockLine = $kText -match 'old_egui_lock_present=true \(ignored for cmp sidecar\)'
    $lockFalse = $kText -match 'old_egui_lock_present=false \(ignored for cmp sidecar\)'
    $sensitive = $cmpText -match '(?i)cookie:|sapisid|password=|socks5://|https?://'
    Write-Host "SMOKE_${label}_HELLO=$helloOk SIDECAR_STARTED=$started STAGE=$stage CMP_STAGE=$cmpStage EXPECTED_STAGE=$appStage PANIC=$panic OLD_LOCK_TRUE=$lockLine OLD_LOCK_FALSE=$lockFalse SENSITIVE_IN_CMP_LOG=$sensitive"
    if (-not $helloOk) { throw "[$label] cmp-ui.log missing 'hello ok'" }
    if (-not $started) { throw "[$label] kordwin.log missing 'kordwin-sidecar starting'" }
    if (-not $stage) { throw "[$label] kordwin.log stage=$appStage missing" }
    if (-not $cmpStage) { throw "[$label] cmp-ui.log stage=$appStage missing" }
    if ($panic) { throw "[$label] sidecar-stderr.log contains panic" }
    if ($expectLegacy -and -not $lockLine) { throw "[$label] expected old_egui_lock_present=true" }
    if ($sensitive) { throw "[$label] cmp-ui.log contains sensitive-looking text" }
}

# Smoke scenario 1: fresh temp data_dir
$ddFresh = Join-Path $env:TEMP 'kordwin-smoke-fresh'
Remove-Item -Recurse -Force $ddFresh -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $ddFresh | Out-Null
$p = Start-Process -FilePath $exe -ArgumentList @('--smoke', '--data-dir', $ddFresh) -PassThru
Wait-Process -Id $p.Id -Timeout 40 -ErrorAction SilentlyContinue
if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force; throw "fresh smoke did not exit" }
if ($p.ExitCode -ne 0) { throw "fresh smoke exit code $($p.ExitCode)" }
Assert-SmokeLogs $ddFresh 'FRESH' $false

# Smoke scenario 2: legacy egui instance.lock held by another process (python msvcrt lock)
$ddLegacy = Join-Path $env:TEMP 'kordwin-smoke-legacy'
Remove-Item -Recurse -Force $ddLegacy -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $ddLegacy | Out-Null
$lockFile = Join-Path $ddLegacy 'instance.lock'
New-Item -ItemType File -Force -Path $lockFile | Out-Null
$py = (Get-Command python -ErrorAction SilentlyContinue).Source
if (-not $py) { throw "python not found on runner; cannot hold legacy lock" }
$lockScript = Join-Path $env:TEMP 'kordwin-hold-legacy-lock.py'
@"
import msvcrt, sys, time
f = open(sys.argv[1], 'a+b')
f.seek(0)
msvcrt.locking(f.fileno(), msvcrt.LK_NBLCK, 1)
print('LOCKED', flush=True)
time.sleep(45)
"@ | Set-Content -Path $lockScript -Encoding ASCII
$lockProc = Start-Process -FilePath $py -ArgumentList @($lockScript, $lockFile) -PassThru -WindowStyle Hidden
Start-Sleep -Milliseconds 1200
if ($lockProc.HasExited) { throw "legacy lock holder exited early code=$($lockProc.ExitCode)" }
$p2 = Start-Process -FilePath $exe -ArgumentList @('--smoke', '--data-dir', $ddLegacy) -PassThru
Wait-Process -Id $p2.Id -Timeout 40 -ErrorAction SilentlyContinue
if (-not $p2.HasExited) { Stop-Process -Id $p2.Id -Force; Stop-Process -Id $lockProc.Id -Force -ErrorAction SilentlyContinue; throw "legacy-lock smoke did not exit" }
Stop-Process -Id $lockProc.Id -Force -ErrorAction SilentlyContinue
if ($p2.ExitCode -ne 0) { throw "legacy-lock smoke exit code $($p2.ExitCode)" }
Assert-SmokeLogs $ddLegacy 'LEGACY_LOCK' $true

# Smoke scenario 3: app-image copied into a path with spaces (install layout)
$spaceRoot = Join-Path $env:TEMP 'Kordwin Install Space Test'
Remove-Item -Recurse -Force $spaceRoot -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $spaceRoot | Out-Null
Copy-Item -Path (Join-Path $AppDir '*') -Destination $spaceRoot -Recurse -Force
$spaceExe = Join-Path $spaceRoot 'Kordwin.exe'
$ddSpace = Join-Path $env:TEMP 'kordwin-smoke-space'
Remove-Item -Recurse -Force $ddSpace -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $ddSpace | Out-Null
Push-Location $env:TEMP
$p3 = Start-Process -FilePath $spaceExe -ArgumentList @('--smoke', '--data-dir', $ddSpace) -PassThru
Wait-Process -Id $p3.Id -Timeout 40 -ErrorAction SilentlyContinue
Pop-Location
if (-not $p3.HasExited) { Stop-Process -Id $p3.Id -Force; throw "space-path smoke did not exit" }
if ($p3.ExitCode -ne 0) { throw "space-path smoke exit code $($p3.ExitCode)" }
Assert-SmokeLogs $ddSpace 'SPACE_PATH' $false
$spaceCmp = Get-Content (Join-Path $ddSpace 'logs\cmp-ui.log') -Raw
Write-Host "SPACE_PATH_SIDECAR_LOGGED=$($spaceCmp -match 'Kordwin Install Space Test')"

# Smoke scenario 4: file-backed prefs (dark theme + restored window + saved)
$ddPrefs = Join-Path $env:TEMP 'kordwin-smoke-prefs'
Remove-Item -Recurse -Force $ddPrefs -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $ddPrefs | Out-Null
$prefsFile = Join-Path $ddPrefs 'cmp-ui-prefs.properties'
@('themeMode=dark', 'window=100,120,1100,720', 'maximized=false') | Set-Content -Path $prefsFile -Encoding ASCII
$p4 = Start-Process -FilePath $exe -ArgumentList @('--smoke', '--data-dir', $ddPrefs) -PassThru
Wait-Process -Id $p4.Id -Timeout 40 -ErrorAction SilentlyContinue
if (-not $p4.HasExited) { Stop-Process -Id $p4.Id -Force; throw "prefs smoke did not exit" }
if ($p4.ExitCode -ne 0) { throw "prefs smoke exit code $($p4.ExitCode)" }
Assert-SmokeLogs $ddPrefs 'PREFS' $false
$prefsLogText = Get-Content (Join-Path $ddPrefs 'logs\cmp-ui.log') -Raw
$prefsLoaded = $prefsLogText -match 'prefs loaded themeMode=dark'
$prefsSaved = $prefsLogText -match 'prefs saved'
$themeApplied = $prefsLogText -match 'theme applied dark=true'
$prefsInside = (Test-Path (Join-Path $ddPrefs 'cmp-ui-prefs.properties')) -and ([System.IO.Path]::GetFullPath((Join-Path $ddPrefs 'cmp-ui-prefs.properties'))).StartsWith([System.IO.Path]::GetFullPath($ddPrefs))
if (-not $prefsLoaded) { throw "prefs smoke missing 'prefs loaded themeMode=dark'" }
if (-not $prefsSaved) { throw "prefs smoke missing 'prefs saved'" }
if (-not $themeApplied) { throw "prefs smoke missing 'theme applied dark=true'" }
if (-not $prefsInside) { throw "prefs file not inside requested data_dir" }
Write-Host "PREFS_SMOKE_OK loaded=$prefsLoaded saved=$prefsSaved theme_dark=$themeApplied file_in_data_dir=True"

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
    try { Assert-SmokeLogs $dd "COLD_$i" $false } catch { Write-Host "COLD_${i}_LOGCHECK_FAILED=$($_.Exception.Message)"; throw }
    Start-Sleep -Milliseconds 300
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

# Bridge child dispatch: while kordwin-cmp.lock is held, the sidecar exe must
# route --bridge-window args into bridge_process (not boot sidecar/lock/fail).
$ddBridge = Join-Path $env:TEMP 'kordwin-bridge-dispatch'
Remove-Item -Recurse -Force $ddBridge -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $ddBridge | Out-Null
$bridgeLockFile = Join-Path $ddBridge 'kordwin-cmp.lock'
New-Item -ItemType File -Force -Path $bridgeLockFile | Out-Null
$bridgeLockProc = Start-Process -FilePath $py -ArgumentList @($lockScript, $bridgeLockFile) -PassThru -WindowStyle Hidden
Start-Sleep -Milliseconds 1200
if ($bridgeLockProc.HasExited) { throw "bridge lock holder exited early code=$($bridgeLockProc.ExitCode)" }
$sidecarExe = Join-Path $AppDir 'kordwin-sidecar.exe'
if (-not (Test-Path $sidecarExe)) { throw "sidecar exe missing for bridge dispatch check: $sidecarExe" }
$bridgeErr = Join-Path $ddBridge 'bridge-stderr.txt'
$bridgeOut = Join-Path $ddBridge 'bridge-stdout.txt'
$bridgeProfile = Join-Path $ddBridge 'webview2'
$bridgeProc = Start-Process -FilePath $sidecarExe -ArgumentList @('--bridge-window', '--bridge-url', 'https://music.youtube.com/watch?v=test', '--bridge-relay', '127.0.0.1:9', '--bridge-profile', $bridgeProfile) -PassThru -WindowStyle Hidden -RedirectStandardError $bridgeErr -RedirectStandardOutput $bridgeOut
Start-Sleep -Milliseconds 2500
$bridgeExitedEarly = $bridgeProc.HasExited
if (-not $bridgeProc.HasExited) {
    & taskkill /PID $bridgeProc.Id /T /F 2>$null | Out-Null
    Start-Sleep -Milliseconds 300
    if (-not $bridgeProc.HasExited) { Stop-Process -Id $bridgeProc.Id -Force -ErrorAction SilentlyContinue }
}
Stop-Process -Id $bridgeLockProc.Id -Force -ErrorAction SilentlyContinue
$bridgeErrText = if (Test-Path $bridgeErr) { [string](Get-Content $bridgeErr -Raw) } else { "" }
$bridgeKlog = Join-Path $ddBridge 'logs\kordwin.log'
$bridgeKlogText = if (Test-Path $bridgeKlog) { [string](Get-Content $bridgeKlog -Raw) } else { "" }
if ($bridgeErrText -match 'another Kordwin CMP instance is already running' -or $bridgeKlogText -match 'another Kordwin instance is already running') {
    throw "BRIDGE_CHILD_DISPATCH_FAIL: bridge child hit sidecar lock: $bridgeErrText $bridgeKlogText"
}
$bridgeHasLog = Test-Path (Join-Path $ddBridge 'logs\bridge.log')
Write-Host "BRIDGE_CHILD_DISPATCH_OK=True exited_early=$bridgeExitedEarly bridge_log=$bridgeHasLog stderr_len=$($bridgeErrText.Length)"
