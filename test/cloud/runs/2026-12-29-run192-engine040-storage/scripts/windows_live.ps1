$env:PYTHONIOENCODING='utf-8'; $env:PYTHONUTF8='1'; Set-Location T:\r192; $E='T:\r192\target-rel\release\cluaiz.exe'
$m=(Get-ChildItem T:\r191\homes\m\models\chat -Directory | select -First 1).FullName; $name=Split-Path $m -Leaf; "model $name" > T:\r192\res\win.txt; & $E --version >> T:\r192\res\win.txt
(Get-Content T:\r192\upg.py -Raw).Replace('qwen3-0.6b-gguf-Q4_K_M',$name) | Set-Content -Encoding ascii T:\r192\upg-win.py
function Home1($n){ Remove-Item -Recurse -Force T:\r192\homes\$n -EA 0; New-Item -ItemType Directory -Force T:\r192\homes\$n\models\chat | Out-Null; Copy-Item -Recurse $m T:\r192\homes\$n\models\chat\ }
function Py($s,$h,$o){ Home1 $h; cmd /c "python T:\r192\$s $E T:\r192\homes\$h T:\r192\res\$o.json > T:\r192\res\$o.txt 2>&1" }
Py win_bin.py bin bin-win; Py storage_live.py st storage-win; Py live.py live live-win
$old=(Get-ChildItem T:\r191\pub\0.3.0 -Recurse -Filter cluaiz.exe | select -First 1).FullName; Home1 up030
cmd /c "python T:\r192\upg-win.py $old $E T:\r192\homes\up030 T:\r192\res\upgrade-win.json 0.3.0 > T:\r192\res\upgrade-win.txt 2>&1"
'x' > T:\r192\res\live.done
