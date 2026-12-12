param([ValidateSet('sql50','full3')][string]$Phase = 'sql50', [ValidatePattern('^[a-z0-9-]*$')][string]$Attempt = '')
$taskRepo = Split-Path -Parent (Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $PSScriptRoot)))
Set-Location -LiteralPath $taskRepo
$taskTestHome = Join-Path $env:TEMP ('cluaiz-run128-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $taskTestHome -ErrorAction Stop | Out-Null
$env:CLUAIZ_HOME = $taskTestHome
$taskResults = @()
$taskCount = if ($Phase -eq 'sql50') { 50 } else { 3 }
$taskLabel = if ($Attempt) { "$Attempt-$Phase" } else { $Phase }
for ($taskRound = 1; $taskRound -le $taskCount; $taskRound++) {
    $taskLog = Join-Path $PSScriptRoot ('{0}-{1:d2}.txt' -f $taskLabel, $taskRound)
    if (Test-Path -LiteralPath $taskLog) { throw 'Refusing to overwrite an earlier round' }
    if ($Phase -eq 'sql50') {
        & cargo test --release -p cluaiz-agents --lib memory::backends::sql::tests::test_two_writers_on_one_database_keep_every_event_once -- --exact --nocapture 2>&1 | Tee-Object -FilePath $taskLog
    } else {
        & cargo test --release -p cluaiz-agents 2>&1 | Tee-Object -FilePath $taskLog
    }
    $taskExit = $LASTEXITCODE
    $taskText = Get-Content -LiteralPath $taskLog -Raw
    $taskSummaries = @([regex]::Matches($taskText, 'test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;.*?finished in ([\d.]+)s') | ForEach-Object {
        @{ status = $_.Groups[1].Value; passed = [int]$_.Groups[2].Value; failed = [int]$_.Groups[3].Value; ignored = [int]$_.Groups[4].Value; seconds = [double]$_.Groups[5].Value }
    })
    $taskOkay = $taskExit -eq 0 -and $taskSummaries.Count -gt 0 -and @($taskSummaries | Where-Object { $_.status -ne 'ok' -or $_.failed -ne 0 }).Count -eq 0
    if ($Phase -eq 'sql50') { $taskOkay = $taskOkay -and $taskSummaries.Count -eq 1 -and $taskSummaries[0].passed -eq 1 }
    if ($Phase -eq 'full3') { $taskOkay = $taskOkay -and $taskText.Contains('Doc-tests cluaiz_agents') }
    $taskResults += @{ round = $taskRound; exit_code = $taskExit; accepted = $taskOkay; suites = $taskSummaries }
    $taskResults | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $PSScriptRoot ($taskLabel + '-results.json'))
    if (-not $taskOkay) { throw "Stopped at first failed $Phase round $taskRound; see raw log" }
    Write-Output ("PROGRESS {0}: {1}/{2} passed" -f $Phase, $taskRound, $taskCount)
}
Write-Output ("COMPLETE {0}: {1}/{1} passed, zero failed rounds" -f $Phase, $taskCount)
