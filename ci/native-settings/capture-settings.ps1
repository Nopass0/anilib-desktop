# Dot-source ONLY after the existing isolated GitHub Windows runner guard,
# and only when -CaptureSettings was explicitly requested.
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class AniLibSettingsPair {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr hwnd, uint flags);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref POINT point);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT point);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after,
        int x,int y,int w,int h,uint flags);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
}
'@

function Assert-PairWindowOwner([Diagnostics.Process]$App, [IntPtr]$Hwnd) {
    $App.Refresh()
    [uint32]$owner = 0
    [void][AniLibSettingsPair]::GetWindowThreadProcessId($Hwnd,[ref]$owner)
    if ($App.HasExited -or $Hwnd -eq [IntPtr]::Zero -or $App.MainWindowHandle -ne $Hwnd -or
        $owner -ne $App.Id -or [AniLibSettingsPair]::GetAncestor($Hwnd,2) -ne $Hwnd -or
        -not [AniLibSettingsPair]::IsWindowVisible($Hwnd) -or
        [AniLibSettingsPair]::IsIconic($Hwnd) -or [AniLibSettingsPair]::IsZoomed($Hwnd) -or
        [AniLibSettingsPair]::GetDpiForWindow($Hwnd) -ne 96) {
        throw 'Expected an owned, visible, restored 96-DPI fixture window.'
    }
}
function Get-PairClient([Diagnostics.Process]$App, [IntPtr]$Hwnd, [switch]$Sample) {
    Assert-PairWindowOwner $App $Hwnd
    $client = [AniLibSettingsPair+RECT]::new()
    $point = [AniLibSettingsPair+POINT]::new()
    if (-not [AniLibSettingsPair]::GetClientRect($Hwnd,[ref]$client) -or
        -not [AniLibSettingsPair]::ClientToScreen($Hwnd,[ref]$point)) {
        throw 'Could not measure the fixture client.'
    }
    $w = $client.Right - $client.Left
    $h = $client.Bottom - $client.Top
    if ($Sample) {
        if ($w -ne 976 -or $h -ne 704 -or
            [AniLibSettingsPair]::GetForegroundWindow() -ne $Hwnd -or
            $point.X -lt 0 -or $point.Y -lt 0 -or
            $point.X + $w -gt [AniLibSettingsPair]::GetSystemMetrics(0) -or
            $point.Y + $h -gt [AniLibSettingsPair]::GetSystemMetrics(1)) {
            throw 'Fixture client is not the expected foreground 976x704 primary-screen rectangle.'
        }
        foreach ($y in @(1, [int]($h/2), ($h-2))) {
            foreach ($x in @(1, [int]($w/2), ($w-2))) {
                $p = [AniLibSettingsPair+POINT]::new()
                $p.X = $point.X + $x
                $p.Y = $point.Y + $y
                $hit = [AniLibSettingsPair]::WindowFromPoint($p)
                if ($hit -eq [IntPtr]::Zero -or [AniLibSettingsPair]::GetAncestor($hit,2) -ne $Hwnd) {
                    throw 'A sampled client point is covered by another window.'
                }
            }
        }
    }
    return @{ X=$point.X; Y=$point.Y; Width=$w; Height=$h; Dpi=[int][AniLibSettingsPair]::GetDpiForWindow($Hwnd) }
}
function Set-PairClientSize([Diagnostics.Process]$App) {
    $priorDpi = [AniLibSettingsPair]::SetThreadDpiAwarenessContext([IntPtr](-4))
    if ($priorDpi -eq [IntPtr]::Zero) { throw 'Per-monitor DPI context unavailable.' }
    try {
        $App.Refresh()
        $hwnd = $App.MainWindowHandle
        $c = Get-PairClient $App $hwnd
        $outer = [AniLibSettingsPair+RECT]::new()
        if (-not [AniLibSettingsPair]::GetWindowRect($hwnd,[ref]$outer)) {
            throw 'Could not measure outer fixture window.'
        }
        $w = 976 + ($outer.Right - $outer.Left - $c.Width)
        $h = 704 + ($outer.Bottom - $outer.Top - $c.Height)
        $screenW = [AniLibSettingsPair]::GetSystemMetrics(0)
        $screenH = [AniLibSettingsPair]::GetSystemMetrics(1)
        if ($w -lt 976 -or $h -lt 704 -or $w -gt $screenW -or $h -gt $screenH) {
            throw 'Primary desktop cannot fit the exact expected client.'
        }
        $x = [int][Math]::Floor(($screenW-$w)/2)
        $y = [int][Math]::Floor(($screenH-$h)/2)
        Assert-PairWindowOwner $App $hwnd
        if (-not [AniLibSettingsPair]::SetWindowPos($hwnd,[IntPtr]::Zero,$x,$y,$w,$h,0x44)) {
            throw 'Could not resize the owned fixture window.'
        }
        [void][AniLibSettingsPair]::SetForegroundWindow($hwnd)
        Start-Sleep -Milliseconds 400
        $null = Get-PairClient $App $hwnd -Sample
    } finally {
        [void][AniLibSettingsPair]::SetThreadDpiAwarenessContext($priorDpi)
    }
}
function Save-PairClient([Diagnostics.Process]$App, [string]$Directory, [string]$Revision) {
    if ($Revision -cnotmatch '^[0-9a-f]{40}$' -or $Revision -cne $env:GITHUB_SHA -or
        $env:ImageOS -cne 'win22' -or (Test-Path -LiteralPath $Directory)) {
        throw 'Unexpected revision, runner image or existing capture directory.'
    }
    $priorDpi = [AniLibSettingsPair]::SetThreadDpiAwarenessContext([IntPtr](-4))
    if ($priorDpi -eq [IntPtr]::Zero) { throw 'Per-monitor DPI context unavailable.' }
    try {
        $App.Refresh()
        $hwnd = $App.MainWindowHandle
        $before = Get-PairClient $App $hwnd -Sample
        # No click: move the real pointer outside the client if the primary
        # desktop has a free corner. Avoid recording pointer-hover variation.
        if ($before.X -gt 0 -or $before.Y -gt 0) {
            if (-not [AniLibSettingsPair]::SetCursorPos(0,0)) { throw 'Could not clear native pointer hover.' }
            Start-Sleep -Milliseconds 200
            $before = Get-PairClient $App $hwnd -Sample
        }
        $bmp = [Drawing.Bitmap]::new($before.Width,$before.Height,[Drawing.Imaging.PixelFormat]::Format24bppRgb)
        try {
            $graphics = [Drawing.Graphics]::FromImage($bmp)
            try {
                $graphics.CopyFromScreen($before.X,$before.Y,0,0,$bmp.Size)
            } finally { $graphics.Dispose() }
            $after = Get-PairClient $App $hwnd -Sample
            foreach ($key in @('X','Y','Width','Height','Dpi')) {
                if ($before[$key] -ne $after[$key]) { throw 'Fixture capture geometry changed.' }
            }
            $null = New-Item -ItemType Directory -Path $Directory
            $png = Join-Path $Directory 'settings-client.png'
            $bmp.Save($png,[Drawing.Imaging.ImageFormat]::Png)
        } finally { $bmp.Dispose() }
        $record = [ordered]@{
            engine='tauri'; revision=$Revision; sha256=(Get-FileHash -LiteralPath $png -Algorithm SHA256).Hash.ToLowerInvariant()
            size=@([int]$before.Width,[int]$before.Height); dpi=[int]$before.Dpi; platform='windows-2022'
            theme='warm'; fixture='guest-settings-connections-3-v1'; screen='settings'; phase='settled-reduced-motion'
        }
        [IO.File]::WriteAllText((Join-Path $Directory 'settings-client.json'),
            ($record | ConvertTo-Json -Compress),[Text.UTF8Encoding]::new($false))
    } finally {
        [void][AniLibSettingsPair]::SetThreadDpiAwarenessContext($priorDpi)
    }
}
