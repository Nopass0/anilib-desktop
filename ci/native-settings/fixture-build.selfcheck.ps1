[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$tokens = $null
$errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile(
  (Join-Path $PSScriptRoot 'run-fixture.ps1'), [ref]$tokens, [ref]$errors)
if ($errors.Count -ne 0) { throw 'The Settings runner has invalid PowerShell syntax.' }
$builder = @($ast.FindAll({
  param($node)
  $node -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq 'Build-FixtureBinary'
}, $true))
if ($builder.Count -ne 1) { throw 'Expected exactly one fixture binary builder.' }
# Only exercise the build helper: no process, registry, app-data folder or Tauri launch.
. ([ScriptBlock]::Create($builder[0].Extent.Text))
$root = Join-Path ([IO.Path]::GetTempPath()) ('anilib-fixture-builder-test-' + [Guid]::NewGuid().ToString('N'))
$workspace = $root
$productionExe = Join-Path $root 'anilib-desktop.exe'
$identifier = 'org.anilib.desktop.settings-fixture.' + [Guid]::NewGuid().ToString('N')
$stale = $false
function npm {
  $expected = @('run','tauri','--','build','--no-bundle','--config')
  for ($n = 0; $n -lt $expected.Count; $n++) {
    if ($args[$n] -cne $expected[$n]) { throw 'The fixture did not invoke an unbundled build with an overlay.' }
  }
  if ($args.Count -ne 9 -or $args[7] -cne '--' -or $args[8] -cne '--locked') {
    throw 'The fixture must preserve the lockfile requirement.'
  }
  $overlay = Get-Content -LiteralPath $args[6] -Raw | ConvertFrom-Json -AsHashtable
  if ($overlay.Count -ne 1 -or $overlay.identifier -cne $identifier) {
    throw 'The test build config must change only to the isolated identifier.'
  }
  if (-not $stale) { [IO.File]::WriteAllText($productionExe, 'different-fixture-bytes') }
  $global:LASTEXITCODE = 0
}
try {
  $null = New-Item -ItemType Directory -Path $root
  [IO.File]::WriteAllText($productionExe, 'baseline-bytes')
  $binary = Build-FixtureBinary
  if ([IO.File]::ReadAllText($binary) -cne 'different-fixture-bytes' -or
      [IO.File]::ReadAllText($productionExe) -cne 'baseline-bytes') {
    throw 'The isolated output or restored baseline has unexpected bytes.'
  }
  $stale = $true
  $rejected = $false
  try { $null = Build-FixtureBinary }
  catch {
    if ($_.Exception.Message -notlike 'Refusing to run the unchanged*') { throw }
    $rejected = $true
  }
  if (-not $rejected -or [IO.File]::ReadAllText($productionExe) -cne 'baseline-bytes') {
    throw 'The stale build should be rejected without touching the baseline bytes.'
  }
} finally {
  if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root -Recurse -Force }
}
Write-Output 'ANILIB_NATIVE_FIXTURE_BUILDER_SELFCHECK_PASS'
