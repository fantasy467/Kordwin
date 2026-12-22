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
$wd = (Get-Location).Path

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
        $diag = Join-Path $OutDir "diag-coldstart-${label}-${i}.txt"
        if (Test-Path $ff) { Remove-Item $ff -Force }
        if (Test-Path $diag) { Remove-Item $diag -Force }
        $t0 = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        & $exe --page main --theme light --load-covers=0 --smoke "--first-frame-out=$ff" "--diag-out=$diag" | Out-Null
        $deadline = (Get-Date).AddSeconds(12)
        while (-not (Test-Path $ff) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 40 }
        $t1 = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        if (-not (Test-Path $ff)) {
            Write-Log "COLD_START label=$label run=$i result=TIMEOUT wall_ms=$($t1 - $t0)"
            if (Test-Path $diag) {
                $d = (Get-Content $diag -Raw) -replace "`r?`n", " | "
                Write-Log "COLD_START_DIAG label=$label run=$i $d"
            }
            $vals += -1
            continue
        }
        $txt = Get-Content $ff -Raw
        $epoch = [long]([regex]::Match($txt, 'epoch_ms=(\d+)').Groups[1].Value)
        $procStart = [long]([regex]::Match($txt, 'process_start_ms=(\d+)').Groups[1].Value)
        $jvmStart = [long]([regex]::Match($txt, 'jvm_start_ms=(\d+)').Groups[1].Value)
        $coldInternal = $epoch - $procStart
        $coldExternal = $epoch - $t0
        $vals += $coldInternal
        Write-Log "COLD_START label=$label run=$i cold_process_to_first_frame_ms=$coldInternal launch_to_first_frame_ms=$coldExternal jvm_start_to_first_frame_ms=$($epoch - $jvmStart) wall_ms=$($t1 - $t0)"
    }
    $ok = @($vals | Where-Object { $_ -ge 0 })
    if ($ok.Count -gt 0) {
        $sorted = $ok | Sort-Object
        $median = if ($sorted.Count % 2 -eq 1) { $sorted[[int]($sorted.Count / 2)] } else { [math]::Round(($sorted[$sorted.Count / 2 - 1] + $sorted[$sorted.Count / 2]) / 2, 1) }
        Write-Log "COLD_START_SUMMARY label=$label runs=$($ok -join ',') median_ms=$median min_ms=$($sorted[0]) max_ms=$($sorted[-1])"
    }
}

function Stop-SpikeProcesses() {
    Get-Process -Name "KordwinCmpSpike" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 400
}

function Measure-Memory([string]$exe, [string]$label, [int]$covers, [int]$waitMs) {
    Stop-SpikeProcesses
    $argList = @("--page", "main", "--theme", "light", "--load-covers=$covers", "--hold-seconds=45")
    $job = Start-Job -ScriptBlock {
        param($exePath, $appArgs, $workDir)
        Set-Location $workDir
        & $exePath @appArgs
    } -ArgumentList $exe, $argList, $wd
    Start-Sleep -Milliseconds $waitMs
    $procs = @(Get-Process -Name "KordwinCmpSpike" -ErrorAction SilentlyContinue)
    $ws = [long]0
    $priv = [long]0
    $pids = @()
    foreach ($gp in $procs) {
        $pids += $gp.Id
        $ws += [long]$gp.WorkingSet64
        $priv += [long]$gp.PrivateMemorySize64
    }
    $wsMB = [math]::Round($ws / 1MB, 2)
    $privMB = [math]::Round($priv / 1MB, 2)
    Write-Log "MEMORY label=$label covers=$covers wait_ms=$waitMs process_count=$($procs.Count) pids=$($pids -join ',') working_set_bytes=$ws working_set_mb=$wsMB private_bytes=$priv private_mb=$privMB"
    if ($procs.Count -eq 0) {
        $names = (Get-Process | Where-Object { $_.ProcessName -like "*Kordwin*" -or $_.ProcessName -like "*java*" } | Select-Object -ExpandProperty ProcessName) -join ","
        Write-Log "MEMORY_DEBUG label=$label matching_processes=$names job_state=$($job.State)"
    }
    Stop-Job $job -ErrorAction SilentlyContinue
    Remove-Job $job -Force -ErrorAction SilentlyContinue
    Stop-SpikeProcesses
    Start-Sleep -Milliseconds 300
}

Measure-ColdStart $OffExe "aot_off" 3
Measure-ColdStart $OnExe "aot_on" 3
Measure-Memory $OnExe "idle" 0 7000
Measure-Memory $OnExe "after_20_covers" 20 11000
Write-Log "MEASUREMENTS_DONE"
