param([string]$Base, [string]$Client = "build/win/qwnext.exe", [string]$Ui = "ui")
$ErrorActionPreference = "Stop"
$basePath = (Resolve-Path -LiteralPath $Base).Path
$log = Join-Path $basePath "maphub-passage-test.log"
$errors = Join-Path $basePath "maphub-passage-test.err"
$capture = Join-Path $basePath "maphub-passage-test.ppm"
$arguments = @("--basedir", ('"' + $basePath + '"'), "--ui", ('"' + (Resolve-Path $Ui).Path + '"'),
    "--size", "1280x720", "--selftest", "12", "--selftest-do", "2:+forward",
    "--selftest-do", "2.28:-forward", "--selftest-do", '"2.28:rotate 90"',
    "--selftest-do", "2.29:+forward", "--selftest-do", "6:-forward",
    "--selftest-capture", ('"' + $capture + '"'), "+map", "maphub_next")
$process = Start-Process -FilePath (Resolve-Path $Client).Path -ArgumentList $arguments -WindowStyle Hidden -Wait -PassThru `
    -RedirectStandardOutput $log -RedirectStandardError $errors
$output = Get-Content -LiteralPath $log -Raw
if ($process.ExitCode -ne 0 -or $output -notmatch "CLIENT SELFTEST: PASS") { throw "Maphub play test failed: $log" }
$position = [regex]::Match($output, 'qwnext: camera (-?[\d.]+) (-?[\d.]+) (-?[\d.]+) yaw')
if (!$position.Success -or [double]$position.Groups[1].Value -gt -1200 -or [double]$position.Groups[3].Value -gt -500) {
    throw "The player did not cross the ledcover1 doors and descend: $log"
}
Write-Output "MAPHUB PASSAGE: PASS (ledcover1 opens and player reaches the bottom)"
