# Code Signing Policy

Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

This policy describes how official Windows binaries for **goat** (`https://github.com/hl2802/goat`) are built, reviewed, signed, and verified.

## Scope of Signed Artifacts

- **Signed binaries:** Only official Windows x64 release binaries (`goat.exe`) built from this public repository (`hl2802/goat`) are submitted for code signing.
- **Automated build provenance:** Every signed binary is compiled exclusively by GitHub Actions ([`.github/workflows/release.yml`](.github/workflows/release.yml)) from a commit on `main` whose tag matches the workspace version in `Cargo.toml`. Binaries compiled locally on developer machines are never submitted to SignPath.
- **Third-party components:** Third-party dependencies are compiled from public crates locked in `Cargo.lock` and audited via [`.github/workflows/security.yml`](.github/workflows/security.yml). No closed-source or proprietary binaries are bundled or re-signed.

## Team Roles and Governance

All maintainers with repository write access or signing approval permissions enforce mandatory two-factor authentication (2FA / MFA) on both GitHub and SignPath.

- **Committers and Reviewers:** [`@hl2802`](https://github.com/hl2802) — Responsible for code review, dependency audits, and merging changes to `main`.
- **Approvers:** [`@hl2802`](https://github.com/hl2802) — Responsible for manually reviewing build provenance and approving each code signing request in SignPath before a release binary is signed.

## Privacy Policy

This program does not include accounts, advertising, or telemetry, and will not transfer information to external networked systems unless explicitly enabled or requested by the user (such as weather location lookup, optional wallpaper/lyrics fetching, user-configured calendar links, or update checks against GitHub Releases).

See [PRIVACY.md](PRIVACY.md) for the complete list of local storage and optional network requests.

## Verifying a Signed Binary

Every signed release includes `goat.exe` and `SHA256SUMS.txt` (computed from the signed binary).

1. **Windows File Properties:** Right-click `goat.exe` → **Properties** → **Digital Signatures** → confirm the signer is **SignPath Foundation** with a valid timestamp.
2. **PowerShell Verification:**

```powershell
Get-AuthenticodeSignature .\goat.exe | Format-List Status, SignerCertificate, TimeStamperCertificate
Get-FileHash .\goat.exe -Algorithm SHA256
```

`Status` must be `Valid`, `SignerCertificate` must identify **SignPath Foundation**, `TimeStamperCertificate` must be present, and the SHA-256 hash must match `SHA256SUMS.txt`.

## Reporting Security Issues

If you suspect a compromised build, signature issue, or security vulnerability, please follow [SECURITY.md](SECURITY.md) to report it privately.
