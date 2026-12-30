# GOAT Suite — Build Pipeline (V3.1 B01–B07)

## Toolchain Requirements
- Windows 11 x64 (primary target), Rust stable MSVC (`x86_64-pc-windows-msvc`, MSRV `1.90`, verified on `1.99.1`), Visual Studio Build Tools + Windows SDK.
- All commands use `--locked` so `Cargo.lock` is never silently mutated.

## Local Commands

```powershell
# Fast iterative build -> out/dev/goat.exe
.\scripts\build.ps1 -Mode Dev

# Mandatory task-end gate: check + clippy (-D warnings) + tests + release build -> out/goat.exe
.\scripts\build.ps1 -Mode Task -TaskId M1

# Full release candidate verification
.\scripts\build.ps1 -Mode ReleaseCandidate -TaskId RC

# Verify existing out/goat.exe and out/build-info.json without rebuilding
.\scripts\verify.ps1

# Preview or execute local LKG rollback (out/.lkg/)
.\scripts\rollback.ps1 -WhatIf
.\scripts\rollback.ps1

# Optional manual dev watcher (never registers startup/services)
.\scripts\watch.ps1
```

## Artifact & Locking Rules
- `scripts/build.ps1` acquires a single-instance lock at `out/.staging/build.lock`, fingerprints all build inputs before and after compilation (rejecting `STALE_SOURCE` if files changed mid-build), verifies PE header (`x86_64`) and SHA-256, backs up the previous `out/goat.exe` into `out/.lkg/` (keeping latest 3), and writes `out/build-info.json` and `out/SHA256SUMS.txt` atomically.
- If `out/goat.exe` is locked by a running instance, the script **never** kills it: it preserves the verified staged binary in `out/.staging/`, records `delivery_status = "PENDING_LOCKED"`, `out_updated = false`, and instructs the user to run `.\out\goat.exe --quit`.

## CI / CD Workflows (`.github/workflows/`)
- `ci.yml`: Automatic Windows x64 check, Clippy, unit tests, release build, and downloadable unsigned CI artifact (`GOAT-<sha>-x64-release`). Does not push to `main` or publish releases.
- `security.yml`: Weekly and dependency-change `cargo tree -d --locked` + `cargo audit`.
- `release.yml`: Manual `workflow_dispatch` gated by the `production-release` environment; validates tag == `Cargo.toml` version, builds and verifies unsigned metadata/SHA-256, submits the artifact to SignPath (`signpath/github-action-submit-signing-request@v3`) when `SIGNPATH_ORGANIZATION_ID` is configured, verifies the returned Authenticode signature (`SignPath Foundation`) and timestamp, recomputes `SHA256SUMS.txt` on the signed binary, and optionally creates a **draft** GitHub Release (`publish_draft_release=true`).

### SignPath Foundation Configuration (`production-release` environment)
- **Secret:** `SIGNPATH_API_TOKEN`
- **Variables:** `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG`, `SIGNPATH_SIGNING_POLICY_SLUG`
- Policy documentation: [CODE_SIGNING_POLICY.md](../../CODE_SIGNING_POLICY.md), [PRIVACY.md](../../PRIVACY.md), [SECURITY.md](../../SECURITY.md).
