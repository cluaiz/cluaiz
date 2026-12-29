$n='--release --locked --no-default-features'; function Run($l,$c) { & T:\r192\run.ps1 $l $c }
$env:CARGO_PROFILE_RELEASE_LTO='off'; $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS='16'
Run test-api "cargo test $n -p cluaiz-api --no-fail-fast"
Run test-llama "cargo test $n -p llama-engine --no-fail-fast"
Run test-runtime "cargo test $n -p cluaiz-runtime --no-fail-fast"
Run test-above "cargo test $n -p cmd -p cluaiz-automation-host --no-fail-fast"
Run test-agents "cargo test $n -p cluaiz-agents -p onnx-engine --no-fail-fast"
Run test-ci 'cargo test --release --locked -p cluaiz-core -p cluaiz-hw -p cluaiz-models -p cluaiz-plan -p cluaiz-context -p cluaiz-security -p cluaiz-media -p cluaiz-automation -p cluaiz-builder --no-fail-fast'
Run test-cep 'cargo test --release --locked -p cluaiz-cep -- --test-threads=1'
Run test-wave-b 'cargo test --manifest-path test/cep/wave_b/Cargo.toml'
'x' > T:\r192\logs\suite.done
