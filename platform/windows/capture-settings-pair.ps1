# Dot-source ONLY after the isolated GitHub Windows runner guard and
# explicit -SettingsPair. Use the actual caption-bridge HWND, never the
# OS heuristic Process.MainWindowHandle.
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
    [DllImport("user32.dll", EntryPoint="SystemParametersInfoW", SetLastError=true)]
    public static extern bool GetSystemParameters(uint action, uint param, out RECT rect, uint flags);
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
    if ($App.HasExited -or $Hwnd -eq [IntPtr]::Zero -or (Get-CaptionWindow) -ne $Hwnd -or
        $owner -ne $App.Id -or [AniLibSettingsPair]::GetAncestor($Hwnd,2) -ne $Hwnd -or
        -not [AniLibSettingsPair]::IsWindowVisible($Hwnd) -or
        [AniLibSettingsPair]::IsIconic($Hwnd) -or [AniLibSettingsPair]::IsZoomed($Hwnd) -or
        [AniLibSettingsPair]::GetDpiForWindow($Hwnd) -ne 96) {
        throw 'Expected an owned, visible, restored 96-DPI fixture window.'
    }
}
# Classify only identity/ownership; never include a foreign window title or
# content in diagnostic output. A same-process *owned* popup may settle,
# but only a direct fixture-root hit is acceptable for actual capture.
function Get-PairCoverageKind([IntPtr]$Hit, [IntPtr]$Root, [IntPtr]$RootOwner,
    [uint32]$RootPid, [IntPtr]$Hwnd, [uint32]$AppPid) {
    if ($Hit -eq [IntPtr]::Zero -or $Root -eq [IntPtr]::Zero -or $RootPid -eq 0) {
        return 'no-root'
    }
    if ($Root -eq $Hwnd -and $RootPid -eq $AppPid) { return 'fixture-root' }
    if ($RootPid -ne $AppPid) { return 'foreign-root' }
    if ($RootOwner -eq $Hwnd) { return 'owned-popup' }
    return 'same-process-other-root'
}
# SPI_GETWORKAREA (read-only) returns physical pixels for the primary monitor.
# The original 96-DPI and primary-screen checks remain mandatory.
function Get-PairWorkArea() {
    $rect = [AniLibSettingsPair+RECT]::new()
    $screenW = [AniLibSettingsPair]::GetSystemMetrics(0)
    $screenH = [AniLibSettingsPair]::GetSystemMetrics(1)
    if (-not [AniLibSettingsPair]::GetSystemParameters(0x0030,0,[ref]$rect,0)) {
        throw 'Could not read the primary desktop work area.'
    }
    if ($rect.Left -lt 0 -or $rect.Top -lt 0 -or
        $rect.Right -gt $screenW -or $rect.Bottom -gt $screenH -or
        $rect.Right -le $rect.Left -or $rect.Bottom -le $rect.Top) {
        throw 'Invalid primary desktop work area.'
    }
    return @{ Left=[int]$rect.Left; Top=[int]$rect.Top; Right=[int]$rect.Right; Bottom=[int]$rect.Bottom }
}
function Test-PairRectWithinWorkArea([hashtable]$Work, [int]$X, [int]$Y, [int]$Width, [int]$Height) {
    return ($Width -gt 0 -and $Height -gt 0 -and
        $X -ge $Work.Left -and $Y -ge $Work.Top -and
        ([long]$X + $Width) -le $Work.Right -and ([long]$Y + $Height) -le $Work.Bottom)
}
function Get-PairCenteredOuter([hashtable]$Work, [int]$Width, [int]$Height) {
    $workW = $Work.Right - $Work.Left
    $workH = $Work.Bottom - $Work.Top
    if ($Width -lt 976 -or $Height -lt 704 -or $Width -gt $workW -or $Height -gt $workH) {
        throw 'Primary desktop work area cannot fit the exact expected client and its outer frame.'
    }
    $x = $Work.Left + [int][Math]::Floor(($workW-$Width)/2)
    $y = $Work.Top + [int][Math]::Floor(($workH-$Height)/2)
    if (-not (Test-PairRectWithinWorkArea $Work $x $y $Width $Height)) {
        throw 'Computed outer fixture rectangle exceeds the work area.'
    }
    return @{ X=$x; Y=$y }
}
function Get-PairClientOnce([Diagnostics.Process]$App, [IntPtr]$Hwnd, [switch]$Sample) {
    Assert-PairWindowOwner $App $Hwnd
    $client = [AniLibSettingsPair+RECT]::new()
    $point = [AniLibSettingsPair+POINT]::new()
    if (-not [AniLibSettingsPair]::GetClientRect($Hwnd,[ref]$client) -or
        -not [AniLibSettingsPair]::ClientToScreen($Hwnd,[ref]$point)) {
        throw 'Could not measure the fixture client.'
    }
    $w = $client.Right - $client.Left
    $h = $client.Bottom - $client.Top
    $occlusions = @()
    $work = @{ Left=$null; Top=$null; Right=$null; Bottom=$null }
    if ($Sample) {
        if ($w -ne 976 -or $h -ne 704 -or
            [AniLibSettingsPair]::GetForegroundWindow() -ne $Hwnd -or
            $point.X -lt 0 -or $point.Y -lt 0 -or
            $point.X + $w -gt [AniLibSettingsPair]::GetSystemMetrics(0) -or
            $point.Y + $h -gt [AniLibSettingsPair]::GetSystemMetrics(1)) {
            throw 'Fixture client is not the expected foreground 976x704 primary-screen rectangle.'
        }
        $work = Get-PairWorkArea
        if (-not (Test-PairRectWithinWorkArea $work $point.X $point.Y $w $h)) {
            throw ("Fixture client ({0},{1},{2},{3}) exceeds primary work area ({4},{5},{6},{7})." -f
                $point.X,$point.Y,$w,$h,$work.Left,$work.Top,$work.Right,$work.Bottom)
        }
        foreach ($y in @(1, [int]($h/2), ($h-2))) {
            foreach ($x in @(1, [int]($w/2), ($w-2))) {
                $p = [AniLibSettingsPair+POINT]::new()
                $p.X = $point.X + $x
                $p.Y = $point.Y + $y
                $hit = [AniLibSettingsPair]::WindowFromPoint($p)
                $root = [IntPtr]::Zero
                $rootOwner = [IntPtr]::Zero
                [uint32]$rootPid = 0
                if ($hit -ne [IntPtr]::Zero) {
                    $root = [AniLibSettingsPair]::GetAncestor($hit,2)
                    if ($root -ne [IntPtr]::Zero) {
                        $rootOwner = [AniLibSettingsPair]::GetAncestor($root,3)
                        [void][AniLibSettingsPair]::GetWindowThreadProcessId($root,[ref]$rootPid)
                    }
                }
                $kind = Get-PairCoverageKind $hit $root $rootOwner $rootPid $Hwnd ([uint32]$App.Id)
                if ($kind -cne 'fixture-root') {
                    $occlusions += @{
                        Kind=$kind
                        Info=("client=({0},{1}) screen=({2},{3}) hit=0x{4:X} root=0x{5:X} rootOwner=0x{6:X} rootPid={7} expectedRoot=0x{8:X} expectedPid={9} kind={10}" -f
                            $x,$y,$p.X,$p.Y,$hit.ToInt64(),$root.ToInt64(),$rootOwner.ToInt64(),$rootPid,$Hwnd.ToInt64(),$App.Id,$kind)
                    }
                }
            }
        }
    }
    return @{ X=$point.X; Y=$point.Y; Width=$w; Height=$h; Dpi=[int][AniLibSettingsPair]::GetDpiForWindow($Hwnd)
        WorkLeft=$work.Left; WorkTop=$work.Top; WorkRight=$work.Right; WorkBottom=$work.Bottom; Occlusions=$occlusions }
}
function Get-PairClient([Diagnostics.Process]$App, [IntPtr]$Hwnd, [switch]$Sample, [switch]$RetryOwnedPopup) {
    if ($RetryOwnedPopup -and -not $Sample) { throw 'Coverage retry requires sampling.' }
    for ($attempt=1; $attempt -le 4; $attempt++) {
        $client = Get-PairClientOnce $App $Hwnd -Sample:$Sample
        if ($client.Occlusions.Count -eq 0) { return $client }
        $details = ($client.Occlusions | ForEach-Object { $_.Info }) -join '; '
        $onlyOwned = @($client.Occlusions | Where-Object { $_.Kind -cne 'owned-popup' }).Count -eq 0
        if (-not $RetryOwnedPopup -or -not $onlyOwned -or $attempt -eq 4) {
            throw "A sampled client point is covered by another window (attempt $attempt): $details"
        }
        Write-Warning "Fixture owned-popup coverage (attempt $attempt of 4): $details"
        # Wait only before copy. Re-evaluate every original ownership, DPI,
        # foreground, geometry and nine-point condition on the next attempt.
        Start-Sleep -Milliseconds 150
    }
    throw 'Unexpected coverage retry exhaustion.'
}
function Set-PairClientSize([Diagnostics.Process]$App, [IntPtr]$Hwnd) {
    $priorDpi = [AniLibSettingsPair]::SetThreadDpiAwarenessContext([IntPtr](-4))
    if ($priorDpi -eq [IntPtr]::Zero) { throw 'Per-monitor DPI context unavailable.' }
    try {
        $App.Refresh()
        $c = Get-PairClient $App $hwnd
        $outer = [AniLibSettingsPair+RECT]::new()
        if (-not [AniLibSettingsPair]::GetWindowRect($hwnd,[ref]$outer)) {
            throw 'Could not measure outer fixture window.'
        }
        $w = 976 + ($outer.Right - $outer.Left - $c.Width)
        $h = 704 + ($outer.Bottom - $outer.Top - $c.Height)
        $work = Get-PairWorkArea
        $position = Get-PairCenteredOuter $work $w $h
        Write-Host ("Fixture primary work area ({0},{1},{2},{3}); owned outer ({4},{5},{6},{7})" -f
            $work.Left,$work.Top,$work.Right,$work.Bottom,$position.X,$position.Y,$w,$h)
        Assert-PairWindowOwner $App $hwnd
        if (-not [AniLibSettingsPair]::SetWindowPos($hwnd,[IntPtr]::Zero,$position.X,$position.Y,$w,$h,0x44)) {
            throw 'Could not resize the owned fixture window.'
        }
        [void][AniLibSettingsPair]::SetForegroundWindow($hwnd)
        Start-Sleep -Milliseconds 400
        # Foreground may require the existing real verified search click.
        # Verify the exact size/work area now; sample strictly after activation.
        $after = Get-PairClient $App $Hwnd
        $work = Get-PairWorkArea
        if ($after.Width -ne 976 -or $after.Height -ne 704 -or
            -not (Test-PairRectWithinWorkArea $work $after.X $after.Y $after.Width $after.Height)) {
            throw 'Resized GPUI client is not the expected work-area rectangle.'
        }
    } finally {
        [void][AniLibSettingsPair]::SetThreadDpiAwarenessContext($priorDpi)
    }
}
# Only the fixed numeric attestation from this newly launched owned process.
function Read-PairTitlebarSample {
    if (Select-String -LiteralPath $captionTrace -Pattern '^AniLib titlebar geometry invalid$' -Quiet) {
        throw 'GPUI painted an incomplete or invalid titlebar measurement.'
    }
    $line = @(Select-String -LiteralPath $captionTrace -Pattern '^AniLib titlebar geometry: ' | Select-Object -Last 1)
    if ($line.Count -ne 1) { throw 'No complete GPUI titlebar paint measurement.' }
    return $line[0].Line.Substring('AniLib titlebar geometry: '.Length)
}
function Read-PairSettingsLayoutSample {
    if (Select-String -LiteralPath $captionTrace -Pattern '^AniLib settings layout geometry invalid$' -Quiet) {
        throw 'GPUI painted an incomplete or invalid Settings layout measurement.'
    }
    $line = @(Select-String -LiteralPath $captionTrace -Pattern '^AniLib settings layout geometry: ' | Select-Object -Last 1)
    if ($line.Count -ne 1) { throw 'No complete GPUI Settings layout paint measurement.' }
    return $line[0].Line.Substring('AniLib settings layout geometry: '.Length)
}
function Save-PairClient([Diagnostics.Process]$App, [IntPtr]$Hwnd, [string]$Directory, [string]$Revision) {
    if ($Revision -cnotmatch '^[0-9a-f]{40}$' -or $Revision -cne $env:GITHUB_SHA -or
        $env:ImageOS -cne 'win22' -or (Test-Path -LiteralPath $Directory)) {
        throw 'Unexpected revision, runner image or existing capture directory.'
    }
    $priorDpi = [AniLibSettingsPair]::SetThreadDpiAwarenessContext([IntPtr](-4))
    if ($priorDpi -eq [IntPtr]::Zero) { throw 'Per-monitor DPI context unavailable.' }
    try {
        $App.Refresh()
        $before = Get-PairClient $App $hwnd -Sample -RetryOwnedPopup
        # No click: move the real pointer outside the client if the primary
        # desktop has a free corner. Avoid recording pointer-hover variation.
        if ($before.X -gt 0 -or $before.Y -gt 0) {
            if (-not [AniLibSettingsPair]::SetCursorPos(0,0)) { throw 'Could not clear native pointer hover.' }
            Start-Sleep -Milliseconds 200
            $before = Get-PairClient $App $hwnd -Sample -RetryOwnedPopup
        }
        $titlebarBefore = Read-PairTitlebarSample
        $layoutBefore = Read-PairSettingsLayoutSample
        $bmp = [Drawing.Bitmap]::new($before.Width,$before.Height,[Drawing.Imaging.PixelFormat]::Format24bppRgb)
        try {
            $graphics = [Drawing.Graphics]::FromImage($bmp)
            try {
                $graphics.CopyFromScreen($before.X,$before.Y,0,0,$bmp.Size)
            } finally { $graphics.Dispose() }
            $after = Get-PairClient $App $hwnd -Sample
            $titlebarAfter = Read-PairTitlebarSample
            $layoutAfter = Read-PairSettingsLayoutSample
            foreach ($key in @('X','Y','Width','Height','Dpi','WorkLeft','WorkTop','WorkRight','WorkBottom')) {
                if ($before[$key] -ne $after[$key]) { throw 'Fixture capture geometry changed.' }
            }
            $null = New-Item -ItemType Directory -Path $Directory
            $png = Join-Path $Directory 'settings-client.png'
            $bmp.Save($png,[Drawing.Imaging.ImageFormat]::Png)
        } finally { $bmp.Dispose() }
        $record = [ordered]@{
            engine='gpui'; revision=$Revision; sha256=(Get-FileHash -LiteralPath $png -Algorithm SHA256).Hash.ToLowerInvariant()
            size=@([int]$before.Width,[int]$before.Height); dpi=[int]$before.Dpi; platform='windows-2022'
            theme='warm'; fixture='guest-settings-connections-3-v1'; screen='settings'; phase='settled-reduced-motion'
        }
        [IO.File]::WriteAllText((Join-Path $Directory 'settings-client.json'),
            ($record | ConvertTo-Json -Compress),[Text.UTF8Encoding]::new($false))
        # Pass numeric fixed JSON directly as base64 argv (no shell evaluation).
        # The Python verifier links the original unmodified PNG receipt and
        # exact captured bytes, and exclusively creates the extra artifact.
        $python = (Get-Command python -CommandType Application).Source
        $beforeArg = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($titlebarBefore))
        $afterArg = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($titlebarAfter))
        & $python -B (Join-Path $PSScriptRoot 'titlebar-geometry.py') $beforeArg $afterArg $Directory $Revision
        if ($LASTEXITCODE -ne 0) { throw 'GPUI titlebar geometry verification failed.' }
        $beforeArg = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($layoutBefore))
        $afterArg = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($layoutAfter))
        & $python -B (Join-Path $PSScriptRoot 'settings-layout-geometry.py') $beforeArg $afterArg $Directory $Revision
        if ($LASTEXITCODE -ne 0) { throw 'GPUI Settings layout geometry verification failed.' }

    } finally {
        [void][AniLibSettingsPair]::SetThreadDpiAwarenessContext($priorDpi)
    }
}
