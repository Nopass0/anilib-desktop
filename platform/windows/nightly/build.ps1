# Run from the repository root with the x64 MSVC Rust target and NSIS installed.
[CmdletBinding()]
param([Parameter(Mandatory)][string] $SourceCommit)
$ErrorActionPreference = 'Stop'
$root = (Get-Location).Path
$target = 'x86_64-pc-windows-msvc'
$version = '{0}-nightly.{1}' -f ((Get-Content Cargo.toml |
    Select-String '^version = "([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value),
    $SourceCommit.Substring(0, 7)

cargo build --release --locked --target $target --bin anilib-native
if ($LASTEXITCODE -ne 0) { throw 'MSVC release build failed' }

$exe = (Resolve-Path "target/$target/release/anilib-native.exe").Path
$bytes = [IO.File]::ReadAllBytes($exe)
$peOffset = [BitConverter]::ToInt32($bytes, 0x3c)
if ([BitConverter]::ToUInt16($bytes, 0) -ne 0x5a4d -or
    [BitConverter]::ToUInt32($bytes, $peOffset) -ne 0x4550 -or
    [BitConverter]::ToUInt16($bytes, $peOffset + 4) -ne 0x8664) {
    throw 'The executable is not an x64 PE'
}

$mt = Get-ChildItem "${env:ProgramFiles(x86)}/Windows Kits/10/bin" -Filter mt.exe -Recurse |
    Where-Object { $_.Directory.Name -eq 'x64' } | Sort-Object FullName -Descending | Select-Object -First 1
if (-not $mt) { throw 'Windows SDK mt.exe not found' }
$manifestFile = Join-Path $root 'target/anilib-nightly.manifest'
& $mt.FullName '-nologo' "-inputresource:$exe;#1" "-out:$manifestFile"
if ($LASTEXITCODE -ne 0) { throw 'Unable to extract the executable manifest' }
[xml] $manifest = Get-Content -Raw $manifestFile
$commonControls = $manifest.SelectNodes("//*[local-name()='assemblyIdentity']") |
    Where-Object { $_.GetAttribute('name') -eq 'Microsoft.Windows.Common-Controls' -and $_.GetAttribute('version') -eq '6.0.0.0' }
if (-not $commonControls) { throw 'Embedded Common Controls version 6 is missing' }

$nsis = Get-Command makensis.exe -ErrorAction SilentlyContinue
$compiler = if ($nsis) { $nsis.Source } else { "${env:ProgramFiles(x86)}/NSIS/makensis.exe" }
if (-not (Test-Path -LiteralPath $compiler)) { throw 'NSIS compiler not found' }

$out = (New-Item -ItemType Directory -Force -Path 'dist/ani-nightly').FullName
$setup = Join-Path $out "AniLib-GPUI-$version-x64-setup.exe"
$portable = Join-Path $out "AniLib-GPUI-$version-x64-portable.exe"
Copy-Item -LiteralPath $exe -Destination $portable
$nightlyIcon = (Resolve-Path 'platform/windows/nightly/anilib-nightly.ico').Path
& $compiler '/V3' '/WX' "/DNIGHTLY_ICON=$nightlyIcon" "/DAPP_EXE=$exe" "/DOUTFILE=$setup" "/DAPP_VERSION=$version" 'platform/windows/nightly/installer.nsi'
if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $setup)) { throw 'NSIS failed to create the installer' }

$installDir = Join-Path $env:LOCALAPPDATA 'Programs/AniLib GPUI Nightly'
$arp = 'HKCU:/Software/Microsoft/Windows/CurrentVersion/Uninstall/AniLibGPUI-Nightly'
$nativeKey = 'HKCU:/Software/AniLib/GPUI Nightly'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'AniLib GPUI Nightly/AniLib GPUI Nightly.lnk'
if ((Test-Path -LiteralPath $installDir) -or (Test-Path -LiteralPath $arp) -or (Test-Path -LiteralPath $nativeKey) -or (Test-Path -LiteralPath $shortcut)) {
    throw 'Installer smoke test needs a fresh Windows account'
}
$install = Start-Process -FilePath $setup -ArgumentList '/S' -WindowStyle Hidden -PassThru -Wait
if ($install.ExitCode -ne 0) { throw "Silent install failed: $($install.ExitCode)" }

$installedExe = Join-Path $installDir 'AniLib-GPUI-Nightly.exe'
$uninstaller = Join-Path $installDir 'Uninstall.exe'
$installedIcon = Join-Path $installDir 'anilib-nightly.ico'
$display = Get-ItemProperty -LiteralPath $arp
if ($display.DisplayName -ne 'AniLib GPUI Nightly' -or $display.InstallLocation -ne $installDir -or
    -not (Test-Path -LiteralPath $installedIcon) -or
    -not (Test-Path -LiteralPath $shortcut) -or -not (Test-Path -LiteralPath $uninstaller) -or
    (Get-FileHash -LiteralPath $installedExe -Algorithm SHA256).Hash -ne
        (Get-FileHash -LiteralPath $portable -Algorithm SHA256).Hash) {
    throw 'Installed program, shortcut or registry identity differs from the nightly package'
}

$remove = Start-Process -FilePath $uninstaller -ArgumentList '/S' -WindowStyle Hidden -PassThru -Wait
if ($remove.ExitCode -ne 0) { throw "Silent uninstall failed: $($remove.ExitCode)" }
# NSIS may copy its uninstaller to a temporary file before it removes the original.
for ($i = 0; $i -lt 45 -and (Test-Path -LiteralPath $uninstaller); $i++) { Start-Sleep -Seconds 1 }
foreach ($item in @($installedExe, $installedIcon, $shortcut, $arp, $nativeKey, $uninstaller)) {
    if (Test-Path -LiteralPath $item) { throw "Uninstall did not remove its own item: $item" }
}

$checksumLines = foreach ($artifact in @($setup, $portable)) {
    $sha = (Get-FileHash -LiteralPath $artifact -Algorithm SHA256).Hash.ToLowerInvariant()
    '{0}  {1}' -f $sha, (Split-Path -Leaf $artifact)
}
$checksumLines | Set-Content -Encoding ascii (Join-Path $out 'SHA256SUMS.txt')
@("source_commit=$SourceCommit", "target=$target", 'package=gpui-nightly-nsis-per-user',
  'win32_manifest=common-controls-v6', 'installer_smoke=silent-install-and-uninstall') |
    Set-Content -Encoding ascii (Join-Path $out 'BUILD-INFO.txt')
