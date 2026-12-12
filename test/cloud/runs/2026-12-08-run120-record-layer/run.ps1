param([switch]$Build)
$ErrorActionPreference = 'Stop'
$savedHome = $env:CLUAIZ_HOME
$testHome = Join-Path $env:TEMP ('cluaiz-record-layer-' + [guid]::NewGuid().ToString('N'))
$env:CLUAIZ_HOME = $testHome
try {
    cargo test -p cluaiz-agents --lib memory:: -- --nocapture --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw "Memory tests failed: $LASTEXITCODE" }
    if ($Build) {
        cargo build -p cmd
        if ($LASTEXITCODE -ne 0) { throw "Engine build failed: $LASTEXITCODE" }
    }
} finally {
    $env:CLUAIZ_HOME = $savedHome
}
