# The installer's work on made-up packages, without its window: powershell -File tests/test_installer.ps1
$ErrorActionPreference = "Stop"
$csc = Join-Path $env:WINDIR "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
$work = Join-Path ([IO.Path]::GetTempPath()) ("qwnext-installer-test-" + [Guid]::NewGuid().ToString("N"))
$ui = Join-Path $work "qwnext-win64/qwnext/ui/rml"
New-Item -ItemType Directory $ui | Out-Null
try {
    "exe" | Set-Content (Join-Path $work "qwnext-win64/qwnext.exe"); "rml" | Set-Content (Join-Path $ui "menu.rml"); "art" | Set-Content (Join-Path $work "art.zip")
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::Open((Join-Path $work "game.zip"), 'Create')  # names with "/", as tools/package-win.sh writes them
    foreach ($f in "qwnext-win64/qwnext.exe", "qwnext-win64/qwnext/ui/rml/menu.rml") { [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, (Join-Path $work $f), $f) | Out-Null }
    $zip.Dispose()
    & $csc /nologo /main:TestInstallerMaps /codepage:65001 /reference:System.IO.Compression.dll /reference:System.IO.Compression.FileSystem.dll /reference:Microsoft.CSharp.dll "/resource:$work\game.zip,qwnext.zip" "/resource:$work\art.zip,qwnext-arte.zip" "/resource:$work\art.zip,uninstall.exe" "/out:$work\t.exe" "$PSScriptRoot\test_installer_maps.cs" "$PSScriptRoot\..\tools\QWNextSetup.cs"
    if ($LASTEXITCODE) { throw "did not compile" }
    & "$work\t.exe"
    if ($LASTEXITCODE) { throw "failed" }
} finally { Remove-Item -Recurse -Force $work }
