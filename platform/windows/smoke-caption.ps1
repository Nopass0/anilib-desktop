param(
    [Parameter(Mandatory = $true)][string]$Executable,
    [string]$CaptureClientDirectory,
    [switch]$SettingsPair,
    [switch]$RandomTheme
)
$ErrorActionPreference = 'Stop'
if ($SettingsPair -and -not $CaptureClientDirectory) { throw 'SettingsPair requires the isolated capture directory.' }
if ($RandomTheme -and ($SettingsPair -or -not $CaptureClientDirectory)) { throw 'RandomTheme requires the separate owned non-pair fixture.' }

if ($CaptureClientDirectory) {
    if (-not $IsWindows -or $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows' -or
        $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
        throw 'Client capture only runs on the isolated GitHub-hosted Windows runner.'
    }
    $root = [IO.Path]::GetFullPath($env:RUNNER_TEMP).TrimEnd([IO.Path]::DirectorySeparatorChar)
    $CaptureClientDirectory = [IO.Path]::GetFullPath($CaptureClientDirectory)
    $parent = [IO.Path]::GetDirectoryName($CaptureClientDirectory)
    if (-not $parent.Equals($root, [StringComparison]::OrdinalIgnoreCase) -or
        (Test-Path -LiteralPath $CaptureClientDirectory)) {
        throw 'Use a new direct child of RUNNER_TEMP for the capture.'
    }
    $workspace = [IO.Path]::GetFullPath($env:GITHUB_WORKSPACE)
    $native = [IO.Path]::GetFullPath((Join-Path $workspace 'target/debug/anilib-native.exe'))
    if (-not (Resolve-Path -LiteralPath $Executable).Path.Equals($native, [StringComparison]::OrdinalIgnoreCase) -or
        ((Get-Item -LiteralPath $native).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'The optional capture requires the unlinked EXE built by this job.'
    }
    $configRoot = [IO.Path]::GetFullPath($env:LOCALAPPDATA)
    $profilePrefix = if ($SettingsPair) { 'AniLibSettingsPairSmoke' } else { 'AniLibCaptionSmoke' }
    if (-not ([IO.Path]::GetDirectoryName($configRoot)).Equals($root, [StringComparison]::OrdinalIgnoreCase) -or
        -not ([IO.Path]::GetFileName($configRoot)).StartsWith($profilePrefix, [StringComparison]::Ordinal)) {
        throw 'The optional capture requires the disposable runner profile.'
    }
    if ($SettingsPair) {
        $revision = (& git -C $workspace rev-parse HEAD)
        if ($LASTEXITCODE -ne 0 -or $revision -cnotmatch '^[0-9a-f]{40}$' -or
            $revision -cne $env:GITHUB_SHA -or $env:ImageOS -cne 'win22') {
            throw 'Unexpected exact Windows-2022 CI checkout.'
        }
        $pairPreferences = Join-Path $configRoot 'AniLibNative/preferences.json'
        if (-not (Test-Path -LiteralPath $pairPreferences -PathType Leaf) -or
            ((Get-Item -LiteralPath $configRoot).Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            ((Get-Item -LiteralPath (Split-Path -Parent $pairPreferences)).Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            ((Get-Item -LiteralPath $pairPreferences).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Expected an ordinary owned fixture preference file.'
        }
        $pairPrefsHash = (Get-FileHash -LiteralPath $pairPreferences -Algorithm SHA256).Hash
        $pairPrefsStamp = (Get-Item -LiteralPath $pairPreferences).LastWriteTimeUtc.Ticks
        $pairExeHash = (Get-FileHash -LiteralPath $native -Algorithm SHA256).Hash
        . (Join-Path $PSScriptRoot 'capture-settings-pair.ps1')
    } else {
        New-Item -ItemType Directory -Path $CaptureClientDirectory | Out-Null
        Add-Type -AssemblyName System.Drawing
    }
}

# Drive the same pointer events a user would generate. Do not dispatch WM_CLOSE,
# WM_SYSCOMMAND, etc. to test the buttons, as that bypasses GPUI entirely.
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;

public static class AniLibCaptionSmoke {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)]
    public struct POINT { public int X, Y; }
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr hwnd, uint flags);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint processId);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT point);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref POINT point);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT point);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after,
        int x, int y, int w, int h, uint flags);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint x, uint y, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll", SetLastError = true)]
    public static extern IntPtr SendMessageTimeoutW(IntPtr hwnd, uint msg, UIntPtr wParam,
        IntPtr lParam, uint flags, uint timeout, out UIntPtr result);

    public static int HitTest(IntPtr hwnd, POINT point) {
        uint packed = ((uint)(ushort)point.Y << 16) | (ushort)point.X;
        UIntPtr result;
        if (SendMessageTimeoutW(hwnd, 0x0084, UIntPtr.Zero, new IntPtr(unchecked((int)packed)),
                                2, 2000, out result) == IntPtr.Zero)
            throw new Win32Exception(Marshal.GetLastWin32Error(), "WM_NCHITTEST timed out");
        return unchecked((int)result.ToUInt64());
    }
}
'@

function Wait-Until([scriptblock]$Condition, [string]$Failure) {
    $until = [DateTime]::UtcNow.AddSeconds(8)
    while ([DateTime]::UtcNow -lt $until) {
        if (& $Condition) { return }
        Start-Sleep -Milliseconds 100
    }
    throw $Failure
}

function Get-WindowRect {
    $rect = [AniLibCaptionSmoke+RECT]::new()
    if (-not [AniLibCaptionSmoke]::GetWindowRect($hwnd, [ref]$rect)) {
        throw 'Could not read the AniLib window bounds'
    }
    return $rect
}

function Get-TitlePoint([int]$Inset, [switch]$FromRight) {
    $client = [AniLibCaptionSmoke+RECT]::new()
    $point = [AniLibCaptionSmoke+POINT]::new()
    if (-not [AniLibCaptionSmoke]::GetClientRect($hwnd, [ref]$client) -or
        -not [AniLibCaptionSmoke]::ClientToScreen($hwnd, [ref]$point)) {
        throw 'Could not convert AniLib client coordinates to the screen'
    }
    $scale = [AniLibCaptionSmoke]::GetDpiForWindow($hwnd) / 96.0
    $offset = [int][Math]::Round($Inset * $scale)
    $point.Y += [int][Math]::Round(20 * $scale)
    if ($FromRight) { $point.X += $client.Right - $offset } else { $point.X += $offset }
    return $point
}

function Move-Pointer([int]$X, [int]$Y) {
    if (-not [AniLibCaptionSmoke]::SetCursorPos($X, $Y)) {
        throw "Could not move pointer to ($X,$Y): smoke needs an interactive Windows desktop"
    }
}

function Get-PointerDiagnostics($Point) {
    $outer = Get-WindowRect
    $origin = [AniLibCaptionSmoke+POINT]::new()
    $client = [AniLibCaptionSmoke+RECT]::new()
    $actual = [AniLibCaptionSmoke+POINT]::new()
    [void][AniLibCaptionSmoke]::ClientToScreen($hwnd, [ref]$origin)
    [void][AniLibCaptionSmoke]::GetClientRect($hwnd, [ref]$client)
    [void][AniLibCaptionSmoke]::GetCursorPos([ref]$actual)
    $hitWindow = [AniLibCaptionSmoke]::WindowFromPoint($Point)
    $root = [AniLibCaptionSmoke]::GetAncestor($hitWindow, 2) # GA_ROOT
    [uint32]$hitProcess = 0
    if ($hitWindow -ne [IntPtr]::Zero) {
        [void][AniLibCaptionSmoke]::GetWindowThreadProcessId($hitWindow, [ref]$hitProcess)
    }
    $fg = [AniLibCaptionSmoke]::GetForegroundWindow()
    $dpi = [AniLibCaptionSmoke]::GetDpiForWindow($hwnd)
    $screen = 76..79 | ForEach-Object { [AniLibCaptionSmoke]::GetSystemMetrics($_) }
    return "app=$hwnd pid=$($process.Id) foreground=$fg hit=$hitWindow root=$root hitPid=$hitProcess outer=$($outer.Left),$($outer.Top),$($outer.Right),$($outer.Bottom) client=$($origin.X),$($origin.Y) $($client.Right)x$($client.Bottom) dpi=$dpi desktop=$($screen -join ',') pointer=$($actual.X),$($actual.Y)"
}

function Raise-SmokeWindow {
    # Only this disposable window is raised. Other runner windows may overlap it.
    # The smoke still requires real input and geometry/state transitions.
    if (-not [AniLibCaptionSmoke]::SetWindowPos($hwnd, [IntPtr](-1), 0, 0, 0, 0, 0x43)) {
        throw 'Could not raise the AniLib test window'
    }
    [void][AniLibCaptionSmoke]::SetForegroundWindow($hwnd)
}

function Move-ToTarget($Point, [string]$Label, [int]$ExpectedHit = 1) {
    Move-Pointer $Point.X $Point.Y
    Start-Sleep -Milliseconds 180
    $actual = [AniLibCaptionSmoke+POINT]::new()
    $hitWindow = [AniLibCaptionSmoke]::WindowFromPoint($Point)
    if (-not [AniLibCaptionSmoke]::GetCursorPos([ref]$actual) -or
        $actual.X -ne $Point.X -or $actual.Y -ne $Point.Y -or
        ($hitWindow -ne $hwnd -and [AniLibCaptionSmoke]::GetAncestor($hitWindow, 2) -ne $hwnd)) {
        throw "$Label did not reach AniLib at ($($Point.X),$($Point.Y)); $(Get-PointerDiagnostics $Point)"
    }
    $hit = [AniLibCaptionSmoke]::HitTest($hwnd, $Point)
    if ($hit -ne $ExpectedHit) { throw "$Label returns Win32 hit zone $hit, expected $ExpectedHit; $(Get-PointerDiagnostics $Point)" }
}

# SetForegroundWindow may be refused when a different process owns foreground.
# Use a real click on a known client control to acquire focus, as a user would.
function Activate-FromSearch($Point) {
    Move-ToTarget $Point 'Search field before activation'
    [AniLibCaptionSmoke]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
    try {
        Start-Sleep -Milliseconds 90
    } finally {
        [AniLibCaptionSmoke]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    }
    Wait-Until {
        [AniLibCaptionSmoke]::GetForegroundWindow() -eq $hwnd
    } "A real click in search did not activate AniLib; $(Get-PointerDiagnostics $Point)"
    Move-ToTarget $Point 'Search field after activation'
    Write-Output 'Confirmed foreground AniLib and client-side search'
}

function Save-OwnedClient([ValidateSet("caption", "settings", "settings-reopen")][string]$Kind) {
    $client = [AniLibCaptionSmoke+RECT]::new()
    $point = [AniLibCaptionSmoke+POINT]::new()
    [uint32]$owner = 0
    [void][AniLibCaptionSmoke]::GetWindowThreadProcessId($hwnd, [ref]$owner)
    if ($process.HasExited -or $owner -ne $process.Id -or -not [AniLibCaptionSmoke]::IsWindowVisible($hwnd) -or
        [AniLibCaptionSmoke]::GetForegroundWindow() -ne $hwnd -or
        -not [AniLibCaptionSmoke]::GetClientRect($hwnd, [ref]$client) -or
        -not [AniLibCaptionSmoke]::ClientToScreen($hwnd, [ref]$point)) {
        throw 'Cannot capture an unowned, hidden or background client.'
    }
    $width = $client.Right - $client.Left
    $height = $client.Bottom - $client.Top
    $left = [AniLibCaptionSmoke]::GetSystemMetrics(76)
    $top = [AniLibCaptionSmoke]::GetSystemMetrics(77)
    $right = $left + [AniLibCaptionSmoke]::GetSystemMetrics(78)
    $bottom = $top + [AniLibCaptionSmoke]::GetSystemMetrics(79)
    if ($width -lt 320 -or $width -gt 3840 -or $height -lt 240 -or $height -gt 2160 -or
        $point.X -lt $left -or $point.Y -lt $top -or
        $point.X + $width -gt $right -or $point.Y + $height -gt $bottom) {
        throw 'Native client is outside the allowed capture bounds.'
    }
    foreach ($row in @(1, [int]($height / 2), ($height - 2))) {
        foreach ($column in @(1, [int]($width / 2), ($width - 2))) {
            $sample = [AniLibCaptionSmoke+POINT]::new()
            $sample.X = $point.X + $column
            $sample.Y = $point.Y + $row
            $hit = [AniLibCaptionSmoke]::WindowFromPoint($sample)
            if ($hit -eq [IntPtr]::Zero -or [AniLibCaptionSmoke]::GetAncestor($hit, 2) -ne $hwnd) {
                throw 'Client sample is covered by a different window.'
            }
        }
    }
    $png = Join-Path $CaptureClientDirectory "$Kind-client.png"
    $bmp = [Drawing.Bitmap]::new($width, $height)
    try {
        $graphics = [Drawing.Graphics]::FromImage($bmp)
        try {
            $graphics.CopyFromScreen($point.X, $point.Y, 0, 0, $bmp.Size)
        } finally {
            $graphics.Dispose()
        }
        $afterClient = [AniLibCaptionSmoke+RECT]::new()
        $afterPoint = [AniLibCaptionSmoke+POINT]::new()
        [uint32]$afterOwner = 0
        [void][AniLibCaptionSmoke]::GetWindowThreadProcessId($hwnd, [ref]$afterOwner)
        if ($process.HasExited -or $afterOwner -ne $owner -or
            [AniLibCaptionSmoke]::GetForegroundWindow() -ne $hwnd -or
            -not [AniLibCaptionSmoke]::GetClientRect($hwnd, [ref]$afterClient) -or
            -not [AniLibCaptionSmoke]::ClientToScreen($hwnd, [ref]$afterPoint) -or
            $afterPoint.X -ne $point.X -or $afterPoint.Y -ne $point.Y -or
            ($afterClient.Right - $afterClient.Left) -ne $width -or
            ($afterClient.Bottom - $afterClient.Top) -ne $height) {
            throw 'Owner, foreground or client geometry changed during capture.'
        }
        $bmp.Save($png, [Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $bmp.Dispose()
    }
    @{ capture_kind = $Kind; width = $width; height = $height; dpi = [AniLibCaptionSmoke]::GetDpiForWindow($hwnd);
       sha256 = (Get-FileHash -LiteralPath $png -Algorithm SHA256).Hash.ToLowerInvariant() } |
        ConvertTo-Json -Compress | Set-Content -Encoding utf8 -LiteralPath (Join-Path $CaptureClientDirectory "$Kind-client.json")
    Write-Output "Verified owned native $Kind client capture"
}

function Assert-SettingsPairProof {
    if (@(Select-String -LiteralPath $captionTrace -Pattern '^AniLib capture route: settings$').Count -ne 1 -or
        @(Select-String -LiteralPath $captionTrace -Pattern '^AniLib settings pair: loaded guest settings ready$').Count -ne 1 -or
        (Select-String -LiteralPath $captionTrace -Pattern '^AniLib settings pair: invalidated$' -Quiet) -or
        (Select-String -LiteralPath $captionTrace -Pattern '^AniLib titlebar geometry invalid$' -Quiet) -or
        (Select-String -LiteralPath $captionTrace -Pattern '^AniLib settings layout geometry invalid$' -Quiet) -or
        (Get-FileHash -LiteralPath $pairPreferences -Algorithm SHA256).Hash -ne $pairPrefsHash -or
        (Get-Item -LiteralPath $pairPreferences).LastWriteTimeUtc.Ticks -ne $pairPrefsStamp -or
        (Get-FileHash -LiteralPath $native -Algorithm SHA256).Hash -ne $pairExeHash -or
        (Test-Path -LiteralPath (Join-Path $configRoot 'AniLibNative/auth.json'))) {
        throw 'Owned guest Settings state, preferences or executable changed.'
    }
}

function Open-OwnedSettings([string]$CaptureKind = 'settings') {
    if ([AniLibCaptionSmoke]::GetForegroundWindow() -ne $hwnd) {
        throw 'AniLib lost focus before the Settings click.'
    }
    $client = [AniLibCaptionSmoke+RECT]::new()
    $point = [AniLibCaptionSmoke+POINT]::new()
    if (-not [AniLibCaptionSmoke]::GetClientRect($hwnd, [ref]$client) -or
        -not [AniLibCaptionSmoke]::ClientToScreen($hwnd, [ref]$point)) {
        throw 'Could not locate the Settings control in the owned client.'
    }
    $scale = [AniLibCaptionSmoke]::GetDpiForWindow($hwnd) / 96.0
    $point.X += [int][Math]::Round(30 * $scale)
    $point.Y += $client.Bottom - [int][Math]::Round(32 * $scale)
    if (Select-String -LiteralPath $captionTrace -Pattern '^AniLib capture route: settings$' -Quiet) {
        throw 'Settings was already active before the click.'
    }
    Move-ToTarget $point 'Settings in the navigation rail'
    [AniLibCaptionSmoke]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
    try {
        Start-Sleep -Milliseconds 90
    } finally {
        [AniLibCaptionSmoke]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    }
    Wait-Until {
        Select-String -LiteralPath $captionTrace -Pattern '^AniLib capture route: settings$' -Quiet
    } 'A real click did not open the native Settings route.'
    Move-Pointer ($point.X + [int][Math]::Round(56 * $scale)) ($point.Y - [int][Math]::Round(36 * $scale))
    Start-Sleep -Milliseconds 500
    if ($SettingsPair) {
        Wait-Until {
            Select-String -LiteralPath $captionTrace -Pattern '^AniLib settings pair: loaded guest settings ready$' -Quiet
        } 'Actual loaded guest Settings render state was not attested.'
        Assert-SettingsPairProof
        Save-PairClient $process $hwnd $CaptureClientDirectory $revision
        Assert-SettingsPairProof
    } else {
        Save-OwnedClient $CaptureKind
    }
}

# Run only after the ordinary pair-independent Settings screenshot. Never
# change the warm reference fixture used for cross-client pixel comparison.
function Test-RandomThemeShortcut {
    $preferences = Join-Path $configRoot 'AniLibNative/preferences.json'
    if (-not (Test-Path -LiteralPath $preferences -PathType Leaf) -or
        ((Get-Item -LiteralPath $preferences).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Missing ordinary owned preference file.'
    }
    $registry = Get-Content -LiteralPath (Join-Path $workspace 'src/ui/theme_presets.rs') -Raw
    $ids = @([regex]::Matches($registry, 'theme!\("([a-z0-9_]+)"') | ForEach-Object { $_.Groups[1].Value })
    if ($ids.Count -ne 40 -or @($ids | Sort-Object -Unique).Count -ne 40) {
        throw 'Unexpected theme registry.'
    }
    $before = Get-Content -LiteralPath $preferences -Raw | ConvertFrom-Json
    if ($before.theme -cne 'aurora') { throw 'Expected the independent initial theme.' }
    $client = [AniLibCaptionSmoke+RECT]::new()
    if (-not [AniLibCaptionSmoke]::GetClientRect($hwnd,[ref]$client)) { throw 'Missing client width.' }
    $scale = [AniLibCaptionSmoke]::GetDpiForWindow($hwnd) / 96.0
    Activate-FromSearch (Get-TitlePoint ([int]($client.Right / $scale / 2)))
    if ([AniLibCaptionSmoke]::GetForegroundWindow() -ne $hwnd) { throw 'Lost owned window.' }
    [AniLibCaptionSmoke]::keybd_event(0x11,0,0,[UIntPtr]::Zero) # Control
    [AniLibCaptionSmoke]::keybd_event(0x10,0,0,[UIntPtr]::Zero) # Shift
    try {
        [AniLibCaptionSmoke]::keybd_event(0x54,0,0,[UIntPtr]::Zero)
        Wait-Until {
            try {
                $observed = Get-Content -LiteralPath $preferences -Raw -ErrorAction Stop | ConvertFrom-Json
                $observed.theme -cne $before.theme -and $ids -ccontains $observed.theme
            } catch { $false }
        } 'Real Ctrl+Shift+T did not persist a different registered theme.'
        $first = Get-Content -LiteralPath $preferences -Raw | ConvertFrom-Json
        $firstHash = (Get-FileHash -LiteralPath $preferences -Algorithm SHA256).Hash
        # Send an additional key-down while T is still down: no write or
        # second random theme may be produced by a held repetition.
        [AniLibCaptionSmoke]::keybd_event(0x54,0,0,[UIntPtr]::Zero)
        Start-Sleep -Milliseconds 800
        if ((Get-FileHash -LiteralPath $preferences -Algorithm SHA256).Hash -cne $firstHash) {
            throw 'Held random-theme keyboard chord changed preferences.'
        }
    } finally {
        [AniLibCaptionSmoke]::keybd_event(0x54,0,2,[UIntPtr]::Zero)
        [AniLibCaptionSmoke]::keybd_event(0x10,0,2,[UIntPtr]::Zero)
        [AniLibCaptionSmoke]::keybd_event(0x11,0,2,[UIntPtr]::Zero)
    }
    if ($first.version -ne 1 -or $first.reduce_motion -ne $before.reduce_motion -or
        [AniLibCaptionSmoke]::GetForegroundWindow() -ne $hwnd) {
        throw 'Theme changed unrelated appearance state or lost focus.'
    }
    Write-Output 'ANILIB_GPUI_RANDOM_THEME_SHORTCUT_PASS'
}

# The random-theme fixture is separate from the fixed parity capture.
# Translate only the actual debug paint bounds of our own Settings controls.
function Get-RandomThemePoint([ValidateSet('themeFilter', 'randomTheme')][string]$Kind, [bool]$Filtered) {
    $prefix = 'AniLib random theme geometry: '
    $line = Get-Content -LiteralPath $captionTrace -Tail 512 |
        Where-Object { $_.StartsWith($prefix) } | Select-Object -Last 1
    if (-not $line) { return $null }
    try { $geometry = $line.Substring($prefix.Length) | ConvertFrom-Json -ErrorAction Stop } catch { return $null }
    if ($geometry.filtered -ne $Filtered) { return $null }
    $rect = $geometry.bounds.$Kind
    $clip = $geometry.pageClip
    if (-not $rect -or -not $clip -or $geometry.viewport.Count -ne 2) { return $null }
    $client = [AniLibCaptionSmoke+RECT]::new()
    $origin = [AniLibCaptionSmoke+POINT]::new()
    if ([AniLibCaptionSmoke]::GetForegroundWindow() -ne $hwnd -or
        -not [AniLibCaptionSmoke]::GetClientRect($hwnd, [ref]$client) -or
        -not [AniLibCaptionSmoke]::ClientToScreen($hwnd, [ref]$origin)) {
        throw 'Missing owned Settings client geometry.'
    }
    $scale = [AniLibCaptionSmoke]::GetDpiForWindow($hwnd) / 96.0
    foreach ($value in @($rect.x, $rect.y, $rect.width, $rect.height, $clip.x, $clip.y, $clip.width,
                         $clip.height, $geometry.viewport[0], $geometry.viewport[1], $scale)) {
        if (-not [double]::IsFinite([double]$value)) { throw 'Invalid random-theme geometry.' }
    }
    if ($scale -le 0 -or $rect.width -le 0 -or $rect.height -le 0 -or
        [Math]::Abs($geometry.viewport[0] * $scale - $client.Right) -gt 2 -or
        [Math]::Abs($geometry.viewport[1] * $scale - $client.Bottom) -gt 2) {
        throw 'Random-theme geometry does not match the owned client.'
    }
    if ($rect.x -lt $clip.x -or $rect.y -lt $clip.y -or
        $rect.x + $rect.width -gt $clip.x + $clip.width -or
        $rect.y + $rect.height -gt $clip.y + $clip.height -or
        $rect.x -lt 0 -or $rect.y -lt 0 -or
        ($rect.x + $rect.width) * $scale -gt $client.Right -or
        ($rect.y + $rect.height) * $scale -gt $client.Bottom) { return $null }
    $point = [AniLibCaptionSmoke+POINT]::new()
    $point.X = $origin.X + [int][Math]::Round(($rect.x + $rect.width / 2) * $scale)
    $point.Y = $origin.Y + [int][Math]::Round(($rect.y + $rect.height / 2) * $scale)
    return $point
}

function Click-RandomThemeControl([string]$Kind, [bool]$Filtered) {
    Wait-Until { $null -ne (Get-RandomThemePoint $Kind $Filtered) } "Settings control $Kind is not visibly measured."
    $point = Get-RandomThemePoint $Kind $Filtered
    if ($null -eq $point) { throw 'Measured control disappeared before click.' }
    Move-ToTarget $point "Random theme $Kind"
    $confirmed = Get-RandomThemePoint $Kind $Filtered
    if ($null -eq $confirmed -or $confirmed.X -ne $point.X -or $confirmed.Y -ne $point.Y -or
        [AniLibCaptionSmoke]::GetForegroundWindow() -ne $hwnd) { throw 'Measured control or foreground changed before click.' }
    [AniLibCaptionSmoke]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
    try { Start-Sleep -Milliseconds 90 } finally {
        [AniLibCaptionSmoke]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    }
}

function Test-RandomThemeButton {
    $preferences = Join-Path $configRoot 'AniLibNative/preferences.json'
    $before = Get-Content -LiteralPath $preferences -Raw | ConvertFrom-Json
    $registry = Get-Content -LiteralPath (Join-Path $workspace 'src/ui/theme_presets.rs') -Raw
    $ids = @([regex]::Matches($registry, 'theme!\("([a-z0-9_]+)"') | ForEach-Object { $_.Groups[1].Value })
    if ($ids.Count -ne 40 -or $ids -cnotcontains $before.theme) { throw 'Unexpected theme before button.' }
    Click-RandomThemeControl 'themeFilter' $false
    # Actual ASCII key presses reduce the grid to one known theme; do not
    # inject application state or use clipboard/profile writes.
    foreach ($key in @(0x41,0x55,0x52,0x4F,0x52,0x41)) {
        [AniLibCaptionSmoke]::keybd_event($key,0,0,[UIntPtr]::Zero)
        try { Start-Sleep -Milliseconds 45 } finally {
            [AniLibCaptionSmoke]::keybd_event($key,0,2,[UIntPtr]::Zero)
        }
        Start-Sleep -Milliseconds 45
    }
    Click-RandomThemeControl 'randomTheme' $true
    Wait-Until {
        try {
            $observed = Get-Content -LiteralPath $preferences -Raw -ErrorAction Stop | ConvertFrom-Json
            $observed.theme -cne $before.theme -and $ids -ccontains $observed.theme
        } catch { $false }
    } 'Native random-theme button did not save a different registered theme.'
    $after = Get-Content -LiteralPath $preferences -Raw | ConvertFrom-Json
    if ($after.version -ne $before.version -or $after.reduce_motion -ne $before.reduce_motion -or
        [AniLibCaptionSmoke]::GetForegroundWindow() -ne $hwnd) {
        throw 'Random-theme button changed unrelated preferences or lost foreground.'
    }
    Write-Output 'ANILIB_GPUI_RANDOM_THEME_BUTTON_PASS'
}

function Click-TitleButton([int]$Inset, [string]$Label) {
    Move-ToTarget (Get-TitlePoint $Inset -FromRight) $Label
    [AniLibCaptionSmoke]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 90
    [AniLibCaptionSmoke]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
}

$captionTrace = Join-Path ([System.IO.Path]::GetTempPath()) ("anilib-caption-" + [guid]::NewGuid() + ".log")
$previousTraceFlag = $env:ANILIB_CAPTION_DIAGNOSTICS
$previousCaptureFlag = $env:ANILIB_SETTINGS_CAPTURE_ROUTE
$previousPairFlag = $env:ANILIB_SETTINGS_PAIR_CAPTURE
$previousRandomThemeFlag = $env:ANILIB_RANDOM_THEME_CAPTURE
$process = $null
try {
    $env:ANILIB_CAPTION_DIAGNOSTICS = '1'
    $env:ANILIB_SETTINGS_CAPTURE_ROUTE = if ($CaptureClientDirectory) { '1' } else { $null }
    $env:ANILIB_SETTINGS_PAIR_CAPTURE = if ($SettingsPair) { '1' } else { $null }
    $env:ANILIB_RANDOM_THEME_CAPTURE = if ($RandomTheme) { '1' } else { $null }
    $process = Start-Process -FilePath (Resolve-Path $Executable).Path -RedirectStandardError $captionTrace -PassThru
} finally {
    $env:ANILIB_CAPTION_DIAGNOSTICS = $previousTraceFlag
    $env:ANILIB_SETTINGS_CAPTURE_ROUTE = $previousCaptureFlag
    $env:ANILIB_SETTINGS_PAIR_CAPTURE = $previousPairFlag
    $env:ANILIB_RANDOM_THEME_CAPTURE = $previousRandomThemeFlag
    if ($null -eq $process -and (Test-Path -LiteralPath $captionTrace)) {
        Remove-Item -LiteralPath $captionTrace -Force
    }
}
function Get-CaptionWindow {
    # A process can own more than one top-level HWND. Use the exact window
    # where GPUI successfully installed its caption bridge, not the OS's
    # heuristic MainWindowHandle. Ownership, visibility and real pointer
    # hits are still checked independently before exercising any controls.
    if (Test-Path -LiteralPath $captionTrace) {
        foreach ($line in Get-Content -LiteralPath $captionTrace -TotalCount 64 -ErrorAction SilentlyContinue) {
            if ($line -match '^AniLib caption trace: attach hwnd=0x([0-9a-f]+) enabled=true success=true$') {
                return [IntPtr]::new([Convert]::ToInt64($Matches[1], 16))
            }
        }
    }
    return [IntPtr]::Zero
}

$priorDpi = [AniLibCaptionSmoke]::SetThreadDpiAwarenessContext([IntPtr](-4))
try {
    Wait-Until {
        $process.Refresh()
        if ($process.HasExited) { throw "AniLib exited before opening its window ($($process.ExitCode))" }
        (Get-CaptionWindow) -ne [IntPtr]::Zero
    } 'AniLib did not report the real GPUI caption window'
    $hwnd = Get-CaptionWindow
    [uint32]$windowProcess = 0
    [void][AniLibCaptionSmoke]::GetWindowThreadProcessId($hwnd, [ref]$windowProcess)
    if ($windowProcess -ne $process.Id -or -not [AniLibCaptionSmoke]::IsWindowVisible($hwnd) -or
        [AniLibCaptionSmoke]::GetAncestor($hwnd, 2) -ne $hwnd) {
        throw 'Selected HWND is not a visible top-level window of the launched AniLib process'
    }
    Write-Output ("Confirmed GPUI HWND=0x{0:x} (MainWindowHandle=0x{1:x})" -f $hwnd.ToInt64(), $process.MainWindowHandle.ToInt64())
    Raise-SmokeWindow
    Start-Sleep -Milliseconds 800

    if ($SettingsPair) {
        if ($priorDpi -eq [IntPtr]::Zero) { throw 'Per-monitor DPI context unavailable.' }
        Set-PairClientSize $process $hwnd
        $client = [AniLibCaptionSmoke+RECT]::new()
        if (-not [AniLibCaptionSmoke]::GetClientRect($hwnd,[ref]$client)) { throw 'Could not measure fixture search target.' }
        Activate-FromSearch (Get-TitlePoint ([int]($client.Right / 2)))
        Open-OwnedSettings
        # Existing real Close control, not a bypass of the GPUI caption.
        Click-TitleButton 22 'Close'
        Wait-Until { $process.Refresh(); $process.HasExited } 'Settings fixture did not close cleanly.'
        if ($process.ExitCode -ne 0) { throw 'Settings fixture exited nonzero.' }
        Assert-SettingsPairProof
        $png = Join-Path $CaptureClientDirectory 'settings-client.png'
        $receipt = Get-Content -LiteralPath (Join-Path $CaptureClientDirectory 'settings-client.json') -Raw | ConvertFrom-Json
        if ($receipt.sha256 -cne (Get-FileHash -LiteralPath $png -Algorithm SHA256).Hash.ToLowerInvariant() -or
            $receipt.revision -cne $revision) { throw 'Settings pair capture SHA or revision changed.' }
        $geometry = Get-Content -LiteralPath (Join-Path $CaptureClientDirectory 'titlebar-geometry.json') -Raw | ConvertFrom-Json
        if ($geometry.revision -cne $revision -or $geometry.pngSha256 -cne $receipt.sha256) {
            throw 'Settings pair geometry SHA or revision changed.'
        }
        $layout = Get-Content -LiteralPath (Join-Path $CaptureClientDirectory 'settings-layout-geometry.json') -Raw | ConvertFrom-Json
        if ($layout.revision -cne $revision -or $layout.pngSha256 -cne $receipt.sha256) {
            throw 'Settings pair content layout SHA or revision changed.'
        }
        Write-Output 'ANILIB_GPUI_SETTINGS_PAIR_CAPTURE_PASS'
        return
    }

    $before = Get-WindowRect
    $brand = Get-TitlePoint 34
    # Search must stay client-side; only the non-interactive title strip is caption.
    $client = [AniLibCaptionSmoke+RECT]::new()
    if (-not [AniLibCaptionSmoke]::GetClientRect($hwnd, [ref]$client)) {
        throw 'Could not verify the client width for the search hit-test'
    }
    $scale = [AniLibCaptionSmoke]::GetDpiForWindow($hwnd) / 96.0
    Activate-FromSearch (Get-TitlePoint ([int]($client.Right / $scale / 2)))
    if ($CaptureClientDirectory) { Save-OwnedClient 'caption' }
    Move-ToTarget $brand 'Drag area over the AniLib brand' 2 # HTCAPTION
    Write-Output 'Verified native caption and client search hit zones'
    $horizontal = if ($before.Left -gt 100) { -64 } else { 64 }
    [AniLibCaptionSmoke]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
    try {
        Start-Sleep -Milliseconds 160
        foreach ($step in 1..8) {
            Move-Pointer ($brand.X + $horizontal * $step / 8) ($brand.Y + 8 * $step)
            Start-Sleep -Milliseconds 65
        }
    } finally {
        [AniLibCaptionSmoke]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    }
    Wait-Until {
        $moved = Get-WindowRect
        [Math]::Abs($moved.Left - $before.Left) -ge 32 -and
        [Math]::Abs($moved.Top - $before.Top) -ge 32
    } 'Dragging the brand did not move the AniLib window'
    Write-Output 'Caption drag moved window geometry'
    # Reset geometry only after testing drag, so the Close button is not outside a
    # narrow runner desktop because of the displacement.
    if (-not [AniLibCaptionSmoke]::SetWindowPos($hwnd, [IntPtr]::Zero, $before.Left, $before.Top, 0, 0, 5)) {
        throw 'Could not reset the moved test window to its starting position'
    }

    Click-TitleButton 66 'Maximize'
    Wait-Until { [AniLibCaptionSmoke]::IsZoomed($hwnd) } 'Maximize button did not maximize'
    Click-TitleButton 66 'Restore'
    Wait-Until { -not [AniLibCaptionSmoke]::IsZoomed($hwnd) } 'Maximize button did not restore'
    Write-Output 'Caption maximize and restore changed native window state'

    Click-TitleButton 110 'Minimize'
    Wait-Until { [AniLibCaptionSmoke]::IsIconic($hwnd) } 'Minimize button did not minimize'
    [void][AniLibCaptionSmoke]::ShowWindowAsync($hwnd, 9) # Restore only to make Close clickable.
    Wait-Until { -not [AniLibCaptionSmoke]::IsIconic($hwnd) } 'Could not restore the minimized test window'
    Raise-SmokeWindow
    Write-Output 'Caption minimize changed native window state'

    if ($CaptureClientDirectory) { Open-OwnedSettings }
    if ($RandomTheme) {
        Test-RandomThemeShortcut
        Test-RandomThemeButton
        $preferences = Join-Path $configRoot 'AniLibNative/preferences.json'
        $expectedTheme = (Get-Content -LiteralPath $preferences -Raw | ConvertFrom-Json).theme
        $expectedHash = (Get-FileHash -LiteralPath $preferences -Algorithm SHA256).Hash
    }
    Click-TitleButton 22 'Close'
    Wait-Until { $process.Refresh(); $process.HasExited } 'Close button did not exit AniLib'
    if ($process.ExitCode -ne 0) { throw "AniLib exited with code $($process.ExitCode)" }
    Write-Output 'Caption close exited cleanly'

    if ($RandomTheme) {
        if ((Get-FileHash -LiteralPath $preferences -Algorithm SHA256).Hash -cne $expectedHash) {
            throw 'Closing the first process changed the saved theme preferences.'
        }
        # A fresh process must read the selected theme from the same disposable profile.
        # Keep the independently captured pre-selection frame and use a new trace.
        Get-Content -LiteralPath $captionTrace | Where-Object { $_.StartsWith('AniLib caption trace: ') } | Select-Object -First 64 | Write-Output
        Remove-Item -LiteralPath $captionTrace -Force
        $captionTrace = Join-Path ([IO.Path]::GetTempPath()) ("anilib-theme-reopen-" + [guid]::NewGuid() + ".log")
        try {
            $env:ANILIB_CAPTION_DIAGNOSTICS = '1'
            $env:ANILIB_SETTINGS_CAPTURE_ROUTE = '1'
            $env:ANILIB_SETTINGS_PAIR_CAPTURE = $null
            $process = Start-Process -FilePath (Resolve-Path $Executable).Path -RedirectStandardError $captionTrace -PassThru
        } finally {
            $env:ANILIB_CAPTION_DIAGNOSTICS = $previousTraceFlag
            $env:ANILIB_SETTINGS_CAPTURE_ROUTE = $previousCaptureFlag
            $env:ANILIB_SETTINGS_PAIR_CAPTURE = $previousPairFlag
        }
        Wait-Until {
            $process.Refresh()
            if ($process.HasExited) { throw 'Reopened AniLib exited before displaying a window.' }
            (Get-CaptionWindow) -ne [IntPtr]::Zero
        } 'Reopened AniLib did not report a GPUI caption window.'
        $hwnd = Get-CaptionWindow
        [uint32]$reopenedOwner = 0
        [void][AniLibCaptionSmoke]::GetWindowThreadProcessId($hwnd, [ref]$reopenedOwner)
        if ($reopenedOwner -ne $process.Id -or -not [AniLibCaptionSmoke]::IsWindowVisible($hwnd) -or
            [AniLibCaptionSmoke]::GetAncestor($hwnd, 2) -ne $hwnd) {
            throw 'Reopened window does not belong to the newly launched process.'
        }
        Raise-SmokeWindow
        Start-Sleep -Milliseconds 800
        $client = [AniLibCaptionSmoke+RECT]::new()
        if (-not [AniLibCaptionSmoke]::GetClientRect($hwnd, [ref]$client)) { throw 'Missing reopened client width.' }
        $scale = [AniLibCaptionSmoke]::GetDpiForWindow($hwnd) / 96.0
        Activate-FromSearch (Get-TitlePoint ([int]($client.Right / $scale / 2)))
        Open-OwnedSettings 'settings-reopen'
        $attested = @(Get-Content -LiteralPath $captionTrace | Where-Object { $_.StartsWith('AniLib capture theme: ') })
        if ($attested.Count -ne 1 -or $attested[0] -cne "AniLib capture theme: $expectedTheme" -or
            (Get-FileHash -LiteralPath $preferences -Algorithm SHA256).Hash -cne $expectedHash) {
            throw 'Reopened native Settings did not load the selected theme without rewriting preferences.'
        }
        Click-TitleButton 22 'Close'
        Wait-Until { $process.Refresh(); $process.HasExited } 'Reopened Settings did not close cleanly.'
        if ($process.ExitCode -ne 0 -or (Get-FileHash -LiteralPath $preferences -Algorithm SHA256).Hash -cne $expectedHash) {
            throw 'Reopened process failed or changed saved preferences.'
        }
        Write-Output 'ANILIB_GPUI_RANDOM_THEME_REOPEN_PASS'
    }
} finally {
    [AniLibCaptionSmoke]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    if ($priorDpi -ne [IntPtr]::Zero) { [void][AniLibCaptionSmoke]::SetThreadDpiAwarenessContext($priorDpi) }
    if (-not $process.HasExited) {
        Stop-Process -Id $process.Id -Force
        [void]$process.WaitForExit(3000)
    }
    if (Test-Path -LiteralPath $captionTrace) {
        try {
            Get-Content -LiteralPath $captionTrace |
                Where-Object { $_.StartsWith('AniLib caption trace: ') } |
                Select-Object -First 64 |
                Write-Output
        } finally {
            Remove-Item -LiteralPath $captionTrace -Force
        }
    }
}
