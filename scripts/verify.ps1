[CmdletBinding()]
param(
    [string]$ExePath = '',
    [string]$ManifestPath = ''
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module (Join-Path $PSScriptRoot 'lib\Build.Common.psm1') -Force
$repoRoot = Get-GoatRepoRoot
if (-not $ExePath) { $ExePath = Join-Path $repoRoot 'out\goat.exe' }
if (-not $ManifestPath) { $ManifestPath = Join-Path $repoRoot 'out\build-info.json' }

$ExePath = Assert-PathUnderRoot -Root $repoRoot -Candidate $ExePath
$ManifestPath = Assert-PathUnderRoot -Root $repoRoot -Candidate $ManifestPath

$pe = Test-GoatPeBinary -ExePath $ExePath
Write-Host "PE_PATH: $($pe.Path)"
Write-Host "ARCH: $($pe.Arch)"
Write-Host "SIZE_BYTES: $($pe.SizeBytes)"
Write-Host "FILE_VERSION: $($pe.FileVersion)"
Write-Host "PRODUCT: $($pe.ProductName)"
Write-Host "SIGNATURE: $($pe.SignatureStatus)"
Write-Host "SHA256: $($pe.Sha256)"

if ($pe.Arch -ne 'x86_64') {
    throw "Expected x86_64 PE binary, got $($pe.Arch)"
}

if (Test-Path -LiteralPath $ManifestPath) {
    $m = Get-Content -LiteralPath $ManifestPath -Raw | ConvertFrom-Json
    $match = ($m.sha256 -eq $pe.Sha256)
    Write-Host "MANIFEST_TASK: $($m.task_id)"
    Write-Host "MANIFEST_HASH_MATCH: $match"
    if (-not $match) {
        throw "out/build-info.json sha256 ($($m.sha256)) does not match $ExePath ($($pe.Sha256))"
    }
} else {
    Write-Warning "Manifest not found at $ManifestPath"
}
