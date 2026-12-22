param(
    [Parameter(Mandatory = $true)][string]$OnExe,
    [Parameter(Mandatory = $true)][string]$OffExe,
    [Parameter(Mandatory = $true)][string]$OutDir
)

$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$log = Join-Path $OutDir "measurements.txt"
if (Test-Path $log) { Remove-Item $log -Force }
function Write-Log([string]$line) {
    Write-Host $line
    Add-Content -Path $log -Value $line -Encoding UTF8
}

Write-Log "HOST=$([Environment]::OSVersion.VersionString) USER=$env:USERNAME"
try {
    Add-Type -AssemblyName System.Windows.Forms
    $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    Write-Log "SCREEN_BOUNDS=$($screen.Width)x$($screen.Height)"
} catch { Write-Log "SCREEN_BOUNDS_ERROR=$($_.Exception.Message)" }
try {
    $applied = (Get-ItemProperty -Path "HKCU:\Control Panel\Desktop\WindowMetrics" -Name "AppliedDPI" -ErrorAction SilentlyContinue).AppliedDPI
    Write-Log "OS_APPLIED_DPI=$applied"
} catch { Write-Log "OS_APPLIED_DPI=unknown" }

function Measure-ColdStart([string]$exe, [string]$label, [int]$runs = 3) {
    $vals = @()
    for ($i = 1; $i -le $runs; $i++) {
        $ff = Join-Path $env:TEMP "kordwin_ff_${label}_${i}.txt"
        if (Test-Path $ff) { Remove-Item $ff -Force }
        $t0 = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        $p = Start-Process -FilePath $exe -ArgumentList @("--page", "main", "--theme", "light", "--load-covers=6", "--smoke", "--first-frame-out=$ff") -PassThru
        $deadline = (Get-Date).AddSeconds(45)
        while (-not (Test-Path $ff) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 15 }
        if (-not (Test-Path $ff)) {
            Write-Log "COLD_START label=$label run=$i result=TIMEOUT"
            $vals += -1
            try { if (-not $p.HasExited) { $p.Kill() } } catch { }
            continue
        }
        Start-Sleep -Milliseconds 40
        $txt = Get-Content $ff -Raw
        $epoch = [long]([regex]::Match($txt, 'epoch_ms=(\d+)').Groups[1].Value)
        $jvm = [long]([regex]::Match($txt, 'jvm_start_ms=(\d+)').Groups[1].Value)
        $cold = $epoch - $t0
        $vals += $cold
        Write-Log "COLD_START label=$label run=$i cold_start_ms=$cold jvm_start_to_first_frame_ms=$($epoch - $jvm)"
        try { if (-not $p.HasExited) { $p.WaitForExit(5000) | Out-Null } } catch { }
        try { if (-not $p.HasExited) { $p.Kill() } } catch { }
        Start-Sleep -Milliseconds 300
    }
    $ok = $vals | Where-Object { $_ -ge 0 }
    if ($ok.Count -gt 0) {
        $sorted = $ok | Sort-Object
        $median = if ($sorted.Count % 2 -eq 1) { $sorted[[int]($sorted.Count / 2)] } else { [math]::Round(($sorted[$sorted.Count / 2 - 1] + $sorted[$sorted.Count / 2]) / 2, 1) }
        Write-Log "COLD_START_SUMMARY label=$label runs=$($ok -join ',') median_ms=$median min_ms=$($sorted[0]) max_ms=$($sorted[-1])"
    }
}

function Measure-Memory([string]$exe, [string]$label, [int]$covers, [int]$waitMs) {
    $args = @("--page", "main", "--theme", "light", "--load-covers=$covers", "--hold-seconds=45")
    $p = Start-Process -FilePath $exe -ArgumentList $args -PassThru
    Start-Sleep -Milliseconds $waitMs
    try {
        $proc = Get-Process -Id $p.Id -ErrorAction Stop
        $ws = [long]$proc.WorkingSet64
        $priv = [long]$proc.PrivateMemorySize64
        $wsMB = [math]::Round($ws / 1MB, 2)
        $privMB = [math]::Round($priv / 1MB, 2)
        Write-Log "MEMORY label=$label covers=$covers wait_ms=$waitMs working_set_bytes=$ws working_set_mb=$wsMB private_bytes=$priv private_mb=$privMB"
    } catch {
        Write-Log "MEMORY label=$label ERROR=$($_.Exception.Message)"
    } finally {
        try { if (-not $p.HasExited) { $p.Kill() } } catch { }
    }
}

Measure-ColdStart $OffExe "aot_off" 3
Measure-ColdStart $OnExe "aot_on" 3
Measure-Memory $OnExe "idle" 0 6500
Measure-Memory $OnExe "after_20_covers" 20 10000
Write-Log "MEASUREMENTS_DONE"
