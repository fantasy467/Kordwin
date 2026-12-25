# Shared Windows PowerShell helpers for P8-N1b spike measurements.
# Dot-source from workflow steps: . .\spike\scripts\win-ui-harness.ps1

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms

if (-not ('WinShot' -as [type])) {
    Add-Type @"
using System;
using System.Runtime.InteropServices;
public class WinShot {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hWnd, IntPtr hdcBlt, uint nFlags);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint uFlags);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr GetConsoleWindow();
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc cb, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hWnd, uint msg, IntPtr wParam, IntPtr lParam);
    public static IntPtr FindWindowByPid(int pid) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, l) => {
            uint p; GetWindowThreadProcessId(h, out p);
            if (p == (uint)pid && IsWindowVisible(h)) { found = h; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
}
"@
}

if (-not ('WinRun' -as [type])) {
    Add-Type @"
using System;
using System.Diagnostics;
using System.IO;
public class WinRun {
    public static int Run(string file, string args, string outPath, string errPath, int timeoutMs, out bool timedOut) {
        var psi = new ProcessStartInfo(file, args) {
            UseShellExecute = false,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            CreateNoWindow = true
        };
        using (var p = Process.Start(psi)) {
            var outTask = p.StandardOutput.ReadToEndAsync();
            var errTask = p.StandardError.ReadToEndAsync();
            timedOut = !p.WaitForExit(timeoutMs);
            if (timedOut) { try { p.Kill(); } catch {} }
            p.WaitForExit();
            File.WriteAllText(outPath, outTask.Result);
            File.WriteAllText(errPath, errTask.Result);
            return timedOut ? -999 : p.ExitCode;
        }
    }
}
"@
}

function Run-Captured {
    param(
        [Parameter(Mandatory=$true)][string]$Exe,
        [Parameter(Mandatory=$true)][string]$ArgumentLine,
        [Parameter(Mandatory=$true)][string]$OutPath,
        [Parameter(Mandatory=$true)][string]$ErrPath,
        [int]$TimeoutMs = 90000
    )
    $timedOut = $false
    $code = [WinRun]::Run($Exe, $ArgumentLine, $OutPath, $ErrPath, $TimeoutMs, [ref]$timedOut)
    if ($timedOut) { $exitCode = "timeout" } else { $exitCode = $code }
    "EXITCODE=$exitCode TIMEOUT=$timedOut" | Out-File -Append -Encoding utf8 $OutPath
    Write-Host "----- $OutPath -----"
    if (Test-Path $OutPath) { Get-Content $OutPath -ErrorAction SilentlyContinue | ForEach-Object { Write-Host $_ } }
    Write-Host "----- $ErrPath -----"
    if (Test-Path $ErrPath) { Get-Content $ErrPath -ErrorAction SilentlyContinue | ForEach-Object { Write-Host $_ } }
    return $exitCode
}

function Run-CargoBuild {
    param(
        [Parameter(Mandatory=$true)][string]$ManifestPath,
        [Parameter(Mandatory=$true)][string]$OutDir,
        [Parameter(Mandatory=$true)][string]$Tag,
        [int]$TimeoutMs = 5400000
    )
    $cargo = (Get-Command cargo).Source
    $outLog = Join-Path $OutDir "$Tag-build.out.log"
    $errLog = Join-Path $OutDir "$Tag-build.err.log"
    $timedOut = $false
    $argLine = "build --release --manifest-path `"$ManifestPath`""
    $code = [WinRun]::Run($cargo, $argLine, $outLog, $errLog, $TimeoutMs, [ref]$timedOut)
    if ($timedOut) {
        "BUILD_EXIT=timeout" | Out-File -Append -Encoding utf8 $outLog
        Write-Host "BUILD_TIMEOUT $Tag"
        return "timeout"
    }
    "BUILD_EXIT=$code TIMEOUT=$timedOut" | Out-File -Append -Encoding utf8 $outLog
    Write-Host "BUILD_EXIT=$code $Tag"
    if ($code -ne 0) {
        Write-Host "----- build stderr (tail) -----"
        if (Test-Path $errLog) { Get-Content $errLog -Tail 120 -ErrorAction SilentlyContinue | ForEach-Object { Write-Host $_ } }
        Write-Host "----- build stdout (tail) -----"
        if (Test-Path $outLog) { Get-Content $outLog -Tail 80 -ErrorAction SilentlyContinue | ForEach-Object { Write-Host $_ } }
    }
    return $code
}

function Get-ImageMetrics {
    param([Parameter(Mandatory=$true)][string]$Path)
    $bmp = [System.Drawing.Bitmap]::FromFile($Path)
    try {
        $w = $bmp.Width; $h = $bmp.Height
        $stepX = [Math]::Max(1, [int]($w / 32))
        $stepY = [Math]::Max(1, [int]($h / 20))
        $sum = 0.0; $n = 0; $nonblack = 0
        $colors = New-Object 'System.Collections.Generic.HashSet[int]'
        for ($y = 0; $y -lt $h; $y += $stepY) {
            for ($x = 0; $x -lt $w; $x += $stepX) {
                $c = $bmp.GetPixel($x, $y)
                $l = 0.2126 * $c.R + 0.7152 * $c.G + 0.0722 * $c.B
                $sum += $l; $n++
                if ($l -gt 8) { $nonblack++ }
                [void]$colors.Add(($c.R -shl 16) -bor ($c.G -shl 8) -bor $c.B)
            }
        }
        $mean = if ($n -gt 0) { $sum / $n } else { 0.0 }
        $pct = if ($n -gt 0) { 100.0 * $nonblack / $n } else { 0.0 }
        return [PSCustomObject]@{ Width = $w; Height = $h; Mean = [Math]::Round($mean, 1); NonBlackPct = [Math]::Round($pct, 1); Distinct = $colors.Count }
    } finally {
        $bmp.Dispose()
    }
}

function Measure-ColdStart {
    param(
        [Parameter(Mandatory=$true)][string]$Exe,
        [string]$ArgumentLine = "--dark --page 2",
        [Parameter(Mandatory=$true)][string]$LogPath,
        [int]$Runs = 3,
        [int]$PerRunTimeoutMs = 15000
    )
    $lines = @()
    $times = @()
    for ($i = 1; $i -le $Runs; $i++) {
        $p = Start-Process -FilePath $Exe -ArgumentList $ArgumentLine -PassThru
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        $handle = [IntPtr]::Zero
        while (-not $p.HasExited -and $sw.ElapsedMilliseconds -lt $PerRunTimeoutMs) {
            $p.Refresh()
            if ($p.MainWindowHandle -ne [IntPtr]::Zero -and [WinShot]::IsWindowVisible($p.MainWindowHandle)) { $handle = $p.MainWindowHandle; break }
            Start-Sleep -Milliseconds 10
        }
        $ms = $sw.ElapsedMilliseconds
        $exited = $p.HasExited
        $exitCode = if ($exited) { $p.ExitCode } else { "running" }
        if (-not $exited) { try { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } catch {} }
        if ($handle -ne [IntPtr]::Zero -and -not $exited) {
            $times += $ms
            $lines += "cold_start run=$i window_visible=true elapsed_ms=$ms"
        } else {
            $lines += "cold_start run=$i window_visible=false exited=$exited exit=$exitCode elapsed_ms=$ms"
        }
        Start-Sleep -Milliseconds 600
    }
    if ($times.Count -gt 0) {
        $sorted = $times | Sort-Object
        $median = $sorted[[int][Math]::Floor($sorted.Count / 2)]
        $lines += "cold_start_summary method=process_create_to_MainWindowHandle visible_runs=$($times.Count) median_ms=$median all_ms=$($times -join ',')"
    } else {
        $lines += "cold_start_summary method=process_create_to_MainWindowHandle visible_runs=0 median_ms=BLOCKED"
    }
    $lines | Tee-Object -FilePath $LogPath
}

function Save-WindowScreenshot {
    param([Parameter(Mandatory=$true)][IntPtr]$Handle,[Parameter(Mandatory=$true)][string]$Path)
    if ($Handle -eq [IntPtr]::Zero) { return $null }
    $rect = New-Object -TypeName "WinShot+RECT"
    [WinShot]::GetWindowRect($Handle, [ref]$rect) | Out-Null
    $w = $rect.Right - $rect.Left; $ht = $rect.Bottom - $rect.Top
    if ($w -lt 10 -or $ht -lt 10) { return $null }
    $bmp = New-Object System.Drawing.Bitmap $w, $ht
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $hdc = $g.GetHdc()
    $ok = [WinShot]::PrintWindow($Handle, $hdc, 2)
    $g.ReleaseHdc($hdc); $g.Dispose()
    $bmp.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
    $m = Get-ImageMetrics $Path
    return [PSCustomObject]@{ Ok=$ok; Width=$m.Width; Height=$m.Height; Mean=$m.Mean; NonBlackPct=$m.NonBlackPct; Distinct=$m.Distinct }
}

function Save-ScreenWindowScreenshot {
    param([Parameter(Mandatory=$true)][IntPtr]$Handle,[Parameter(Mandatory=$true)][string]$Path)
    if ($Handle -eq [IntPtr]::Zero) { return $null }
    $rect = New-Object -TypeName "WinShot+RECT"
    [WinShot]::GetWindowRect($Handle, [ref]$rect) | Out-Null
    $w = $rect.Right - $rect.Left; $ht = $rect.Bottom - $rect.Top
    if ($w -lt 10 -or $ht -lt 10) { return $null }
    $bmp = New-Object System.Drawing.Bitmap $w, $ht
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($rect.Left, $rect.Top, 0, 0, (New-Object System.Drawing.Size $w, $ht))
    $g.Dispose()
    $bmp.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
    $m = Get-ImageMetrics $Path
    return [PSCustomObject]@{ Ok=$true; Width=$m.Width; Height=$m.Height; Mean=$m.Mean; NonBlackPct=$m.NonBlackPct; Distinct=$m.Distinct }
}

function Capture-AppScreenshot {
    param(
        [Parameter(Mandatory=$true)][string]$Exe,
        [Parameter(Mandatory=$true)][string]$ArgumentLine,
        [Parameter(Mandatory=$true)][string]$OutPath,
        [int]$WaitWindowMs = 15000,
        [int]$SettleMs = 2500,
        [switch]$SkipResize
    )
    $outDir = [System.IO.Path]::GetDirectoryName($OutPath)
    $outStem = [System.IO.Path]::GetFileNameWithoutExtension($OutPath)
    $base = Join-Path $outDir $outStem
    $screenPath = "${base}-screen.png"
    $pwPath = "${base}-printwindow.png"
    $logPath = "${base}-capture.log"
    $lines = @()
    try { $console = [WinShot]::GetConsoleWindow(); if ($console -ne [IntPtr]::Zero) { [WinShot]::ShowWindow($console, 0) | Out-Null } } catch {}
    $p = Start-Process -FilePath $Exe -ArgumentList $ArgumentLine -PassThru
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $h = [IntPtr]::Zero
    while (-not $p.HasExited -and $sw.ElapsedMilliseconds -lt $WaitWindowMs) {
        $p.Refresh()
        if ($p.MainWindowHandle -ne [IntPtr]::Zero) { $h = $p.MainWindowHandle; break }
        Start-Sleep -Milliseconds 25
    }
    if ($p.HasExited) {
        $lines += "CAPTURE_FAIL app_exited_early exit=$($p.ExitCode)"
        $lines | Tee-Object -FilePath $logPath
        return
    }
    if ($h -eq [IntPtr]::Zero) {
        $lines += "CAPTURE_FAIL no_main_window_after_ms=$WaitWindowMs"
        try { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } catch {}
        $lines | Tee-Object -FilePath $logPath
        return
    }
    $lines += "CAPTURE_WINDOW found_ms=$($sw.ElapsedMilliseconds) handle=$h visible=$([WinShot]::IsWindowVisible($h))"
    Start-Sleep -Milliseconds 1200
    if (-not $SkipResize) {
        [WinShot]::ShowWindow($h, 5) | Out-Null
        [WinShot]::SetWindowPos($h, [IntPtr]::Zero, 0, 0, 1280, 800, 0x0040) | Out-Null
        [WinShot]::SetForegroundWindow($h) | Out-Null
    }
    Start-Sleep -Milliseconds $SettleMs
    $rect = New-Object -TypeName "WinShot+RECT"
    [WinShot]::GetWindowRect($h, [ref]$rect) | Out-Null
    $w = $rect.Right - $rect.Left
    $ht = $rect.Bottom - $rect.Top
    $lines += "WINDOW_RECT left=$($rect.Left) top=$($rect.Top) width=$w height=$ht"

    $pwMetrics = $null
    try {
        $bmp = New-Object System.Drawing.Bitmap $w, $ht
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        $hdc = $g.GetHdc()
        $ok = [WinShot]::PrintWindow($h, $hdc, 2)
        $g.ReleaseHdc($hdc)
        $g.Dispose()
        $bmp.Save($pwPath, [System.Drawing.Imaging.ImageFormat]::Png)
        $bmp.Dispose()
        if (Test-Path $pwPath) {
            $pwMetrics = Get-ImageMetrics $pwPath
            $lines += "PRINTWINDOW ok=$ok size=$($pwMetrics.Width)x$($pwMetrics.Height) mean_luma=$($pwMetrics.Mean) nonblack_pct=$($pwMetrics.NonBlackPct) distinct=$($pwMetrics.Distinct)"
        }
    } catch {
        $lines += "PRINTWINDOW_ERROR $($_.Exception.Message)"
    }

    $screenMetrics = $null
    try {
        $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
        $bmp2 = New-Object System.Drawing.Bitmap $b.Width, $b.Height
        $g2 = [System.Drawing.Graphics]::FromImage($bmp2)
        $g2.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
        $bmp2.Save($screenPath, [System.Drawing.Imaging.ImageFormat]::Png)
        $g2.Dispose()
        $bmp2.Dispose()
        if (Test-Path $screenPath) {
            $screenMetrics = Get-ImageMetrics $screenPath
            $lines += "SCREENCOPY bounds=$($b.Width)x$($b.Height) mean_luma=$($screenMetrics.Mean) nonblack_pct=$($screenMetrics.NonBlackPct) distinct=$($screenMetrics.Distinct)"
        }
    } catch {
        $lines += "SCREENCOPY_ERROR $($_.Exception.Message)"
    }

    $chosen = "none"
    if ($pwMetrics -and $pwMetrics.NonBlackPct -ge 1.0 -and $pwMetrics.Width -ge 1000) {
        Copy-Item $pwPath $OutPath -Force; $chosen = "printwindow"
    } elseif ($screenMetrics -and $screenMetrics.Width -ge 1280 -and $screenMetrics.NonBlackPct -ge 1.0) {
        Copy-Item $screenPath $OutPath -Force; $chosen = "screen_1280"
    } elseif ($pwMetrics -and $pwMetrics.NonBlackPct -ge 1.0) {
        Copy-Item $pwPath $OutPath -Force; $chosen = "printwindow_partial"
    } elseif ($screenMetrics -and $screenMetrics.NonBlackPct -ge 1.0) {
        Copy-Item $screenPath $OutPath -Force; $chosen = "screen_partial"
    } elseif (Test-Path $screenPath) {
        Copy-Item $screenPath $OutPath -Force; $chosen = "screen_black"
    } elseif (Test-Path $pwPath) {
        Copy-Item $pwPath $OutPath -Force; $chosen = "printwindow_black"
    }
    $lines += "CHOSEN=$chosen out=$OutPath"
    try { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } catch {}
    $lines | Tee-Object -FilePath $logPath
}

function Get-HelperExitCode {
    param($Proc, [string]$OutPath, [string]$ErrPath = "")
    $code = $null
    try { $code = $Proc.ExitCode } catch {}
    if ($null -eq $code) {
        $txt = (Get-Content $OutPath -Raw -ErrorAction SilentlyContinue) + "`n" + (Get-Content $ErrPath -Raw -ErrorAction SilentlyContinue)
        if ($txt -match "LOGIN_HELPER_DONE .*code=(\d+)") { return [int]$Matches[1] }
    }
    if ($null -eq $code) { return -999 }
    return [int]$code
}
