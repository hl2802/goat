# GOAT Suite — Code & Manifest Signing Setup (`SIGNING_SETUP.md`)

**Status:** Authenticode signing via SignPath Foundation and production ECDSA P-256 manifest signing are **`BLOCKED`** pending owner key provisioning, SignPath Foundation eligibility approval, and `production-release` environment configuration. Local developer builds remain `UNSIGNED_DEV_CANDIDATE`.

---

## 1. Key Custody Rules

1. **Zero secrets or private keys in Git:**
   - Never commit signing keys, `.pfx`/`.p12` certificates, ECDSA private keys, or API tokens to the repository.
   - Local release-signing key material (when provisioned by the owner) MUST live outside the repository working tree in a dedicated sibling custody directory: `..\goat-Keys` (with restrictive NTFS ACLs limited to the maintainer account).
2. **Public trust roots only in source:**
   - `crates/core/src/release.rs::PRODUCTION_UPDATE_KEY` (`Option<&str>`) holds only the 128-hex-char uncompressed ECDSA P-256 **public** key (`X || Y`) once provisioned; it currently remains `None`.
   - `island/res/update-key.txt` holds only the public key referenced by `island/src/update/offer.rs` for standalone/fixture verification while `island/src/update/mod.rs::FEED` remains `None`.
3. **CI / GitHub Actions provenance:**
   - Per [`CODE_SIGNING_POLICY.md`](../../CODE_SIGNING_POLICY.md), only official `x86_64-pc-windows-msvc` binaries compiled by [`.github/workflows/release.yml`](../../.github/workflows/release.yml) from a tagged commit on `main` are submitted for Authenticode signing. Local developer binaries (`out/goat.exe`, `out/.staging/*.exe`) are never submitted to SignPath.

---

## 2. Authenticode Signing via SignPath Foundation

The release workflow [`.github/workflows/release.yml`](../../.github/workflows/release.yml) is already wired for manual `workflow_dispatch` gated by the GitHub `production-release` environment, but signing is currently **`BLOCKED`** per [`docs/audit/SIGNPATH_READINESS.md`](../audit/SIGNPATH_READINESS.md):

- **Current SignPath readiness:** Eligibility not yet established; formal application not submitted; no certificate or approval issued.
- **Prerequisite blockers before enabling SignPath:**
  1. Complete maintainer legal/contact verification, MFA enforcement on GitHub + SignPath, and repository branch/environment protection rules on `main` and `production-release`.
  2. Supply canonical upstream URLs, license/SBOM clearance (GPL-3.0-only root + MIT/Apache crates + CC0/MIT icon assets), and upstream attribution evidence (`taskbar` / `Island` bases) to SignPath Foundation.
  3. Establish an initial clean CI-built versioned release candidate and complete PE metadata fail-closed checks in `crates/shell/build.rs`.
  4. Receive formal SignPath Foundation approval and create project + signing policy in SignPath.

### Required `production-release` Environment Configuration (After Approval Only)

Once approved by SignPath Foundation and authorized by the repository owner, configure the `production-release` GitHub environment:

| Kind | Name | Purpose |
| --- | --- | --- |
| Secret | `SIGNPATH_API_TOKEN` | Scoped SignPath CI submission token |
| Variable | `SIGNPATH_ORGANIZATION_ID` | SignPath organization UUID (gates the `signpath/github-action-submit-signing-request@v3` step) |
| Variable | `SIGNPATH_PROJECT_SLUG` | SignPath project slug |
| Variable | `SIGNPATH_SIGNING_POLICY_SLUG` | SignPath manual-approval signing policy slug |

### Automated Post-Sign Verification in `release.yml`

When `SIGNPATH_ORGANIZATION_ID` is non-empty, `.github/workflows/release.yml` enforces:
1. `.\scripts\verify.ps1 -ExePath <signed goat.exe>` (PE architecture `x86_64`, version, product).
2. `Get-AuthenticodeSignature` check requiring:
   - `Status -eq 'Valid'`
   - `TimeStamperCertificate` present (trusted RFC 3161 / Authenticode timestamp)
   - `SignerCertificate.Subject -match 'SignPath Foundation'`
3. Recomputes `SHA256SUMS.txt` over the **signed** `goat.exe` (never the pre-sign hash) and attaches `LICENSE`, `CHANGELOG.md`, and `CODE_SIGNING_POLICY.md`.

---

## 3. ECDSA P-256 Manifest Signing Provisioning Checklist

Enabling self-update (`AUTO_INSTALL_ENABLED`) requires a two-layer trust model: **Authenticode** on the binary plus an **ECDSA P-256 signed manifest** (`SignedManifest`, schema v1 in `crates/core/src/release.rs`).

### Provisioning Checklist (Currently `BLOCKED` / Unprovisioned)

- [ ] **Generate P-256 keypair in `..\goat-Keys`:** Use Windows CNG / HSM / offline key tool to generate an ECDSA NIST P-256 keypair; export the 64-byte raw public point (`X || Y` = 128 lowercase hex chars, matching `BCRYPT_ECDSA_PUBLIC_P256_MAGIC` / `BCRYPT_ECCPUBLIC_BLOB` in `crates/shell/src/update.rs::verify_ecdsa_p256_sha256`). Keep the private key offline in `..\goat-Keys` with backup custody.
- [ ] **Embed public key:** Set `crates/core/src/release.rs::PRODUCTION_UPDATE_KEY = Some("<128-hex-public-key>")`.
- [ ] **Sign canonical payload:** For each release, construct `manifest_payload(&SignedManifest)` (`goat-manifest-v1\n...`, lowercased `sha256` of the **SignPath-signed** `goat.exe`) and sign SHA-256(payload) with the P-256 private key to produce the 128-hex-char `r || s` `signature`.
- [ ] **Verify offline before enabling:** Run `verify_manifest_bytes` against the production manifest and `PRODUCTION_UPDATE_KEY`, and verify `verify_downloaded_payload` against the signed `goat.exe`.
- [ ] **Flip updater gate (owner authorization required):** Only after Authenticode signing, manifest signing, and VM handover/rollback tests pass, set `crates/shell/src/update.rs::AUTO_INSTALL_ENABLED = true` in a dedicated reviewed PR.

---

## 4. Microsoft Store MSIX vs. Portable EXE Separation

GOAT maintains a clean compile-time and distribution boundary between portable/installed Win32 EXE builds and Microsoft Store MSIX builds:

| Aspect | Portable / Win32 EXE (Default) | Microsoft Store MSIX (`--features store`) |
| --- | --- | --- |
| Build command | `cargo build --locked --release --bin goat` | `cargo test -p goat-island --features store --locked` (Store packaging via `island/package/store/AppxManifest.xml`) |
| Feature flag | `STORE = false` (`island/src/store.rs`) | `STORE = cfg!(feature = "store")` (`true`) |
| Binary updates | Read-only GitHub check (`CHECK_UPDATES_ENABLED = true`); future signed manifest + `--handover` (`AUTO_INSTALL_ENABLED = false`) | Self-updater & `setup` disabled; `check_now()` opens `ms-windows-store://downloadsandupdates`; `come_back_after_updates()` uses `RegisterApplicationRestart` (in `standalone` feature) |
| Data directory | `%LOCALAPPDATA%\goat` (and `Island/` subdir) | `ApplicationData::Current().LocalFolder()` when packaged |
| Autostart | Limited, per-user logon task (`crates/shell/src/startup.rs`). The previous Run entry is removed after successful registration. | `Windows.ApplicationModel.StartupTask` (`TaskId="goat"`, verified by `island/src/store.rs::tests::the_manifest_names_the_same_startup_task`) |
| Registry-backed Quick Controls (e.g., Nearby Sharing / Night Light) | Direct `RegSetKeyValueW` (`island/src/controls/registry.rs`) | Out-of-process `System32\reg.exe` (`by_reg_exe`) with `CREATE_NO_WINDOW` so MSIX virtualized registry does not swallow user settings |
| Authenticode signing | SignPath Foundation (`CODE_SIGNING_POLICY.md`) | Microsoft Store Partner Center ingestion signing |
