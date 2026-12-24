# Fails if a Windows program needs the Visual C++ runtime, which a clean
# Windows may not have:
#
#   pwsh tools/package/windows-imports.ps1 PROGRAM.exe...
$ErrorActionPreference = "Stop"
if ($args.Count -eq 0) { throw "usage: windows-imports.ps1 PROGRAM.exe..." }
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$dumpbin = & $vswhere -latest -products * -find "VC\Tools\MSVC\**\bin\Hostx64\x64\dumpbin.exe" | Select-Object -Last 1
if (-not $dumpbin) { throw "dumpbin.exe was not found" }
$bad = $false
foreach ($exe in $args) {
    $out = & $dumpbin /nologo /dependents $exe
    if ($LASTEXITCODE -ne 0) { throw "dumpbin failed on $exe" }
    $dlls = @($out | ForEach-Object { $_.Trim() } | Where-Object { $_ -match '^[\w.-]+\.dll$' })
    # Every program imports this one: without it the list was not read.
    if ($dlls -notcontains "KERNEL32.dll") { throw "no list of DLLs for $exe" }
    Write-Output "${exe}: $($dlls -join ', ')"
    $runtime = @($dlls | Where-Object { $_ -match '^(VCRUNTIME|MSVCP|MSVCR|CONCRT|VCOMP)' })
    if ($runtime) { Write-Output "::error::$exe needs $($runtime -join ', ')"; $bad = $true }
}
if ($bad) { exit 1 }
