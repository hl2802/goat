# GOAT Suite — Update Protocol (`UPDATE_PROTOCOL.md`)

**Status:** Signed manifest verifier, payload bounds, isolated staging, authenticated `--handover`, and rollback logic are implemented and unit/fixture-tested (`PASS`). Live OTA auto-installation remains **fail-closed** (`AUTO_INSTALL_ENABLED = false`, `PRODUCTION_UPDATE_KEY = None`, `FEED = None`) until an owner signing trust root is provisioned and end-to-end signed release tests pass (**`BLOCKED`**).

---

## 1. Safety & Fail-Closed Gates

The updater separates **read-only release notifications** from **binary download and replacement**:

| Component | Symbol | Location | Current Value | Behavior |
| --- | --- | --- | --- | --- |
| Read-only check | `CHECK_UPDATES_ENABLED` | `crates/shell/src/update.rs` | `true` | Queries `https://api.github.com/repos/hl2802/goat/releases/latest` via `release::read`, notifies user of newer versions, opens release page in browser (`Act::Url(r.page.clone())`). |
| Auto-install gate | `AUTO_INSTALL_ENABLED` | `crates/shell/src/update.rs` | `false` | `update::fetch`, `update::handover`, and `update::handover_with_nonce` fail closed (`Err(...)` / `Answer::Nothing`). UI hides `"Update now"` and offers `"All changes"` browser link instead (`crates/shell/src/views/update.rs`). |
| Production manifest key | `PRODUCTION_UPDATE_KEY` | `crates/core/src/release.rs` | `None` | `verify_manifest_with_floor` returns `Err(ManifestError::UnprovisionedKey)` whenever `public_key_hex` is `None`. |
| Embedded Island feed | `FEED` | `island/src/update/mod.rs` | `None` | Disables Island standalone update polling/fetching (`sync` and `finish` return early when `STORE || FEED.is_none()`). |
| Microsoft Store build | `STORE` | `island/src/store.rs` | `cfg!(feature = "store")` | Store updates are managed exclusively by Microsoft Store (`ms-windows-store://downloadsandupdates`). |

---

## 2. Signed Manifest Schema v1 (`crates/core/src/release.rs`)

Schema version constant: `MANIFEST_SCHEMA_VERSION: u32 = 1`.

### 2.1 `SignedManifest` JSON Fields

```json
{
  "schema_version": 1,
  "version": "0.7.0",
  "channel": "stable",
  "arch": "x86_64",
  "asset_name": "goat.exe",
  "url": "https://github.com/hl2802/goat/releases/download/v0.7.0/goat.exe",
  "size": 9095168,
  "sha256": "<64 lowercase/uppercase hex chars>",
  "min_supported_version": "0.6.0",
  "issued_at": "2026-12-31T00:00:00Z",
  "signature": "<128 hex chars: ECDSA P-256 r || s>"
}
```

Verified output type: `VerifiedManifest` (stores parsed `Version`, normalized lowercase `sha256`, `min_supported_version`, `arch`, `asset_name`, `url`, `size`, `channel`, `issued_at`).

### 2.2 Canonical Signed Payload (`manifest_payload`)

The signature is computed and verified over the exact UTF-8 byte representation produced by `release::manifest_payload(&SignedManifest)`:

```text
goat-manifest-v1
<schema_version>
<version>
<channel>
<arch>
<asset_name>
<url>
<size>
<sha256_lowercase>
<min_supported_version>
<issued_at>
```

---

## 3. Cryptographic & Policy Verification Flow

Manifest verification is implemented in `crates/core/src/release.rs` (`verify_manifest_with`, `verify_manifest_with_floor`) and bound to Windows CNG in `crates/shell/src/update.rs` (`verify_manifest_bytes`, `verify_ecdsa_p256_sha256`).

### 3.1 Windows CNG ECDSA P-256 + SHA-256 (`verify_ecdsa_p256_sha256`)

1. Decodes `public_key_hex` (must be **128 hex chars** = 64-byte uncompressed ECDSA P-256 point `X || Y`) and `signature_hex` (must be **128 hex chars** = 64-byte raw signature `r || s`).
2. Computes SHA-256 digest of the canonical payload using `BCryptHash(BCRYPT_SHA256_ALG_HANDLE, ...)`.
3. Builds a `BCRYPT_ECCPUBLIC_BLOB` header (`BCRYPT_ECDSA_PUBLIC_P256_MAGIC` + `32u32` + `X || Y`), imports the key via `BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, ...)`, and frees it deterministically via RAII `CngKeyGuard` (`BCryptDestroyKey`).
4. Verifies the signature via `BCryptVerifySignature`.

### 3.2 Policy Checks & Fail-Closed Errors (`ManifestError`)

Every check rejects malformed or untrusted manifests before any download or file write:

| Check | Rule | Rejection (`ManifestError`) |
| --- | --- | --- |
| Production trust root | `public_key_hex.is_some()` | `UnprovisionedKey` |
| Public key format | 128 ASCII hex chars | `InvalidKey` |
| JSON & schema | Valid `SignedManifest`, `schema_version == 1` | `InvalidJson`, `UnsupportedSchema` |
| Asset name | `valid_asset_name`: `"goat.exe"` or `"goat-arm64.exe"` only (no `/`, `\`, `..`) | `InvalidAssetName` |
| Architecture | `current_arch` in `{"x86_64", "aarch64"}` and `m.arch == current_arch` | `ArchMismatch` |
| Version progression | Strict `major.minor.patch` (`Version::parse`), `version > current_version` | `BadVersion`, `NotNewer` |
| Anti-downgrade floor | `min_supported_version <= version` and `version >= min_version_floor` | `DowngradeBlocked` |
| HTTPS allowlist | `url` starts with `https://github.com/hl2802/goat/releases/download/`, non-empty suffix, no whitespace/control/`..` | `UntrustedUrl` |
| Payload size bound | `1 <= size <= LARGEST` (`LARGEST = 64 << 20` = 64 MiB) | `InvalidSize` |
| Digest format | 64 ASCII hex chars | `InvalidSha256` |
| Timestamp | Non-empty `issued_at`, no control characters | `EmptyIssuedAt` |
| Signature | 128 hex chars and `BCryptVerifySignature` returns `OK` | `InvalidSignature` |

*Note on Island standalone updater:* `island/src/update/offer.rs` retains its own CNG ECDSA P-256 verifier (`signed_by`, `KEY` from `island/res/update-key.txt`, `MAX_SIZE = 30 MiB`) for existing standalone unit tests (`offer::SIGNED`), while `island/src/update/mod.rs::FEED` remains `None` in embedded and portable builds.

---

## 4. Transport, Payload Verification & Isolated Staging

1. **HTTPS Transport (`crates/platform/src/web.rs`):**
   - `is_https_url` rejects empty, whitespace, control characters, hostless, or non-`https://` URLs.
   - WinHTTP enforces `WINHTTP_FLAG_SECURE` and `WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP` (blocks HTTPS→HTTP redirect downgrade), bounded timeouts (`5s` resolve/connect/send, `10s` receive, `30s` total `GET`, `90s` total `fetch`), and size caps (`MAX_JSON = 4 MiB`, `MAX_BYTES = 40 MiB` in `web::fetch`).
2. **Exact Byte Verification (`verify_downloaded_payload` in `crates/shell/src/update.rs`):**
   - Checks `bytes.len() as u64 == manifest.size`.
   - Computes SHA-256 via `goat_platform::util::sha256` (`BCryptHash`) and compares against `manifest.sha256.to_ascii_lowercase()`.
3. **Isolated Staging (`stage_verified_candidate` in `crates/shell/src/update.rs`):**
   - Re-runs `verify_downloaded_payload` and `release::valid_asset_name`.
   - Writes payload into an isolated per-process directory `<staging_root>/goat-stage-<pid>-<version>/<asset_name>` and calls `File::sync_all()` before returning the staged path.
   - `says()` probes the candidate with `--version` using `CREATE_NO_WINDOW`, null stdin/stderr, and a bounded `20s` timeout before swapping.

---

## 5. Authenticated `--handover` & Rollback State Machine

### 5.1 CLI Invocation & Identity Verification

```text
goat.exe --handover <pid:create_time:session_id> <version> [nonce]
```

1. `parse_handover_identity` strictly parses `<pid>:<create_time>:<session_id>` and rejects `pid == 0` or `create_time == 0`.
2. `parse_handover_request` validates strict semantic `<version>` (no leading `v`, no whitespace) and optional hex nonce (`release::valid_nonce`: 16..=128 ASCII hex chars).
3. `handover_with_nonce` checks `!AUTO_INSTALL_ENABLED` and **fails closed** while updates are disabled. When enabled in a future signed release:
   - Reads and validates `update-handover.json` (`HandoverState` in `crates/core/src/release.rs`: `schema_version == 1`, `parent_pid != 0`, `parent_create_time != 0`, `target_version`, `nonce`, `old_exe_name` matching `valid_plain_exe_name`, `issued_at_unix > 0`).
   - `validate_handover_state` requires exact equality on `(parent_pid, parent_create_time, parent_session_id)`, `target_version`, and `nonce`.
   - `util::open_verified(req.identity, PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION)` binds to the exact parent process creation time and session ID, eliminating PID-reuse races.

### 5.2 Rollback Semantics (`simulate_handover_rollback` & `release::Memory`)

1. Before replacement, the previous executable is renamed to `<exe>.old.exe` (`old(exe_path)`).
2. If the new candidate fails its startup health check (`health_check_ok == false`):
   - Quarantines/removes the failed candidate (`<exe>` via `.new.exe` rename + delete).
   - Atomically renames `<exe>.old.exe` back to `<exe>`.
   - Updates `Memory` in `update.json` (`crates/core/src/release.rs`) with `memory.failed = failed_version.to_string()`.
3. On next launch, `Memory::begin(Version::own())` detects the non-empty `failed` field, clears it, and returns `Some(News::Failed(version))` so the shell informs the user once that the update rolled back.
4. Once the new binary starts cleanly, `update::clean()` / `clean_beside()` removes residual `.new.exe` and `.old.exe` files after `make_room()` waits for the handover watcher to exit.

---

## 6. Current Readiness & `BLOCKED` Gates

| Gate | Status | Notes |
| --- | --- | --- |
| Manifest schema, CNG ECDSA P-256 verification, downgrade/arch/URL/hash/staging/handover/rollback unit & fixture tests | **PASS** | Covered by `crates/core/src/release.rs` (`8` tests) and `crates/shell/src/update.rs` (`7` tests) in workspace suite (`exit 0`). |
| Production key provisioning (`PRODUCTION_UPDATE_KEY`) | **`BLOCKED`** | Key remains `None`; requires owner HSM/key custody generation (`..\goat-Keys`) and explicit authorization. |
| Live signed OTA upgrade & rollback in Windows VM | **`BLOCKED`** | Requires provisioned `PRODUCTION_UPDATE_KEY`, SignPath Authenticode signing, `AUTO_INSTALL_ENABLED = true`, and a clean Windows 11 VM test harness. |
