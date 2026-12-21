param(
    [Parameter(Mandatory=$true)][string]$Engine,
    [Parameter(Mandatory=$true)][string]$Tools,
    [Parameter(Mandatory=$true)][string]$Results
)
# Compile only these small modules against an existing cache. Never invoke Cargo.
$ErrorActionPreference = 'Stop'
$engineRoot = (Resolve-Path -LiteralPath $Engine).Path
$toolsRoot = (Resolve-Path -LiteralPath $Tools).Path
if (Test-Path -LiteralPath $Results) { throw 'Use a fresh results directory' }
$dependencyRoot = Join-Path $engineRoot 'target/debug/deps'
$serdeLibrary = Get-ChildItem -LiteralPath $dependencyRoot -Filter '*serde_json*.rlib' |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $serdeLibrary) { throw 'Cached serde_json is required; no dependency build is allowed here' }
$null = New-Item -ItemType Directory -Path $Results
$resultRoot = (Resolve-Path -LiteralPath $Results).Path
$binaryRoot = Join-Path $engineRoot '.agent/backups/local040-light-tests'
$null = New-Item -ItemType Directory -Force -Path $binaryRoot
$redactor = Join-Path $engineRoot 'test/cloud/remote/web_api040/redact.cjs'
(& rustc --version) | Set-Content -Encoding utf8 -LiteralPath (Join-Path $resultRoot 'compiler.txt')
Get-FileHash -LiteralPath $serdeLibrary.FullName -Algorithm SHA256 |
    Select-Object @{n='input';e={$serdeLibrary.Name}},Hash |
    ConvertTo-Json | Set-Content -Encoding utf8 -LiteralPath (Join-Path $resultRoot 'cached-library.json')
$cases = @(
    @{name='csv'; source=(Join-Path $toolsRoot 'plugins/web-search/src/csv.rs')},
    @{name='permissions'; source=(Join-Path $engineRoot 'automation/core/src/permissions.rs')},
    @{name='schema'; source=(Join-Path $engineRoot 'test/cloud/runs/2026-12-21-run154-local-acceptance/scripts/schema-wrapper.rs')}
)
foreach ($case in $cases) {
    $binary = Join-Path $binaryRoot ($case.name + '-tests.exe')
    $buildLog = Join-Path $resultRoot ($case.name + '-build.log')
    & rustc --edition=2021 --test $case.source --extern "serde_json=$($serdeLibrary.FullName)" `
        -L "dependency=$dependencyRoot" -o $binary 2>&1 | Out-File -Encoding utf8 -LiteralPath $buildLog
    $buildExit = $LASTEXITCODE
    & node $redactor $buildLog $engineRoot $toolsRoot
    if ($buildExit -ne 0) { throw "$($case.name) compile failed; no fallback or dependency rebuild" }
    $testLog = Join-Path $resultRoot ($case.name + '-tests.log')
    & $binary --nocapture 2>&1 | Out-File -Encoding utf8 -LiteralPath $testLog
    $testExit = $LASTEXITCODE
    & node $redactor $testLog $engineRoot $toolsRoot
    Get-FileHash -LiteralPath $case.source -Algorithm SHA256 |
        Select-Object @{n='input';e={$case.name}},Hash |
        ConvertTo-Json | Set-Content -Encoding utf8 -LiteralPath (Join-Path $resultRoot ($case.name + '-source.json'))
    if ($testExit -ne 0) { throw "$($case.name) tests failed" }
    Write-Output "$($case.name): exit 0"
}
