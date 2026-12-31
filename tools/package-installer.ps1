param(
    [string]$Package = "dist/qwnext-win64.zip",
    [string]$ArtPackage = "dist/art-v2/qwnext-arte.zip",
    [string]$Output = "dist/QWNext-Setup.exe"
)
# Two programs from one source: uninstall.exe, without packages, goes inside the installer.
$ErrorActionPreference = "Stop"
$compiler = Join-Path $env:WINDIR "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
$archive = (Resolve-Path -LiteralPath $Package).Path
$art = (Resolve-Path -LiteralPath $ArtPackage).Path
$stream = [IO.File]::OpenRead($art)
try { $hash = [BitConverter]::ToString(([Security.Cryptography.SHA256]::Create()).ComputeHash($stream)).Replace('-', '').ToLowerInvariant() }
finally { $stream.Dispose() }
if ($hash -ne '13e714942697833b7b773a2a7aa889e4e0c9c226e17b492a1be248d0ebd02dfc') { throw 'This is not the art package that the client expects.' }
$root = Split-Path $PSScriptRoot -Parent
if ((Get-Content (Join-Path $root "CMakeLists.txt") -Raw) -notmatch 'project\([^)]*VERSION\s+([0-9.]+)') { throw 'No version in CMakeLists.txt.' }
$work = Join-Path ([IO.Path]::GetTempPath()) ("qwnext-setup-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory $work | Out-Null
try {
    $about = Join-Path $work "About.cs"
    "[assembly: System.Reflection.AssemblyVersion(`"$($Matches[1])`")]`n[assembly: System.Reflection.AssemblyTitle(`"QWNext`")]`n[assembly: System.Reflection.AssemblyProduct(`"QWNext`")]" | Set-Content $about -Encoding UTF8
    $uninstall = Join-Path $work "uninstall.exe"
    $common = @("/nologo", "/target:winexe", "/platform:x64", "/optimize+", "/codepage:65001", "/reference:System.IO.Compression.dll",
        "/reference:System.IO.Compression.FileSystem.dll", "/reference:Microsoft.CSharp.dll", "/win32icon:$(Join-Path $root 'src/app/qwnext.ico')",
        "/resource:$(Join-Path $root 'ui/fonts/SairaCondensed-Black.ttf'),black.ttf", "/resource:$(Join-Path $root 'ui/fonts/SairaCondensed-Bold.ttf'),bold.ttf")
    foreach ($i in 1..3) { $common += "/resource:$(Join-Path $PSScriptRoot "setup/slide$i.jpg"),slide$i.jpg" }
    $sources = @((Join-Path $PSScriptRoot "QWNextSetup.cs"), $about)
    & $compiler @common "/out:$uninstall" @sources
    if ($LASTEXITCODE -ne 0) { throw "The uninstaller did not compile." }
    & $compiler @common "/resource:$archive,qwnext.zip" "/resource:$art,qwnext-arte.zip" "/resource:$uninstall,uninstall.exe" "/out:$Output" @sources
    if ($LASTEXITCODE -ne 0) { throw "The installer did not compile." }
} finally { Remove-Item -Recurse -Force $work }
