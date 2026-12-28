param(
    [string]$Package = "dist/qwnext-win64.zip",
    [string]$Output = "dist/QWNext-Setup.exe"
)
$ErrorActionPreference = "Stop"
$compiler = Join-Path $env:WINDIR "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
$archive = (Resolve-Path -LiteralPath $Package).Path
$source = Join-Path $PSScriptRoot "QWNextSetup.cs"
& $compiler /nologo /target:winexe /platform:x64 /optimize+ /codepage:65001 /reference:System.IO.Compression.dll /reference:System.IO.Compression.FileSystem.dll /reference:Microsoft.CSharp.dll "/resource:$archive,qwnext.zip" "/out:$Output" $source
if ($LASTEXITCODE -ne 0) { throw "Falha ao compilar o instalador." }
