[CmdletBinding()]
param([string]$TaskId = 'RELEASE_CANDIDATE')
& (Join-Path $PSScriptRoot 'build.ps1') -Mode ReleaseCandidate -TaskId $TaskId
exit $LASTEXITCODE
