# Waits for the queue, then: the old and the new cleanup with a helper that looks late, one that never ends, 30 plain runs
while(-not(Test-Path T:\r191\res3\done)){ Start-Sleep 10 }
$r='T:\r191\race'; $o="$r\out"; New-Item -ItemType Directory -Force $o | Out-Null
$env:CARGO_HOME='T:\cargo'; $env:CARGO_TARGET_DIR='T:\r191\target-race'; $env:CARGO_INCREMENTAL='0'; $env:CARGO_TERM_COLOR='never'; $env:LIBCLANG_PATH='C:\Program Files\LLVM\bin'; $env:CLUAIZ_REQUIRE_LLVM_CPU='1'
$env:CLUAIZ_HOME='T:\r191\race\home'; $env:CLUAIZ_PORT='8011'; $env:TEMP='T:\r191\tmp'; $env:TMP='T:\r191\tmp'; $env:CARGO_PROFILE_RELEASE_LTO='off'; $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS='16'
$env:Path="$env:USERPROFILE\.cargo\bin;"+[Environment]::GetEnvironmentVariable('Path','Machine')
$w="$r\src"; if(-not(Test-Path $w)){ cmd /c "git clone -q T:\r191\src\cluaiz $w > $o\clone.log 2>&1"; Set-Location $w; cmd /c "git checkout -q --detach 69bd966d >> $o\clone.log 2>&1"; cmd /c "xcopy /e /q /i /y T:\r191\src\cluaiz\engine\llama\llama.cpp $w\engine\llama\llama.cpp >> $o\clone.log 2>&1" }
Set-Location $w; $t="$w\agents\src\execution\test_stop_tree.rs"; $name='a_stop_ends_every_process_of_its_command_and_no_other'
function Log($x){ "$(Get-Date -f HH:mm:ss) $x" | Out-File -Append -Encoding ascii "$o\race.txt" }
function Build($v){ Copy-Item "$r\$v.rs" $t -Force; (Get-Item $t).LastWriteTime=Get-Date; cmd /c "cargo test --release --locked --no-default-features -p cluaiz-agents --lib --no-run > $o\build-$v.log 2>&1"; $rc=$LASTEXITCODE; $m=Select-String "$o\build-$v.log" -Pattern '\((.+cluaiz_agents-\w+\.exe)\)'; $e=$m.Matches[0].Groups[1].Value; if(-not [IO.Path]::IsPathRooted($e)){ $e="$w\$e" }; Copy-Item $e "$r\$v.exe" -Force; foreach($d in Get-ChildItem (Split-Path $e) -Filter *.dll){ Copy-Item $d.FullName $r -Force }; Log "built $v exit $rc" }
function One($v,$n,$limit){ $a=Get-Date; $p=Start-Process "$r\$v.exe" -ArgumentList $name,'--nocapture' -PassThru -NoNewWindow -WorkingDirectory "$w\agents" -RedirectStandardOutput "$o\$v-$n.txt" -RedirectStandardError "$o\$v-$n.err"; $null=$p.Handle; $in=$p.WaitForExit($limit*1000); $s=[int]((Get-Date)-$a).TotalSeconds
 $h=@(Get-CimInstance Win32_Process | ? { $_.Name -eq 'powershell.exe' -and $_.CommandLine -match 'cluaiz-stop-tree-' })
 Log "$v $n returned=$in after $s s exit=$(if($in){$p.ExitCode}) helpers left=$($h.Count) $((Select-String "$o\$v-$n.txt" -Pattern '^test result').Line)"
 if(-not $in){ $h | % { Stop-Process -Id $_.ProcessId -Force -ea 0 }; Log "$v $n leftover helper ended by hand, returned=$($p.WaitForExit(20000)) $((Select-String "$o\$v-$n.txt" -Pattern '^test result').Line)" } }
Build 'old-late'; One 'old-late' 1 180
Build 'new-late'; foreach($i in 1..3){ One 'new-late' $i 180 }
Build 'new-never'; One 'new-never' 1 180
Build 'new'; foreach($i in 1..30){ One 'new' $i 180 }
'x' > "$o\done"
