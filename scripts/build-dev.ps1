[CmdletBinding()]
param([string]$TaskId = 'DEV')
& (Join-Path $PSScriptRoot 'build.ps1') -Mode Dev -TaskId $TaskId
exit $LASTEXITCODE
