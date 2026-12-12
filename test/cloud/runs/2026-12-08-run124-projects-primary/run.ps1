param([switch]$Build)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '../../../..')).Path
$previousHome = $env:CLUAIZ_HOME
$testHome = Join-Path $env:TEMP ('cluaiz-project-parity-' + [guid]::NewGuid().ToString('N'))
try {
    $env:CLUAIZ_HOME = $testHome
    Push-Location $repo
    cargo test -p cluaiz-agents --lib workspace:: -- --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'Workspace tests failed' }
    cargo test -p cluaiz-agents --lib memory:: -- --nocapture --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'Memory tests failed' }
    cargo test -p cluaiz-api --lib cep::methods::workspace::tests:: -- --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'Workspace API guard test failed' }
    cargo test -p cluaiz-api --lib handlers::chat::agent_tool::tests:: -- --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'Agent depth tests failed' }
    if ($Build) { cargo build -p cmd; if ($LASTEXITCODE -ne 0) { throw 'Build failed' } }
} finally {
    Pop-Location
    $env:CLUAIZ_HOME = $previousHome
}
