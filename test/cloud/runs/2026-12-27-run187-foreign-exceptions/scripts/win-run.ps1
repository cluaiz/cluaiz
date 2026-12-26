# win-run.ps1 <log name> <command>: a cargo command in the source of this run, everything it writes on T:
param($log,$cmd)
$env:CARGO_HOME='T:\cargo'; $env:CARGO_TARGET_DIR='T:\target'; $env:CARGO_INCREMENTAL='0'; $env:CARGO_PROFILE_DEV_DEBUG='0'; $env:CARGO_TERM_COLOR='never'
$env:CARGO_PROFILE_RELEASE_LTO='off'; $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS='16'
$env:LIBCLANG_PATH='C:\Program Files\LLVM\bin'; $env:CLUAIZ_REQUIRE_LLVM_CPU='1'
$env:CLUAIZ_HOME='T:\r186\unit-home'; $env:CLUAIZ_PORT='8011'; $env:TEMP='T:\tmp'; $env:TMP='T:\tmp'
$env:Path="$env:USERPROFILE\.cargo\bin;"+[Environment]::GetEnvironmentVariable('Path','Machine')
Set-Location T:\src\cluaiz; $t=Get-Date
cmd /c "$cmd > T:\r186\out\$log.log 2>&1"
"EXIT $LASTEXITCODE after $([int]((Get-Date)-$t).TotalSeconds) s" | Out-File -Append -Encoding ascii "T:\r186\out\$log.log"
