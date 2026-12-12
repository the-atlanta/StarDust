# Снимок окна процесса на Windows: window.ps1 -ProcessId 123 -Out shot.png
param([Parameter(Mandatory)][int]$ProcessId, [Parameter(Mandatory)][string]$Out)

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class Win {
    public delegate bool EnumProc(IntPtr hwnd, IntPtr arg);
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc proc, IntPtr arg);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    public static List<IntPtr> Of(uint pid) {
        var found = new List<IntPtr>();
        EnumWindows((h, a) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid && IsWindowVisible(h)) found.Add(h); return true; }, IntPtr.Zero);
        return found;
    }
}
"@

[Win]::SetProcessDPIAware() | Out-Null
$best = $null
foreach ($h in [Win]::Of($ProcessId)) {
    $r = New-Object Win+Rect
    [Win]::GetWindowRect($h, [ref]$r) | Out-Null
    $area = ($r.Right - $r.Left) * ($r.Bottom - $r.Top)
    if (-not $best -or $area -gt $best.Area) { $best = @{ Handle = $h; Area = $area; Rect = $r } }
}
if (-not $best) { Write-Error "no visible window for pid $ProcessId"; exit 1 }

$w = $best.Rect.Right - $best.Rect.Left
$hgt = $best.Rect.Bottom - $best.Rect.Top
$bitmap = New-Object System.Drawing.Bitmap $w, $hgt
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
$hdc = $graphics.GetHdc()
# 2 = PW_RENDERFULLCONTENT: без него DirectX-окна выходят чёрными.
$ok = [Win]::PrintWindow($best.Handle, $hdc, 2)
$graphics.ReleaseHdc($hdc)
$bitmap.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
"captured=$ok size=${w}x${hgt} -> $Out"
