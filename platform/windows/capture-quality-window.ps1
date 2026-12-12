# Isolated CI fixture: capture only the active client area of the expected HWND.
param(
    [Parameter(Mandatory = $true)][long]$WindowHandle,
    [Parameter(Mandatory = $true)][uint32]$OwnerPid,
    [Parameter(Mandatory = $true)][string]$Output
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;

public static class AniLibQualityFixtureWindow {
    [StructLayout(LayoutKind.Sequential)]
    public struct Point { public int x, y; }
    [StructLayout(LayoutKind.Sequential)]
    public struct Rect { public int left, top, right, bottom; }

    [DllImport("user32")]
    public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32")]
    public static extern IntPtr GetForegroundWindow();
    [DllImport("user32")]
    public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32")]
    public static extern bool GetClientRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32")]
    public static extern bool ClientToScreen(IntPtr hwnd, ref Point point);
    [DllImport("user32")]
    public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
}
'@
$handle = [IntPtr]::new($WindowHandle)
$previous = [AniLibQualityFixtureWindow]::SetThreadDpiAwarenessContext([IntPtr]::new(-4))
if ($previous -eq [IntPtr]::Zero) { throw "Could not read a physical-pixel window rectangle" }
function Assert-FixtureWindow {
    [uint32]$actualPid = 0
    $null = [AniLibQualityFixtureWindow]::GetWindowThreadProcessId($handle, [ref]$actualPid)
    if ($actualPid -ne $OwnerPid -or -not [AniLibQualityFixtureWindow]::IsWindowVisible($handle) -or
        [AniLibQualityFixtureWindow]::GetForegroundWindow() -ne $handle) {
        throw "Quality fixture HWND is not the foreground window of the expected process"
    }
}
Assert-FixtureWindow
$rect = [AniLibQualityFixtureWindow+Rect]::new()
$origin = [AniLibQualityFixtureWindow+Point]::new()
if (-not [AniLibQualityFixtureWindow]::GetClientRect($handle, [ref]$rect) -or
    -not [AniLibQualityFixtureWindow]::ClientToScreen($handle, [ref]$origin)) {
    throw "Could not obtain the fixture client area"
}
$region = [Drawing.Rectangle]::new($origin.x, $origin.y, $rect.right, $rect.bottom)
$display = [Windows.Forms.Screen]::FromHandle($handle).Bounds
if ($region.Width -lt 200 -or $region.Height -lt 160 -or -not $display.Contains($region)) {
    throw "Fixture client area is not entirely visible on its monitor: $region"
}
$image = [Drawing.Bitmap]::new($region.Width, $region.Height)
try {
    $graphics = [Drawing.Graphics]::FromImage($image)
    try { $graphics.CopyFromScreen($region.Location, [Drawing.Point]::Empty, $region.Size) }
    finally { $graphics.Dispose() }
    Assert-FixtureWindow
    $image.Save($Output, [Drawing.Imaging.ImageFormat]::Png)
} finally {
    $image.Dispose()
}
