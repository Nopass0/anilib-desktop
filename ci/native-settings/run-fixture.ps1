[CmdletBinding()]
param([switch]$CaptureSettings)
$ErrorActionPreference = 'Stop'
if (-not $IsWindows -or $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows' -or
    $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
  throw 'The native Settings fixture requires an isolated GitHub-hosted Windows runner.'
}
if ($CaptureSettings) { . (Join-Path $PSScriptRoot 'capture-settings.ps1') }
$workspace = (Resolve-Path -LiteralPath $env:GITHUB_WORKSPACE).Path
$expectedExe = [IO.Path]::GetFullPath((Join-Path $workspace 'src-tauri/target/release/anilib-desktop.exe'))
$productionExe = (Resolve-Path -LiteralPath $expectedExe).Path
if ($productionExe -ne $expectedExe -or ((Get-Item -LiteralPath $productionExe).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
  throw 'Expected the locally built desktop EXE, not a linked executable.'
}
$probe = Join-Path $PSScriptRoot 'probe.mjs'
$root = Join-Path (Resolve-Path -LiteralPath $env:RUNNER_TEMP).Path ('anilib-native-settings-' + [Guid]::NewGuid().ToString('N'))
$downloads = Join-Path $root 'downloads'
$identifier = 'org.anilib.desktop.settings-fixture.' + [Guid]::NewGuid().ToString('N')
$ownedAppDirectories = [Collections.Generic.List[string]]::new()
$keys = @('WEBVIEW2_USER_DATA_FOLDER','WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS',
          'HTTP_PROXY','HTTPS_PROXY','ALL_PROXY','NO_PROXY')
$prior = @{}
foreach ($key in $keys) { $prior[$key] = [Environment]::GetEnvironmentVariable($key, 'Process') }
$proxy = $null

function New-FixtureAppDirectory([Environment+SpecialFolder]$Folder) {
  # Tauri follows Windows Known Folders, not these variables in its process environment.
  $parent = [Environment]::GetFolderPath($Folder)
  if (-not $parent -or -not (Test-Path -LiteralPath $parent -PathType Container)) {
    throw 'The expected Windows Known Folder is unavailable.'
  }
  $path = Join-Path $parent $identifier
  if (-not $ownedAppDirectories.Contains($path)) {
    if (Test-Path -LiteralPath $path) { throw 'The fixture app directory already exists.' }
    $null = New-Item -ItemType Directory -Path $path
    $ownedAppDirectories.Add($path)
  }
  return $path
}

function Build-FixtureBinary {
  # Keep the routine native build on the release identifier. Only this unbundled
  # test executable receives a fresh identifier, and the original bytes are restored.
  $override = Join-Path $root 'tauri-fixture.json'
  $testBinary = Join-Path $root 'anilib-desktop-fixture.exe'
  $backup = Join-Path $root 'baseline.exe'
  $productionHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $productionExe).Hash
  Copy-Item -LiteralPath $productionExe -Destination $backup
  [IO.File]::WriteAllText($override, (@{ identifier = $identifier } | ConvertTo-Json -Compress),
                          [Text.UTF8Encoding]::new($false))
  Push-Location -LiteralPath $workspace
  try {
    $buildArgs = @('run', 'tauri', '--', 'build', '--no-bundle', '--config', $override, '--', '--locked')
    & npm @buildArgs | Out-Host
    if ($LASTEXITCODE -ne 0) { throw 'The isolated Tauri fixture build failed.' }
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $productionExe).Hash -eq $productionHash) {
      throw 'Refusing to run the unchanged production-identifier binary in the fixture.'
    }
    Copy-Item -LiteralPath $productionExe -Destination $testBinary
  } finally {
    Pop-Location
    Copy-Item -LiteralPath $backup -Destination $productionExe -Force
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $productionExe).Hash -ne $productionHash) {
      throw 'The baseline executable was not restored exactly.'
    }
  }
  return $testBinary
}

function Find-Inspector([int]$Port, [int]$AppId, [string]$Profile) {
  $deadline = [DateTime]::UtcNow.AddSeconds(35)
  do {
    $null = Get-Process -Id $AppId -ErrorAction Stop
    $listen = @(Get-NetTCPConnection -State Listen -LocalPort $Port -ErrorAction SilentlyContinue)
    if ($listen.Count -ne 0) { break }
    Start-Sleep -Milliseconds 200
  } while ([DateTime]::UtcNow -lt $deadline)
  if ($listen.Count -ne 1 -or $listen[0].LocalAddress -ne '127.0.0.1') {
    throw 'No unique IPv4 loopback inspector.'
  }
  $owner = Get-CimInstance Win32_Process -Filter "ProcessId = $($listen[0].OwningProcess)"
  if (-not $owner -or $owner.Name -ne 'msedgewebview2.exe' -or -not $owner.CommandLine -or
      $owner.CommandLine.IndexOf($Profile, [StringComparison]::OrdinalIgnoreCase) -lt 0) {
    throw 'Inspector is not owned by the disposable WebView2 profile.'
  }
  $parent = [int]$owner.ParentProcessId
  for ($depth = 0; $depth -lt 8 -and $parent -gt 0; $depth++) {
    if ($parent -eq $AppId) { return }
    $ancestor = Get-CimInstance Win32_Process -Filter "ProcessId = $parent"
    if (-not $ancestor) { break }
    $parent = [int]$ancestor.ParentProcessId
  }
  throw 'Inspector is not a descendant of the launched app.'
}

function Get-EditedSettingsFlags([string]$ConfigPath, [string]$ExpectedDirectory) {
  # Parse only the synthetic profile. A transient partial write is not
  # success; never echo the file, details of a parse error, or a path.
  $saved = $null
  try { $saved = Get-Content -LiteralPath $ConfigPath -Raw | ConvertFrom-Json -AsHashtable }
  catch { }
  return [ordered]@{
    readable = ($saved -is [System.Collections.IDictionary])
    connections = (($saved.connections -is [int] -or $saved.connections -is [long]) -and $saved.connections -eq 7)
    theme = ($saved.theme -ceq 'warm')
    downloads = ($saved.downloadsDir -ceq $ExpectedDirectory)
    reduceMotion = ($saved.reduceMotion -is [bool] -and $saved.reduceMotion)
    animations = ($saved.animations -ceq 'none')
    cacheLimitGb = (($saved.cacheLimitGb -is [int] -or $saved.cacheLimitGb -is [long]) -and $saved.cacheLimitGb -eq 17)
    seekStep = (($saved.seekStep -is [int] -or $saved.seekStep -is [long]) -and $saved.seekStep -eq 13)
    onboarding = ($saved.onboardingCompleted -is [bool] -and $saved.onboardingCompleted)
  }
}

function Wait-EditedSettings([string]$ConfigPath, [string]$ExpectedDirectory,
                             [ValidateRange(100, 10000)][int]$TimeoutMs = 8000) {
  $timer = [Diagnostics.Stopwatch]::StartNew()
  do {
    $flags = Get-EditedSettingsFlags $ConfigPath $ExpectedDirectory
    if ($false -notin $flags.Values) { return }
    Start-Sleep -Milliseconds 100
  } while ($timer.ElapsedMilliseconds -lt $TimeoutMs)
  $summary = $flags | ConvertTo-Json -Compress
  throw "Settings did not persist the edit and retain independent values: $summary"
}

function Run-Phase([string]$Phase, [string]$ConfigPath, [string]$ExpectedDirectory) {
  $profile = Join-Path $root ('webview-' + $Phase)
  New-Item -ItemType Directory -Path $profile | Out-Null
  $lease = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
  $app = $null
  try {
    $lease.Start()
    $port = $lease.LocalEndpoint.Port
    if ($port -le 1024) { throw 'Rejected non-ephemeral inspector port.' }
    $lease.Stop()
    $lease = $null
    $env:WEBVIEW2_USER_DATA_FOLDER = $profile
    $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-address=127.0.0.1 --remote-debugging-port=$port --disable-background-networking --proxy-server=$loopbackProxy --proxy-bypass-list=tauri.localhost;ipc.localhost;localhost;127.0.0.1"
    $app = Start-Process -FilePath $exe -WorkingDirectory $root -PassThru
    Find-Inspector -Port $port -AppId $app.Id -Profile $profile
    $app.Refresh()
    if ($app.HasExited -or $app.MainWindowHandle -eq [IntPtr]::Zero) {
      if (-not $app.WaitForInputIdle(5000)) { throw 'Native window is not ready.' }
      $app.Refresh()
    }
    if ($app.HasExited -or $app.MainWindowHandle -eq [IntPtr]::Zero) {
      throw 'The launched process has no native window.'
    }
    if ($Phase -eq 'capture') { Set-PairClientSize $app }
    $portArg = $port.ToString([Globalization.CultureInfo]::InvariantCulture)
    if ($Phase -eq 'capture') {
      $beforeGeometry = Join-Path $root 'titlebar-before.json'
      $afterGeometry = Join-Path $root 'titlebar-after.json'
      $beforeLayout = Join-Path $root 'settings-layout-before.json'
      $afterLayout = Join-Path $root 'settings-layout-after.json'
      & node $probe $portArg $Phase $beforeGeometry $beforeLayout
    } else {
      & node $probe $portArg $Phase
    }
    if ($LASTEXITCODE -ne 0) { throw "Native Settings phase failed: $Phase" }
    if ($Phase -eq 'capture') {
      Save-PairClient $app $captureDir $revision
      & node $probe $portArg 'capture-check' $afterGeometry $afterLayout
      if ($LASTEXITCODE -ne 0) { throw 'Post-capture owned Settings proof failed.' }
      & node (Join-Path $PSScriptRoot 'titlebar-geometry.mjs') $beforeGeometry $afterGeometry $captureDir $revision
      if ($LASTEXITCODE -ne 0) { throw 'Native titlebar geometry receipt failed.' }
      & node (Join-Path $PSScriptRoot 'settings-layout-geometry.mjs') $beforeLayout $afterLayout $captureDir $revision
      if ($LASTEXITCODE -ne 0) { throw 'Native Settings layout geometry receipt failed.' }
      & node $probe $portArg 'navigation' (Join-Path $captureDir 'settings-navigation.json')
      if ($LASTEXITCODE -ne 0) { throw 'Native Settings navigation receipt failed.' }
    }
    if ($Phase -eq 'edit') {
      # The frontend renders optimistically and debounces its backend write.
      # Require the real file to settle while the edited app is still alive.
      Wait-EditedSettings $ConfigPath $ExpectedDirectory
      Write-Output 'ANILIB_NATIVE_SETTINGS_DISK_EDIT_7'
    }
    if (-not $app.CloseMainWindow() -or -not $app.WaitForExit(15000)) {
      throw "Native app did not close cleanly: $Phase"
    }
    if ($app.ExitCode -ne 0) { throw "Native app exited nonzero: $Phase" }
  } finally {
    if ($null -ne $lease) { $lease.Stop() }
    if ($null -ne $app) {
      $app.Refresh()
      if (-not $app.HasExited) {
        & taskkill.exe /PID $app.Id /T /F | Out-Null
        if (-not $app.WaitForExit(8000)) { throw 'Disposable app did not exit.' }
      }
      $app.Dispose()
    }
  }
}

try {
  New-Item -ItemType Directory -Path $root | Out-Null
  $exe = Build-FixtureBinary
  $configDirectory = New-FixtureAppDirectory -Folder ApplicationData
  $null = New-FixtureAppDirectory -Folder LocalApplicationData
  $null = New-Item -ItemType Directory -Path $downloads
  $config = Join-Path $configDirectory 'settings.json'
  # This is an already-configured, logged-out profile. First-run onboarding is
  # covered separately and would intentionally overlay the navigation rail.
  $seed = @{ connections = 3; theme = 'warm'; reduceMotion = $true; downloadsDir = $downloads;
             animations = 'none'; cacheLimitGb = 17; seekStep = 13; onboardingCompleted = $true }
  [IO.File]::WriteAllText($config, ($seed | ConvertTo-Json -Compress), [Text.UTF8Encoding]::new($false))
  $proxy = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
  $proxy.Start()
  $loopbackProxy = "http://127.0.0.1:$($proxy.LocalEndpoint.Port)"
  $env:HTTP_PROXY = $loopbackProxy
  $env:HTTPS_PROXY = $loopbackProxy
  $env:ALL_PROXY = $loopbackProxy
  $env:NO_PROXY = '127.0.0.1,localhost,tauri.localhost,ipc.localhost'
  if ($CaptureSettings) {
    $revision = (& git -C $workspace rev-parse HEAD)
    if ($LASTEXITCODE -ne 0 -or $revision -cnotmatch '^[0-9a-f]{40}$' -or
        $revision -cne $env:GITHUB_SHA -or $env:ImageOS -cne 'win22') {
      throw 'Expected exact Windows-2022 CI checkout.'
    }
    $captureDir = Join-Path $root 'settings-pair'
    $captureOutput = Join-Path (Resolve-Path -LiteralPath $env:RUNNER_TEMP).Path 'anilib-tauri-settings-pair'
    if (Test-Path -LiteralPath $captureOutput) { throw 'A capture output already exists.' }
    $seedHash = (Get-FileHash -LiteralPath $config -Algorithm SHA256).Hash
    $seedStamp = (Get-Item -LiteralPath $config).LastWriteTimeUtc.Ticks
    Run-Phase -Phase 'capture'
    if ((Get-FileHash -LiteralPath $config -Algorithm SHA256).Hash -ne $seedHash -or
        (Get-Item -LiteralPath $config).LastWriteTimeUtc.Ticks -ne $seedStamp -or
        (Test-Path -LiteralPath (Join-Path $configDirectory 'auth.json'))) {
      throw 'Read-only capture changed fixture settings or created authentication.'
    }
  }
  Run-Phase -Phase 'edit' -ConfigPath $config -ExpectedDirectory $downloads
  $afterClose = Get-EditedSettingsFlags $config $downloads
  if ($false -in $afterClose.Values) {
    throw 'Closing the disposable app changed the verified settings.'
  }
  $editedHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $config).Hash
  $editedStamp = (Get-Item -LiteralPath $config).LastWriteTimeUtc.Ticks
  Run-Phase -Phase 'reopen'
  if ((Get-FileHash -Algorithm SHA256 -LiteralPath $config).Hash -ne $editedHash -or
      (Get-Item -LiteralPath $config).LastWriteTimeUtc.Ticks -ne $editedStamp) {
    throw 'Reopening Settings rewrote the saved file without input.'
  }
  if (Test-Path -LiteralPath (Join-Path $configDirectory 'auth.json')) {
    throw 'This logged-out test must not create an authentication file.'
  }
  if ($CaptureSettings) {
    if (Test-Path -LiteralPath $captureOutput) { throw 'A capture output appeared unexpectedly.' }
    Move-Item -LiteralPath $captureDir -Destination $captureOutput
    Write-Output 'ANILIB_TAURI_SETTINGS_PAIR_CAPTURE_PASS'
  }
} finally {
  if ($null -ne $proxy) { $proxy.Stop() }
  foreach ($key in $keys) { [Environment]::SetEnvironmentVariable($key, $prior[$key], 'Process') }
  foreach ($directory in $ownedAppDirectories) {
    if (Test-Path -LiteralPath $directory) {
      $item = Get-Item -LiteralPath $directory
      if ($item.Name -cne $identifier -or -not $item.PSIsContainer -or
          ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Refusing to clean an unexpected fixture app directory.'
      }
      for ($attempt = 0; $attempt -lt 20 -and (Test-Path -LiteralPath $directory); $attempt++) {
        try { Remove-Item -LiteralPath $directory -Recurse -Force -ErrorAction Stop }
        catch { Start-Sleep -Milliseconds 200 }
      }
      if (Test-Path -LiteralPath $directory) { throw 'Fixture app directory was not cleaned up.' }
    }
  }
  for ($attempt = 0; $attempt -lt 20 -and (Test-Path -LiteralPath $root); $attempt++) {
    try { Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction Stop }
    catch { Start-Sleep -Milliseconds 200 }
  }
  if (Test-Path -LiteralPath $root) { throw 'Disposable settings profile was not cleaned up.' }
}
Write-Output 'ANILIB_NATIVE_SETTINGS_RESTART_PASS'
