# Security Policy

## Supported Versions

Only the latest release of **goat** from [`hl2802/goat`](https://github.com/hl2802/goat/releases) receives security fixes.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately via **GitHub Security Advisories**:
`https://github.com/hl2802/goat/security/advisories/new`

Please include:

- A description of the vulnerability and its potential impact.
- Steps to reproduce, including the goat version (`.\goat.exe --diagnostics`) and Windows version.
- Whether the binary was downloaded from GitHub Releases or built from source.

## Release Integrity & Code Signing

- Official release binaries are built exclusively in GitHub Actions and signed via SignPath Foundation as documented in [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md).
- Automatic update installation is disabled (`AUTO_INSTALL_ENABLED=false`) until production signing verification is active.
- Dependency security audits run via [`.github/workflows/security.yml`](.github/workflows/security.yml).
