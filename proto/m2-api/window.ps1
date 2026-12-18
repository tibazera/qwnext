# Build and run the native Windows Vulkan 1.3 window self-test with MinGW-w64.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false

function Invoke-BuildTool {
    param([string]$Tool, [string[]]$Arguments)
    & $Tool @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "$Tool exited with code $LASTEXITCODE"
    }
}

try {
    $sdk = $env:VULKAN_SDK
    if (-not $sdk) { throw 'Set VULKAN_SDK to the Vulkan SDK directory' }
    $compiler = (Get-Command g++ -CommandType Application).Source
    $out = Join-Path $env:TEMP 'qwnext-m2-window'
    New-Item -ItemType Directory -Path $out -Force | Out-Null

    $glslang = Join-Path $sdk 'Bin/glslangValidator.exe'
    foreach ($shader in 'tri.vert', 'tri.frag') {
        Invoke-BuildTool $glslang @('-V', (Join-Path $PSScriptRoot $shader),
                                   '-o', (Join-Path $out "$shader.spv"))
    }

    $exe = Join-Path $out 'window.exe'
    Invoke-BuildTool $compiler @(
        '-std=c++20', '-O2', '-Wall', '-Wextra', '-Wno-missing-field-initializers',
        '-static', '-I', (Join-Path $sdk 'Include'),
        (Join-Path $PSScriptRoot 'window.cpp'),
        (Join-Path $sdk 'Lib/vulkan-1.lib'), (Join-Path $sdk 'Lib/SDL3.lib'),
        '-o', $exe
    )
    Copy-Item -LiteralPath (Join-Path $sdk 'Bin/SDL3.dll') -Destination $out -Force

    $start = [System.Diagnostics.ProcessStartInfo]::new($exe)
    $start.ArgumentList.Add('--selftest')
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.Environment['QWNEXT_VALIDATION'] = '1'
    $process = [System.Diagnostics.Process]::Start($start)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        $finished = $process.WaitForExit(10000)
        if (-not $finished) {
            $process.Kill()
            $process.WaitForExit()
        }
        $output = $stdout.GetAwaiter().GetResult()
        $errors = $stderr.GetAwaiter().GetResult()
        if ($output) { [Console]::Out.Write($output) }
        if ($errors) { [Console]::Error.Write($errors) }
        if (-not $finished) {
            throw 'Window self-test exceeded 10 seconds'
        }
        if ($process.ExitCode -ne 0) {
            throw "Window self-test exited with code $($process.ExitCode)"
        }
    } finally {
        $process.Dispose()
    }
    Write-Output 'WINDOW: PASS'
} catch {
    Write-Output "WINDOW: FAIL ($($_.Exception.Message))"
    exit 1
}
