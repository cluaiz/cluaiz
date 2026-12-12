$ErrorActionPreference = 'Stop'
$previousAgentTestHome = $env:CLUAIZ_HOME
$env:CLUAIZ_HOME = Join-Path $env:TEMP ('cluaiz-agents-primary-' + [guid]::NewGuid().ToString('N'))
try {
    cargo test -p cluaiz-agents --lib memory:: -- --nocapture --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw "Memory tests failed: $LASTEXITCODE" }
    cargo build -p cmd
    if ($LASTEXITCODE -ne 0) { throw "Engine build failed: $LASTEXITCODE" }
} finally {
    $env:CLUAIZ_HOME = $previousAgentTestHome
}
