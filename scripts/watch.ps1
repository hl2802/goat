<#
.SYNOPSIS
    Optional manual developer watcher (V3.1 B04). Runs Dev fast build on source save.
    Never registers startup, scheduled tasks, or background services.
#>
[CmdletBinding()]
param(
    [int]$DebounceMs = 1000
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module (Join-Path $PSScriptRoot 'lib\Build.Common.psm1') -Force
$repoRoot = Get-GoatRepoRoot
$lastFingerprint = (Get-GoatSourceIdentity -RepoRoot $repoRoot).BuildInputSha256

Write-Host "GOAT Dev Watcher started in $repoRoot (Debounce=${DebounceMs}ms). Press Ctrl+C to stop."
while ($true) {
    Start-Sleep -Milliseconds $DebounceMs
    $current = (Get-GoatSourceIdentity -RepoRoot $repoRoot).BuildInputSha256
    if ($current -ne $lastFingerprint) {
        $lastFingerprint = $current
        try {
            & (Join-Path $PSScriptRoot 'build.ps1') -Mode Dev -TaskId 'WATCH'
        } catch {
            Write-Warning "Dev watch build failed: $_"
        }
    }
}
