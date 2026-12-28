param(
    [string]$Package = "dist/qwnext-win64.zip",
    [string]$ArtPackage = "dist/art-v2/qwnext-arte.zip",
    [string]$Output = "dist/QWNext-Setup.exe"
)
$ErrorActionPreference = "Stop"
$compiler = Join-Path $env:WINDIR "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
$archive = (Resolve-Path -LiteralPath $Package).Path
$art = (Resolve-Path -LiteralPath $ArtPackage).Path
$stream = [IO.File]::OpenRead($art)
try { $hash = [BitConverter]::ToString(([Security.Cryptography.SHA256]::Create()).ComputeHash($stream)).Replace('-', '').ToLowerInvariant() }
finally { $stream.Dispose() }
if ($hash -ne '13e714942697833b7b773a2a7aa889e4e0c9c226e17b492a1be248d0ebd02dfc') { throw 'Pacote de arte diferente do esperado pelo cliente.' }
$source = Join-Path $PSScriptRoot "QWNextSetup.cs"
& $compiler /nologo /target:winexe /platform:x64 /optimize+ /codepage:65001 /reference:System.IO.Compression.dll /reference:System.IO.Compression.FileSystem.dll /reference:Microsoft.CSharp.dll "/resource:$archive,qwnext.zip" "/resource:$art,qwnext-arte.zip" "/out:$Output" $source
if ($LASTEXITCODE -ne 0) { throw "Falha ao compilar o instalador." }
