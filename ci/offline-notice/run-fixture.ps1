[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Executable,
      [Parameter(Mandatory=$true)][string]$Probe)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
  throw 'This fixture only runs on an isolated GitHub-hosted Windows runner.'
}
$exe = (Resolve-Path -LiteralPath $Executable).Path
$probePath = (Resolve-Path -LiteralPath $Probe).Path
if ([IO.Path]::GetFileName($exe) -ne 'anilib-offline-notice-proof.exe') { throw 'Wrong fixture binary.' }
$profile = Join-Path $env:RUNNER_TEMP ('anilib-offline-notice-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $profile | Out-Null
$app = $null
$listener = $null
$oldDirectory = $env:WEBVIEW2_USER_DATA_FOLDER
$oldArgs = $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS
try {
  $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
  $listener.Start()
  $port = $listener.LocalEndpoint.Port
  if ($port -le 1024) { throw 'Rejected non-ephemeral port.' }
  $listener.Stop()
  $listener = $null
  $env:WEBVIEW2_USER_DATA_FOLDER = $profile
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-address=127.0.0.1 --remote-debugging-port=$port"
  $app = Start-Process -FilePath $exe -WorkingDirectory $profile -PassThru
  $deadline = [DateTime]::UtcNow.AddSeconds(35)
  do {
    $app.Refresh()
    if ($app.HasExited) { throw "Fixture exited before verification: $($app.ExitCode)" }
    $endpoint = @(Get-NetTCPConnection -State Listen -LocalPort $port -ErrorAction SilentlyContinue)
    if ($endpoint.Count -gt 0) { break }
    Start-Sleep -Milliseconds 250
  } while ([DateTime]::UtcNow -lt $deadline)
  if ($endpoint.Count -ne 1 -or $endpoint[0].LocalAddress -ne '127.0.0.1') { throw 'No unique loopback inspector.' }
  $owner = Get-CimInstance Win32_Process -Filter "ProcessId = $($endpoint[0].OwningProcess)"
  if (-not $owner -or $owner.Name -ne 'msedgewebview2.exe' -or -not $owner.CommandLine -or
      $owner.CommandLine.IndexOf($profile, [StringComparison]::OrdinalIgnoreCase) -lt 0) {
    throw 'Inspector is not owned by the unique fixture profile.'
  }
  $portArg = $port.ToString([Globalization.CultureInfo]::InvariantCulture)
  & node $probePath $portArg
  if ($LASTEXITCODE -ne 0) { throw 'Native notice fixture probe failed.' }
} finally {
  if ($null -ne $listener) { $listener.Stop() }
  $env:WEBVIEW2_USER_DATA_FOLDER = $oldDirectory
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $oldArgs
  if ($null -ne $app) {
    $app.Refresh()
    if (-not $app.HasExited) {
      & taskkill.exe /PID ($app.Id.ToString()) /T /F | Out-Null
      if (-not $app.WaitForExit(10000)) { throw 'Fixture process did not exit.' }
    }
    $app.Dispose()
  }
  for ($attempt = 0; $attempt -lt 20 -and (Test-Path -LiteralPath $profile); $attempt++) {
    try { Remove-Item -LiteralPath $profile -Recurse -Force -ErrorAction Stop }
    catch { Start-Sleep -Milliseconds 200 }
  }
  if (Test-Path -LiteralPath $profile) { throw 'Fixture profile was not cleaned up.' }
}
Write-Output 'ANILIB_NATIVE_OFFLINE_NOTICE_PASS'
