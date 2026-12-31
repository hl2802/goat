<#
.SYNOPSIS
    GOAT Suite local & CI build orchestrator (V3.1 B01-B04).
.DESCRIPTION
    Modes:
      - Dev:              cargo check + fast build -> out/dev/goat.exe
      - Task:             workspace check + clippy + unit tests + release build -> transactional sync to out/goat.exe
      - ReleaseCandidate: full workspace test + clippy + release build -> transactional sync to out/goat.exe
      - VerifyOnly:       validates existing out/goat.exe and out/build-info.json without rebuilding
#>
[CmdletBinding()]
param(
    [ValidateSet('Dev', 'Task', 'ReleaseCandidate', 'VerifyOnly')]
    [string]$Mode = 'Task',
    [string]$TaskId = 'LOCAL',
    [string]$TestPackage = '',
    [switch]$SkipTests
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module (Join-Path $PSScriptRoot 'lib\Build.Common.psm1') -Force

$repoRoot   = Get-GoatRepoRoot
$outDir     = Assert-PathUnderRoot -Root $repoRoot -Candidate (Join-Path $repoRoot 'out')
$devDir     = Assert-PathUnderRoot -Root $repoRoot -Candidate (Join-Path $outDir 'dev')
$logDir     = Assert-PathUnderRoot -Root $repoRoot -Candidate (Join-Path $outDir 'logs')
$stagingDir = Assert-PathUnderRoot -Root $repoRoot -Candidate (Join-Path $outDir '.staging')
$lkgDir     = Assert-PathUnderRoot -Root $repoRoot -Candidate (Join-Path $outDir '.lkg')
$outExe     = Assert-PathUnderRoot -Root $repoRoot -Candidate (Join-Path $outDir 'goat.exe')
$manifest   = Assert-PathUnderRoot -Root $repoRoot -Candidate (Join-Path $outDir 'build-info.json')
$sumsFile   = Assert-PathUnderRoot -Root $repoRoot -Candidate (Join-Path $outDir 'SHA256SUMS.txt')

foreach ($d in @($outDir, $logDir, $stagingDir)) {
    if (-not (Test-Path -LiteralPath $d)) { New-Item -ItemType Directory -Path $d -Force | Out-Null }
}

if ($Mode -eq 'VerifyOnly') {
    & (Join-Path $PSScriptRoot 'verify.ps1') -ExePath $outExe -ManifestPath $manifest
    return
}

$startedUtc = (Get-Date).ToUniversalTime().ToString('o')
$stamp = (Get-Date).ToUniversalTime().ToString('yyyyMMdd-HHmmss')
$logPath = Join-Path $logDir "build-$Mode-$stamp.log"

$lock = Enter-GoatBuildLock -StagingDir $stagingDir
Push-Location $repoRoot
try {
    $idBefore = Get-GoatSourceIdentity -RepoRoot $repoRoot
    Write-Host "GOAT Build [$Mode] Task=$TaskId Commit=$($idBefore.Commit.Substring(0, [Math]::Min(8, $idBefore.Commit.Length))) Dirty=$($idBefore.Dirty) InputSHA=$($idBefore.BuildInputSha256.Substring(0, 12))"

    $testStatus = 'NOT_RUN'
    $clippyStatus = 'NOT_RUN'
    $profile = if ($Mode -eq 'Dev') { 'fast' } else { 'release' }

    if ($Mode -eq 'Dev') {
        if (-not (Test-Path -LiteralPath $devDir)) { New-Item -ItemType Directory -Path $devDir -Force | Out-Null }
        $null = Invoke-NativeStep -Name 'cargo-check' -FilePath 'cargo' -Arguments @('check', '--workspace', '--locked', '--message-format=short') -LogPath $logPath
        $null = Invoke-NativeStep -Name 'cargo-build-fast' -FilePath 'cargo' -Arguments @('build', '--locked', '--profile', 'fast', '--bin', 'goat') -LogPath $logPath
        $cargoExe = Assert-PathUnderRoot -Root $repoRoot -Candidate (Join-Path $repoRoot 'target\fast\goat.exe')
        $pe = Test-GoatPeBinary -ExePath $cargoExe
        $devExe = Join-Path $devDir 'goat.exe'
        Copy-Item -LiteralPath $cargoExe -Destination $devExe -Force
        Write-Host "DEV_EXE=$devExe SHA256=$($pe.Sha256) SIZE=$($pe.SizeBytes)"
        exit 0
    }

    # Task & ReleaseCandidate gates
    $null = Invoke-NativeStep -Name 'cargo-check' -FilePath 'cargo' -Arguments @('check', '--workspace', '--locked', '--message-format=short') -LogPath $logPath
    $null = Invoke-NativeStep -Name 'cargo-clippy' -FilePath 'cargo' -Arguments @('clippy', '--workspace', '--locked', '--message-format=short', '--', '-D', 'warnings') -LogPath $logPath
    $clippyStatus = 'PASS (0 warnings)'

    if ($Mode -eq 'ReleaseCandidate' -or -not $SkipTests) {
        if ($TestPackage) {
            $null = Invoke-NativeStep -Name "cargo-test-$TestPackage" -FilePath 'cargo' -Arguments @('test', '-p', $TestPackage, '--locked', '--profile', 'fast') -LogPath $logPath
            $testStatus = "PASS ($TestPackage)"
        } else {
            $null = Invoke-NativeStep -Name 'cargo-test-workspace' -FilePath 'cargo' -Arguments @('test', '--workspace', '--locked', '--profile', 'fast') -LogPath $logPath
            $testStatus = 'PASS (workspace)'
        }
    } else {
        $testStatus = 'SKIPPED_BY_FLAG'
    }

    $null = Invoke-NativeStep -Name 'cargo-build-release' -FilePath 'cargo' -Arguments @('build', '--locked', '--release', '--bin', 'goat') -LogPath $logPath
    $cargoExe = Assert-PathUnderRoot -Root $repoRoot -Candidate (Join-Path $repoRoot 'target\release\goat.exe')

    $idAfter = Get-GoatSourceIdentity -RepoRoot $repoRoot
    if ($idAfter.BuildInputSha256 -ne $idBefore.BuildInputSha256) {
        throw "Source files changed during build (STALE_SOURCE). Re-run build.ps1."
    }

    $pe = Test-GoatPeBinary -ExePath $cargoExe
    if ($pe.Arch -ne 'x86_64') {
        throw "Unexpected PE architecture: $($pe.Arch) (expected x86_64)"
    }

    # Stage on same volume and re-verify hash
    $stagedExe = Assert-PathUnderRoot -Root $repoRoot -Candidate (Join-Path $stagingDir ("goat-" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8) + '.exe'))
    Copy-Item -LiteralPath $cargoExe -Destination $stagedExe -Force
    $stagedHash = (Get-FileHash -LiteralPath $stagedExe -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($stagedHash -ne $pe.Sha256) {
        Remove-Item -LiteralPath $stagedExe -Force -ErrorAction SilentlyContinue
        throw "Staged hash mismatch ($stagedHash != $($pe.Sha256))"
    }

    $lkgPath = $null
    $outUpdated = $false
    $hashMatch = $false
    $deliveryExe = $stagedExe
    $deliveryNote = 'PENDING_LOCKED'

    $existingHash = if (Test-Path -LiteralPath $outExe) {
        (Get-FileHash -LiteralPath $outExe -Algorithm SHA256).Hash.ToLowerInvariant()
    } else {
        ''
    }

    if ($existingHash -eq $pe.Sha256) {
        Remove-Item -LiteralPath $stagedExe -Force -ErrorAction SilentlyContinue
        $outUpdated = $false
        $hashMatch = $true
        $deliveryExe = $outExe
        $deliveryNote = 'UNCHANGED'
        Write-Host "out/goat.exe already matches built SHA-256 ($($pe.Sha256)); keeping existing binary and LKG."
    } else {
        try {
            if (Test-Path -LiteralPath $outExe) {
                $lkgPath = Save-GoatLkg -CurrentExe $outExe -LkgDir $lkgDir -Keep 1
            }
            Copy-Item -LiteralPath $stagedExe -Destination $outExe -Force
            $finalHash = (Get-FileHash -LiteralPath $outExe -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($finalHash -ne $pe.Sha256) {
                throw "Final out/goat.exe hash mismatch after copy"
            }
            Get-ChildItem -LiteralPath $stagingDir -Filter 'goat-*.exe' -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue
            $outUpdated = $true
            $hashMatch = $true
            $deliveryExe = $outExe
            $deliveryNote = 'SYNCED'
        } catch [System.IO.IOException] {
            Write-Warning "out/goat.exe is locked by a running process. Keeping verified staged candidate at: $stagedExe"
            Write-Warning "Run '.\out\goat.exe --quit' then copy '$stagedExe' to '.\out\goat.exe'."
            $outUpdated = $false
            $hashMatch = $false
            $deliveryExe = $stagedExe
            $deliveryNote = 'PENDING_LOCKED'
        }
    }

    $finishedUtc = (Get-Date).ToUniversalTime().ToString('o')
    $artifactType = if ($idAfter.Dirty) { 'LOCAL_UNCOMMITTED' } else { 'local_release_candidate' }

    $infoObj = [ordered]@{
        schema_version    = 1
        product           = 'GOAT Suite'
        artifact_type     = $artifactType
        task_id           = $TaskId
        version           = $idAfter.Version
        commit            = $idAfter.Commit
        dirty             = $idAfter.Dirty
        build_input_sha256 = $idAfter.BuildInputSha256
        cargo_lock_sha256 = $idAfter.CargoLockSha256
        target            = 'x86_64-pc-windows-msvc'
        profile           = $profile
        started_at_utc    = $startedUtc
        built_at_utc      = $finishedUtc
        cargo_artifact    = 'target/release/goat.exe'
        delivery_exe      = $deliveryExe.Substring($repoRoot.Length).TrimStart('\').Replace('\', '/')
        delivery_status   = $deliveryNote
        size_bytes        = $pe.SizeBytes
        sha256            = $pe.Sha256
        signature_status  = $pe.SignatureStatus
        clippy_status     = $clippyStatus
        tests             = [ordered]@{
            status = $testStatus
            log    = $logPath.Substring($repoRoot.Length).TrimStart('\').Replace('\', '/')
        }
        lkg               = if ($lkgPath) { $lkgPath.Substring($repoRoot.Length).TrimStart('\').Replace('\', '/') } else { $null }
        out_updated       = $outUpdated
        hash_match        = $hashMatch
    }

    Write-AtomicFile -Path $manifest -Content ($infoObj | ConvertTo-Json -Depth 4)
    $sumTarget = if ($outUpdated) { 'goat.exe' } else { $infoObj.delivery_exe }
    Write-AtomicFile -Path $sumsFile -Content ("$($pe.Sha256)  $sumTarget`n")

    Write-Host ""
    Write-Host "TASK: $TaskId"
    Write-Host "SOURCE_HEAD: $($idAfter.Commit)"
    Write-Host "BUILD_INPUT_ID: $($idAfter.BuildInputSha256) (dirty=$($idAfter.Dirty))"
    Write-Host "TEST_STATUS: $testStatus"
    Write-Host "CLIPPY_STATUS: $clippyStatus"
    Write-Host "BUILD_PROFILE: $profile"
    Write-Host "CARGO_ARTIFACT: target/release/goat.exe"
    Write-Host "DELIVERY_EXE: $($infoObj.delivery_exe) ($deliveryNote)"
    Write-Host "SHA256: $($pe.Sha256)"
    Write-Host "FILE_SIZE: $($pe.SizeBytes)"
    Write-Host "SIGNATURE_STATUS: $($pe.SignatureStatus)"
    Write-Host "OUT_UPDATED: $outUpdated"
    Write-Host "HASH_MATCH: $hashMatch"
    Write-Host "LKG: $($infoObj.lkg)"
} finally {
    Pop-Location
    Exit-GoatBuildLock -Lock $lock
}
