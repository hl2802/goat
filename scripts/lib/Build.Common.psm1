# Shared helpers for GOAT Suite local & CI build orchestration (Windows PowerShell 5.1+).

Set-StrictMode -Version Latest

function Get-GoatRepoRoot {
    $root = Resolve-Path (Join-Path $PSScriptRoot '..\..')
    return $root.Path
}

function Assert-PathUnderRoot {
    param(
        [Parameter(Mandatory)][string]$Root,
        [Parameter(Mandatory)][string]$Candidate
    )
    $fullRoot = [System.IO.Path]::GetFullPath($Root).TrimEnd('\') + '\'
    $fullCand = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Candidate)
    if (-not $fullCand.StartsWith($fullRoot, [System.StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing path outside repository root: $fullCand"
    }
    if (Test-Path -LiteralPath $fullCand) {
        $item = Get-Item -LiteralPath $fullCand -Force
        if (($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw "Refusing reparse point/symlink path: $fullCand"
        }
    }
    return $fullCand
}

function Invoke-NativeStep {
    param(
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][string]$FilePath,
        [string[]]$Arguments = @(),
        [string]$LogPath = ''
    )
    Write-Host "==> [$Name] $FilePath $($Arguments -join ' ')"
    $output = & $FilePath @Arguments 2>&1
    $exit = $LASTEXITCODE
    if ($LogPath) {
        $dir = Split-Path -Parent $LogPath
        if ($dir -and -not (Test-Path -LiteralPath $dir)) {
            New-Item -ItemType Directory -Path $dir -Force | Out-Null
        }
        $output | Out-File -FilePath $LogPath -Encoding utf8 -Append
    }
    if ($exit -ne 0) {
        $tail = ($output | Select-Object -Last 25) -join "`n"
        throw "Step '$Name' failed (exit $exit).`n$tail"
    }
    return $output
}

function Get-GoatSourceIdentity {
    param([Parameter(Mandatory)][string]$RepoRoot)

    $head = (& git -C $RepoRoot rev-parse HEAD 2>$null)
    if ($LASTEXITCODE -ne 0 -or -not $head) { $head = 'unknown' } else { $head = $head.Trim() }
    $status = & git -C $RepoRoot status --porcelain 2>$null
    $dirty = ($null -ne $status -and @($status).Count -gt 0)

    $inputs = New-Object System.Collections.Generic.List[string]
    foreach ($top in @('Cargo.toml', 'Cargo.lock', 'rustfmt.toml')) {
        $p = Join-Path $RepoRoot $top
        if (Test-Path -LiteralPath $p) { $inputs.Add($p) }
    }
    foreach ($dirName in @('crates', 'island', 'scripts')) {
        $d = Join-Path $RepoRoot $dirName
        if (-not (Test-Path -LiteralPath $d)) { continue }
        Get-ChildItem -LiteralPath $d -Recurse -File -Force | Where-Object {
            $_.FullName -notmatch '\\(target|out|\.git|docs\\pictures)\\' -and
            $_.Extension -in @('.rs', '.toml', '.txt', '.ico', '.png', '.manifest', '.xml', '.ps1', '.psm1')
        } | ForEach-Object { $inputs.Add($_.FullName) }
    }

    $sorted = $inputs | Sort-Object -Unique
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        foreach ($file in $sorted) {
            $rel = $file.Substring($RepoRoot.Length).TrimStart('\').Replace('\', '/')
            $relBytes = [System.Text.Encoding]::UTF8.GetBytes($rel + "`n")
            $null = $sha.TransformBlock($relBytes, 0, $relBytes.Length, $relBytes, 0)
            $fileHash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
            $hashBytes = [System.Text.Encoding]::UTF8.GetBytes($fileHash + "`n")
            $null = $sha.TransformBlock($hashBytes, 0, $hashBytes.Length, $hashBytes, 0)
        }
        $null = $sha.TransformFinalBlock(@(), 0, 0)
        $fingerprint = ([System.BitConverter]::ToString($sha.Hash)).Replace('-', '').ToLowerInvariant()
    } finally {
        $sha.Dispose()
    }

    $lockHash = ''
    $lockPath = Join-Path $RepoRoot 'Cargo.lock'
    if (Test-Path -LiteralPath $lockPath) {
        $lockHash = (Get-FileHash -LiteralPath $lockPath -Algorithm SHA256).Hash.ToLowerInvariant()
    }

    $version = '0.0.0'
    $cargoToml = Join-Path $RepoRoot 'Cargo.toml'
    if (Test-Path -LiteralPath $cargoToml) {
        $m = Select-String -LiteralPath $cargoToml -Pattern '^\s*version\s*=\s*"([^"]+)"' | Select-Object -First 1
        if ($m) { $version = $m.Matches[0].Groups[1].Value }
    }

    return [pscustomobject]@{
        Commit             = $head
        Dirty              = $dirty
        BuildInputSha256   = $fingerprint
        CargoLockSha256    = $lockHash
        Version            = $version
        InputFileCount     = @($sorted).Count
    }
}

function Enter-GoatBuildLock {
    param([Parameter(Mandatory)][string]$StagingDir)
    if (-not (Test-Path -LiteralPath $StagingDir)) {
        New-Item -ItemType Directory -Path $StagingDir -Force | Out-Null
    }
    $lockPath = Join-Path $StagingDir 'build.lock'
    if (Test-Path -LiteralPath $lockPath) {
        $existingPid = 0
        try {
            $raw = (Get-Content -LiteralPath $lockPath -Raw).Trim()
            [void][int]::TryParse($raw, [ref]$existingPid)
        } catch {}
        if ($existingPid -gt 0 -and (Get-Process -Id $existingPid -ErrorAction SilentlyContinue)) {
            throw "Another GOAT build is already running (PID $existingPid, lock $lockPath)."
        }
        Remove-Item -LiteralPath $lockPath -Force -ErrorAction SilentlyContinue
    }
    $stream = [System.IO.File]::Open($lockPath, [System.IO.FileMode]::CreateNew, [System.IO.FileAccess]::Write, [System.IO.FileShare]::Read)
    $bytes = [System.Text.Encoding]::ASCII.GetBytes("$PID`n")
    $stream.Write($bytes, 0, $bytes.Length)
    $stream.Flush()
    return [pscustomobject]@{ Path = $lockPath; Stream = $stream }
}

function Exit-GoatBuildLock {
    param($Lock)
    if ($null -eq $Lock) { return }
    try { $Lock.Stream.Dispose() } catch {}
    Remove-Item -LiteralPath $Lock.Path -Force -ErrorAction SilentlyContinue
}

function Test-GoatPeBinary {
    param([Parameter(Mandatory)][string]$ExePath)
    if (-not (Test-Path -LiteralPath $ExePath)) {
        throw "Artifact not found: $ExePath"
    }
    $item = Get-Item -LiteralPath $ExePath
    if ($item.Length -le 4096) {
        throw "Artifact unexpectedly small ($($item.Length) bytes): $ExePath"
    }
    $fs = [System.IO.File]::OpenRead($ExePath)
    try {
        $br = New-Object System.IO.BinaryReader($fs)
        $mz = $br.ReadUInt16()
        if ($mz -ne 0x5A4D) { throw "Invalid PE header (missing MZ): $ExePath" }
        $fs.Position = 0x3C
        $peOffset = $br.ReadUInt32()
        $fs.Position = $peOffset
        $peSig = $br.ReadUInt32()
        if ($peSig -ne 0x00004550) { throw "Invalid PE signature: $ExePath" }
        $machine = $br.ReadUInt16()
        $arch = switch ($machine) {
            0x8664 { 'x86_64' }
            0xAA64 { 'aarch64' }
            default { ('0x{0:X4}' -f $machine) }
        }
    } finally {
        $fs.Dispose()
    }

    $vi = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($ExePath)
    $sig = Get-AuthenticodeSignature -FilePath $ExePath
    $sigStatus = if ($sig.Status -eq 'Valid') {
        "SIGNED_VALID ($($sig.SignerCertificate.Subject))"
    } elseif ($sig.Status -eq 'NotSigned') {
        'UNSIGNED_DEV_CANDIDATE'
    } else {
        "SIGNATURE_$($sig.Status.ToString().ToUpperInvariant())"
    }
    $sha256 = (Get-FileHash -LiteralPath $ExePath -Algorithm SHA256).Hash.ToLowerInvariant()

    return [pscustomobject]@{
        Path            = $ExePath
        SizeBytes       = $item.Length
        Arch            = $arch
        FileVersion     = $vi.FileVersion
        ProductName     = $vi.ProductName
        SignatureStatus = $sigStatus
        Sha256          = $sha256
    }
}

function Write-AtomicFile {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string]$Content
    )
    $dir = Split-Path -Parent $Path
    if ($dir -and -not (Test-Path -LiteralPath $dir)) {
        New-Item -ItemType Directory -Path $dir -Force | Out-Null
    }
    $tmp = Join-Path $dir (".tmp-" + [System.Guid]::NewGuid().ToString('N'))
    [System.IO.File]::WriteAllText($tmp, $Content, (New-Object System.Text.UTF8Encoding($false)))
    Move-Item -LiteralPath $tmp -Destination $Path -Force
}

function Save-GoatLkg {
    param(
        [Parameter(Mandatory)][string]$CurrentExe,
        [Parameter(Mandatory)][string]$LkgDir,
        [int]$Keep = 3
    )
    if (-not (Test-Path -LiteralPath $CurrentExe)) { return $null }
    if (-not (Test-Path -LiteralPath $LkgDir)) {
        New-Item -ItemType Directory -Path $LkgDir -Force | Out-Null
    }
    $info = Test-GoatPeBinary -ExePath $CurrentExe
    $stamp = (Get-Date).ToUniversalTime().ToString('yyyyMMdd-HHmmss')
    $dest = Join-Path $LkgDir ("goat-$stamp-$($info.Sha256.Substring(0, 8)).exe")
    Copy-Item -LiteralPath $CurrentExe -Destination $dest -Force
    $existing = @(Get-ChildItem -LiteralPath $LkgDir -Filter 'goat-*.exe' | Sort-Object LastWriteTimeUtc -Descending)
    if ($existing.Count -gt $Keep) {
        $existing | Select-Object -Skip $Keep | Remove-Item -Force -ErrorAction SilentlyContinue
    }
    return $dest
}

Export-ModuleMember -Function *
