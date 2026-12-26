# win-live.ps1: as lin-live.sh. The programs that throw are copies with the stand-in DLLs of win-proxy.py
$env:Path=[Environment]::GetEnvironmentVariable('Path','Machine'); Set-Location T:\r186; $o='T:\r186\out'
$m2='qwen3.5-2b-gguf-Q4_K_M'
function Py($log,$a) { cmd /c "python -u $a > $o\$log.txt 2>&1" }
while (-not (Test-Path $o\tests.done)) { Start-Sleep 5 }  # one after the other: beside a build llama.cpp gets 0.4 tokens a second here
foreach ($b in 'before','came','fixed') { if (Test-Path T:\r186\t-$b) { Remove-Item -Recurse -Force T:\r186\t-$b }; Copy-Item -Recurse T:\r186\$b T:\r186\t-$b }
Py proxy 'T:\r186\win-proxy.py T:\r186\t-before T:\r186\t-came T:\r186\t-fixed'
foreach ($b in 'before','came','fixed') { Py throw-$b "T:\r186\throw_check.py T:\r186\t-$b throw-$b $m2" }; 'x' > $o\live1.done
Py hang-before "T:\r186\hang.py T:\r186\before hang-before $m2 20"
Py hang-fixed "T:\r186\hang.py T:\r186\fixed hang-fixed $m2 20"; 'x' > $o\live2.done
Py grammar-before "T:\r186\check.py T:\r186\before grammar-before $m2 open:3,dead2:2"
Py grammar-fixed "T:\r186\check.py T:\r186\fixed grammar-fixed $m2 open:10,openstream:3,dead2:3,endtoken:4,normal:5,budget:5,chat:3,nothink:3,turns:3,result:3"
Py slots-fixed "T:\r186\check.py T:\r186\fixed slots-fixed $m2 open:5,nothink:5,dead2:5,openstream:5,normal:5,turns:5,open:5,nothink:5 4"
'x' > $o\live3.done
