[CmdletBinding(SupportsShouldProcess = $true)]
param(
    [string]$BackupFile = ''
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module (Join-Path $PSScriptRoot 'lib\Build.Common.psm1') -Force
$repoRoot = Get-GoatRepoRoot
$outExe   = Assert-PathUnderRoot -Root $repoRoot -Candidate (Join-Path $repoRoot 'out\goat.exe')
$lkgDir   = Assert-PathUnderRoot -Root $repoRoot -Candidate (Join-Path $repoRoot 'out\.lkg')

if (-not (Test-Path -LiteralPath $lkgDir)) {
    throw "No LKG directory found at $lkgDir"
}

$source = if ($BackupFile) {
    Assert-PathUnderRoot -Root $lkgDir -Candidate $BackupFile
} else {
    $latest = Get-ChildItem -LiteralPath $lkgDir -Filter 'goat-*.exe' | Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1
    if (-not $latest) { throw "No LKG backups available in $lkgDir" }
    $latest.FullName
}

$pe = Test-GoatPeBinary -ExePath $source
Write-Host "ROLLBACK_SOURCE: $source"
Write-Host "ROLLBACK_SHA256: $($pe.Sha256)"
Write-Host "ROLLBACK_SIZE: $($pe.SizeBytes)"

if ($PSCmdlet.ShouldProcess($outExe, "Restore LKG binary from $source")) {
    Copy-Item -LiteralPath $source -Destination $outExe -Force
    $after = (Get-FileHash -LiteralPath $outExe -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($after -ne $pe.Sha256) {
        throw "Rollback verification failed ($after != $($pe.Sha256))"
    }
    Write-Host "ROLLBACK_STATUS: RESTORED ($after)"
}
