#Requires -Version 7.4
param([Parameter(Mandatory)][string]$Binary)
$ErrorActionPreference = 'Stop'
$source = Get-Item -LiteralPath $Binary
$version = $source.VersionInfo.ProductVersion
if ($version -notmatch '^\d+\.\d+\.\d+$' -or $source.VersionInfo.ProductName -ne 'RustWorkspace') {
    throw 'Expected a versioned RustWorkspace binary'
}
$compiler = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Inno Setup 6\ISCC.exe'
$arguments = @('/Q', "/DVersion=$version", ('"/DBinary={0}"' -f $source.FullName), ('"{0}\..\packaging\setup.iss"' -f $PSScriptRoot))
$task = Start-Process -FilePath $compiler -ArgumentList $arguments -WindowStyle Hidden -PassThru
if (!$task.WaitForExit(60000)) {
    if (!$task.HasExited) { $task.Kill($true); $task.WaitForExit() }
    throw 'Installer build timed out'
}
if ($task.ExitCode) { throw "ISCC failed with exit code $($task.ExitCode)" }
Get-Item -LiteralPath "$PSScriptRoot\..\dist\RustWorkspace-setup.exe"
