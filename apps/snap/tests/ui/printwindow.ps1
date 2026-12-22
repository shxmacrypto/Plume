param([long]$Hwnd, [string]$Out)
# The picture of one window, given by the window itself (PrintWindow): never the screen, never the focus.
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class SnapPW {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int hh, uint flags);
  [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
}
"@
[SnapPW]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null
$h = [IntPtr]$Hwnd
$r = New-Object SnapPW+RECT
[SnapPW]::GetWindowRect($h, [ref]$r) | Out-Null
$w = $r.R - $r.L; $hh = $r.B - $r.T
if ($w -le 0 -or $hh -le 0) { Write-Output "no window"; exit 1 }
# Windows only draws a window that is on the desktop: one that is not whole on it comes down for a moment (without the focus)
$away = $r.T -lt 0
if ($away) { [SnapPW]::SetWindowPos($h, [IntPtr]::Zero, 0, 0, 0, 0, 0x15) | Out-Null; Start-Sleep -Milliseconds 350 }
$bmp = New-Object System.Drawing.Bitmap $w, $hh
$g = [System.Drawing.Graphics]::FromImage($bmp)
$dc = $g.GetHdc()
[SnapPW]::PrintWindow($h, $dc, 2) | Out-Null
$g.ReleaseHdc($dc)
if ($away) { [SnapPW]::SetWindowPos($h, [IntPtr]::Zero, $r.L, $r.T, 0, 0, 0x15) | Out-Null }
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
Write-Output "$w x $hh"
