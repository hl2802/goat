[CmdletBinding()]
param(
    [string]$Package = '',
    [ValidateSet('fast', 'dev')]
    [string]$Profile = 'fast'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module (Join-Path $PSScriptRoot 'lib\Build.Common.psm1') -Force
$repoRoot = Get-GoatRepoRoot

Push-Location $repoRoot
try {
    $argsList = @('test', '--locked')
    if ($Package) {
        $argsList += @('-p', $Package)
    } else {
        $argsList += '--workspace'
    }
    if ($Profile -eq 'fast') {
        $argsList += @('--profile', 'fast')
    }
    $null = Invoke-NativeStep -Name 'cargo-test' -FilePath 'cargo' -Arguments $argsList
} finally {
    Pop-Location
}
