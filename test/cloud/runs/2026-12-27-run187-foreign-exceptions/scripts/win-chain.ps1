# win-chain.ps1: as lin-chain.sh. The llama and runtime crates' tests ran before it on the same commit (win-earlier).
$env:Path="$env:USERPROFILE\.cargo\bin;"+[Environment]::GetEnvironmentVariable('Path','Machine')
'home','unit-home','out','tmp','after','before' | % { New-Item -ItemType Directory -Force T:\r186\$_ | Out-Null }
Set-Location T:\src\cluaiz; $o='T:\r186\out'; $n='--release --locked --no-default-features'
$head='88842b638753253e3df400ba8a40abf28f141470'
cmd /c "git checkout -q --detach $head 2>&1"; cmd /c "(git log --oneline -11 & git status --short & git submodule status & rustc --version) > $o\source.txt 2>&1"
function Keep($d) { Copy-Item T:\target\release\cluaiz.exe,T:\target\release\*.dll T:\r186\$d }
function Run($l,$c) { & T:\r186\win-run.ps1 $l $c }
Run build-after "cargo build $n -p cmd"; Keep after; 'x' > $o\after.done
cmd /c "git checkout -q --detach 96dc2e84 2>&1"; Run build-before "cargo build $n -p cmd"; Keep before; 'x' > $o\before.done
cmd /c "git checkout -q --detach $head 2>&1"
Run test-api "cargo test $n -p cluaiz-api --no-fail-fast"
Run test-above "cargo test $n -p cmd -p cluaiz-automation-host --no-fail-fast"
Run test-ci 'cargo test --release --locked -p cluaiz-core -p cluaiz-hw -p cluaiz-models -p cluaiz-plan -p cluaiz-context -p cluaiz-security -p cluaiz-media -p cluaiz-automation -p cluaiz-builder --no-fail-fast'
Run test-cep 'cargo test --release --locked -p cluaiz-cep -- --test-threads=1'
Run test-wave-b 'cargo test --manifest-path test/cep/wave_b/Cargo.toml'
'x' > $o\tests.done
