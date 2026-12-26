# win-chain2.ps1: as win-chain.ps1, with the two commits this run added; "after" of win-chain.ps1 is the branch as it came
$env:Path="$env:USERPROFILE\.cargo\bin;"+[Environment]::GetEnvironmentVariable('Path','Machine')
$o='T:\r186\out'; $n='--release --locked --no-default-features'
while (-not (Test-Path $o\before.done)) { Start-Sleep 5 }
Get-CimInstance Win32_Process | ? { $_.CommandLine -like '*r186\win-chain.ps1*' } | % { Stop-Process -Force $_.ProcessId }
Get-Process cargo,rustc -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 3
Rename-Item T:\r186\after came; New-Item -ItemType Directory -Force T:\r186\fixed | Out-Null
Set-Location T:\src\cluaiz; cmd /c "git fetch -q T:\r186\fix2.bundle fix/foreign-exception-abort 2>&1"; cmd /c "git checkout -q --detach FETCH_HEAD 2>&1"
cmd /c "(git log --oneline -13 & git status --short) > $o\source-fixed.txt 2>&1"
function Run($l,$c) { & T:\r186\win-run.ps1 $l $c }
Run build-fixed "cargo build $n -p cmd"; Copy-Item T:\target\release\cluaiz.exe,T:\target\release\*.dll T:\r186\fixed; 'x' > $o\fixed.done
Run test-llama "cargo test $n -p llama-engine --no-fail-fast"
Run test-runtime "cargo test $n -p cluaiz-runtime --no-fail-fast"
Run test-api "cargo test $n -p cluaiz-api --no-fail-fast"
Run test-above "cargo test $n -p cmd -p cluaiz-automation-host --no-fail-fast"
Run test-ci 'cargo test --release --locked -p cluaiz-core -p cluaiz-hw -p cluaiz-models -p cluaiz-plan -p cluaiz-context -p cluaiz-security -p cluaiz-media -p cluaiz-automation -p cluaiz-builder --no-fail-fast'
Run test-cep 'cargo test --release --locked -p cluaiz-cep -- --test-threads=1'
Run test-wave-b 'cargo test --manifest-path test/cep/wave_b/Cargo.toml'
'x' > $o\tests.done
