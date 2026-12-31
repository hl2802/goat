//! Updating. The new version is fetched, checked and tried before anything is replaced. The old file
//! stays next to it, and that old program watches over the first seconds of the new one: if it does not
//! start, everything goes back to how it was.
use crate::jobs::{Link, Msg};
use goat_core::i18n::tr;
use goat_core::release::{
    self, HandoverState, ManifestError, Release, VerifiedManifest, Version, LARGEST, REPO,
};
use goat_platform::util::{self, sha256, thread, ProcessIdentity};
use goat_platform::web;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use windows::Win32::Security::Cryptography::{
    BCryptDestroyKey, BCryptHash, BCryptImportKeyPair, BCryptVerifySignature, BCRYPT_ECCPUBLIC_BLOB,
    BCRYPT_ECDSA_P256_ALG_HANDLE, BCRYPT_ECDSA_PUBLIC_P256_MAGIC, BCRYPT_FLAGS, BCRYPT_KEY_HANDLE,
    BCRYPT_SHA256_ALG_HANDLE,
};
use windows::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, DETACHED_PROCESS};

/// Read-only release checks notify users of newer versions on GitHub (`hl2802/goat`).
pub const CHECK_UPDATES_ENABLED: bool = true;
/// Automatic binary download and `--handover` replacement remain fail-closed until
/// signed manifest / Authenticode verification is configured.
pub const AUTO_INSTALL_ENABLED: bool = false;

#[cfg_attr(not(test), allow(dead_code))]
struct CngKeyGuard(BCRYPT_KEY_HANDLE);
impl Drop for CngKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = BCryptDestroyKey(self.0);
            }
        }
    }
}

#[cfg_attr(not(test), allow(dead_code))]
fn unhex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim().as_bytes();
    if !s.len().is_multiple_of(2) {
        return None;
    }
    s.as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let text = std::str::from_utf8(pair).ok()?;
            u8::from_str_radix(text, 16).ok()
        })
        .collect()
}

/// Verifies an ECDSA P-256 signature over SHA-256(message) using Windows CNG.
/// `public_key_hex` must be 128 hex chars (X || Y) and `signature_hex` 128 hex chars (r || s).
#[cfg_attr(not(test), allow(dead_code))]
pub fn verify_ecdsa_p256_sha256(public_key_hex: &str, message: &[u8], signature_hex: &str) -> bool {
    let (Some(point), Some(sig)) = (unhex(public_key_hex), unhex(signature_hex)) else {
        return false;
    };
    if point.len() != 64 || sig.len() != 64 {
        return false;
    }
    let mut hash = [0u8; 32];
    if unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, message, &mut hash) }.is_err() {
        return false;
    }
    let mut blob = Vec::with_capacity(8 + 64);
    blob.extend_from_slice(&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
    blob.extend_from_slice(&32u32.to_le_bytes());
    blob.extend_from_slice(&point);

    unsafe {
        let mut raw_key = BCRYPT_KEY_HANDLE::default();
        if BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, BCRYPT_ECCPUBLIC_BLOB, &mut raw_key, &blob, 0).is_err() {
            return false;
        }
        let key = CngKeyGuard(raw_key);
        BCryptVerifySignature(key.0, None, &hash, &sig, BCRYPT_FLAGS(0)).is_ok()
    }
}

/// Verifies a signed update manifest JSON string using Windows CNG ECDSA P-256.
#[cfg_attr(not(test), allow(dead_code))]
pub fn verify_manifest_bytes(
    json: &str,
    public_key_hex: Option<&str>,
    current_version: Version,
    current_arch: &str,
) -> Result<VerifiedManifest, ManifestError> {
    release::verify_manifest_with(json, public_key_hex, current_version, current_arch, verify_ecdsa_p256_sha256)
}

/// Verifies downloaded payload bytes against a verified manifest's exact size and SHA-256 digest.
#[cfg_attr(not(test), allow(dead_code))]
pub fn verify_downloaded_payload(manifest: &VerifiedManifest, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() as u64 != manifest.size {
        return Err(format!("payload size mismatch: expected {}, got {}", manifest.size, bytes.len()));
    }
    let actual_hash = sha256(bytes);
    if actual_hash.is_empty() || actual_hash != manifest.sha256.to_ascii_lowercase() {
        return Err("payload SHA-256 digest mismatch".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandoverRequest {
    pub identity: ProcessIdentity,
    pub version: Version,
    pub nonce: Option<String>,
}

fn parse_strict_version(version_str: &str) -> Option<Version> {
    let trimmed = version_str.trim();
    if trimmed != version_str || trimmed.starts_with('v') {
        return None;
    }
    Version::parse(trimmed)
}

/// Parses `--handover <pid> <version>` strictly without executing any path or command.
#[cfg_attr(not(test), allow(dead_code))]
pub fn parse_handover_args(pid_str: &str, version_str: &str) -> Option<(u32, String)> {
    let pid: u32 = pid_str.parse().ok()?;
    if pid == 0 {
        return None;
    }
    let version = parse_strict_version(version_str)?;
    Some((pid, version.to_string()))
}

/// Parses `<pid>:<create_time>:<session_id>` strictly, rejecting zero PID or zero creation time.
pub fn parse_handover_identity(target_str: &str) -> Option<ProcessIdentity> {
    let parts: Vec<&str> = target_str.trim().split(':').collect();
    if target_str.trim() != target_str || parts.len() != 3 {
        return None;
    }
    let pid: u32 = parts[0].parse().ok()?;
    let create_time: u64 = parts[1].parse().ok()?;
    let session_id: u32 = parts[2].parse().ok()?;
    if pid == 0 || create_time == 0 {
        return None;
    }
    Some(ProcessIdentity { pid, create_time, session_id })
}

/// Parses `--handover <pid:create_time:session_id> <version> [nonce]`.
pub fn parse_handover_request(target_str: &str, version_str: &str, nonce_str: &str) -> Option<HandoverRequest> {
    let identity = parse_handover_identity(target_str)?;
    let version = parse_strict_version(version_str)?;
    let nonce = if nonce_str.is_empty() {
        None
    } else if release::valid_nonce(nonce_str) {
        Some(nonce_str.to_string())
    } else {
        return None;
    };
    Some(HandoverRequest { identity, version, nonce })
}

/// Validates a persisted `HandoverState` against an authenticated CLI handover request.
pub fn validate_handover_state(state: &HandoverState, req: &HandoverRequest) -> Result<(), String> {
    state.validate()?;
    if state.parent_pid != req.identity.pid
        || state.parent_create_time != req.identity.create_time
        || state.parent_session_id != req.identity.session_id
    {
        return Err("handover parent process identity mismatch".into());
    }
    if Version::parse(&state.target_version) != Some(req.version) {
        return Err("handover target version mismatch".into());
    }
    if req.nonce.as_deref() != Some(state.nonce.as_str()) {
        return Err("handover nonce missing or mismatched".into());
    }
    Ok(())
}

/// Fail-closed handover entry point: validates arguments and refuses to swap binaries
/// while signed update verification is disabled.
#[cfg_attr(not(test), allow(dead_code))]
pub fn handover(pid_str: &str, version_str: &str) -> Result<(), String> {
    let (_pid, _version) = parse_handover_args(pid_str, version_str).ok_or_else(|| "invalid --handover arguments".to_string())?;
    if !AUTO_INSTALL_ENABLED {
        return Err("updates are disabled in this build (signed manifest verification required)".into());
    }
    Err("signed handover verification is not configured".into())
}

/// Authenticated `--handover <pid:create_time:session_id> <version> [nonce]` entry point.
/// Remains fail-closed while `AUTO_INSTALL_ENABLED` is `false`.
pub fn handover_with_nonce(target_str: &str, version_str: &str, nonce_str: &str) -> Result<(), String> {
    let req = parse_handover_request(target_str, version_str, nonce_str).ok_or_else(|| "invalid --handover arguments".to_string())?;
    if !AUTO_INSTALL_ENABLED {
        return Err("updates are disabled in this build (signed manifest verification required)".into());
    }
    let state_json = std::fs::read_to_string(crate::app::file("update-handover.json"))
        .map_err(|e| format!("missing handover state file: {e}"))?;
    let state = HandoverState::from_json(&state_json)?;
    validate_handover_state(&state, &req)?;
    let _verified_parent = util::open_verified(
        req.identity,
        windows::Win32::System::Threading::PROCESS_SYNCHRONIZE
            | windows::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION,
    )
    .ok_or_else(|| "handover parent process identity verification failed".to_string())?;
    Err("signed handover state machine is not enabled".into())
}

/// Stages a verified payload into an isolated per-process directory after confirming exact size and SHA-256.
#[cfg_attr(not(test), allow(dead_code))]
pub fn stage_verified_candidate(staging_root: &Path, manifest: &VerifiedManifest, bytes: &[u8]) -> Result<PathBuf, String> {
    verify_downloaded_payload(manifest, bytes)?;
    if !release::valid_asset_name(&manifest.asset_name) {
        return Err("invalid asset name for staging".into());
    }
    let dir = staging_root.join(format!("goat-stage-{}-{}", std::process::id(), manifest.version));
    std::fs::create_dir_all(&dir).map_err(|e| format!("failed to create staging directory: {e}"))?;
    let staged_path = dir.join(&manifest.asset_name);
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&staged_path).map_err(|e| format!("failed to create staged binary: {e}"))?;
        f.write_all(bytes).map_err(|e| format!("failed to write staged binary: {e}"))?;
        f.sync_all().map_err(|e| format!("failed to sync staged binary: {e}"))?;
    }
    Ok(staged_path)
}

/// Simulates handover startup health-check rollback: if `health_check_ok` is `false`, restores `.old.exe`
/// back to `exe_path` and records `failed_version` in `Memory` (`update.json`).
#[cfg_attr(not(test), allow(dead_code))]
pub fn simulate_handover_rollback(
    exe_path: &Path,
    memory_path: &Path,
    failed_version: Version,
    health_check_ok: bool,
) -> Result<bool, String> {
    if health_check_ok {
        return Ok(false);
    }
    let old_path = old(exe_path);
    if !old_path.exists() {
        return Err("rollback backup executable (.old.exe) does not exist".into());
    }
    if exe_path.exists() {
        let broken = new(exe_path);
        let _ = std::fs::remove_file(&broken);
        std::fs::rename(exe_path, &broken).map_err(|e| format!("failed to quarantine failed candidate: {e}"))?;
        let _ = std::fs::remove_file(&broken);
    }
    std::fs::rename(&old_path, exe_path).map_err(|e| format!("failed to restore previous executable: {e}"))?;

    let mut memory: release::Memory = if memory_path.exists() {
        goat_core::store::load(memory_path)
    } else {
        release::Memory::default()
    };
    memory.failed = failed_version.to_string();
    goat_core::store::save(memory_path, &memory).map_err(|e| format!("failed to record failed update version: {e}"))?;
    Ok(true)
}

/// What came of looking for a new version.
pub enum Answer {
    Newest(Release),
    /// There is no release, or none this program could use.
    Nothing,
    Silence,
}

/// What is remembered between two runs.
pub fn memory_file() -> PathBuf {
    crate::app::file("update.json")
}
fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
/// The files next to the program that updating needs: the one to come and the one before.
fn new(exe: &Path) -> PathBuf {
    exe.with_extension("new.exe")
}
fn old(exe: &Path) -> PathBuf {
    exe.with_extension("old.exe")
}
/// Once nobody needs them any more.
pub fn clean() {
    clean_beside(&exe());
}
pub fn clean_beside(exe: &Path) {
    for f in [new(exe), old(exe)] {
        let _ = std::fs::remove_file(f);
    }
}

pub fn look(link: &Link) {
    if !CHECK_UPDATES_ENABLED {
        return link.send(Msg::Release(Answer::Nothing));
    }
    let link = link.clone();
    thread("update", move || {
        let path = format!("repos/{REPO}/releases/latest");
        let text = match web::get(&format!("https://api.github.com/{path}")) {
            Err(e) if web::missing(&e) => Ok(None),
            r => r.map(Some),
        };
        link.send(Msg::Release(match text {
            Ok(t) => t.and_then(|t| release::read(&t)).map_or(Answer::Nothing, Answer::Newest),
            Err(_) => Answer::Silence,
        }));
    });
}

/// Fetch it and put it in place. When that has worked, this program only has to end.
pub fn fetch(link: &Link, r: Release, trial: bool) {
    // Keep auto-install fail-closed until signed verification is configured.
    if !AUTO_INSTALL_ENABLED {
        return link.send(Msg::Release(Answer::Nothing));
    }
    let link = link.clone();
    thread("update", move || {
        let done = bytes(&link, &r).and_then(|b| replace(&exe(), &b, &r, trial));
        link.send(Msg::Updated(done));
    });
}
fn bytes(link: &Link, r: &Release) -> Result<Vec<u8>, String> {
    let mut told = 0;
    let part = |n: usize| {
        let p = (n as u64 * 100 / r.size.max(1)).min(100);
        if p >= told + 2 {
            told = p;
            link.send(Msg::Fetched(p as f32 / 100.0));
        }
    };
    let b = web::fetch(&r.url, LARGEST as usize, part).map_err(|e| e.message())?;
    if b.len() as u64 != r.size || sha256(&b) != r.sum {
        return Err(tr("What arrived is not what was published").into());
    }
    Ok(b)
}

fn replace(exe: &Path, bytes: &[u8], r: &Release, trial: bool) -> Result<(), String> {
    let (new, old) = (new(exe), old(exe));
    let write = || {
        use std::io::Write;
        let mut f = std::fs::File::create(&new)?;
        f.write_all(bytes)?;
        f.sync_all()
    };
    // A folder that belongs to administrators, for example.
    write().map_err(|e| format!("{} {e}", tr("goat cannot change its own file:")))?;
    if says(&new).as_deref() != Some(&format!("{} {}", goat_core::APP, r.version)) {
        let _ = std::fs::remove_file(&new);
        return Err(tr("The new version does not start on this computer").into());
    }
    make_room(&old, Duration::from_secs(30));
    // Windows lets a program that is running be renamed, but not overwritten.
    let swapped = std::fs::rename(exe, &old).and_then(|_| std::fs::rename(&new, exe).inspect_err(|_| drop(std::fs::rename(&old, exe))));
    swapped.map_err(|e| format!("{} {e}", tr("goat cannot change its own file:")))?;
    let mut c = Command::new(&old);
    c.args(["--handover", &std::process::id().to_string(), &r.version.to_string()]).args(trial.then_some("--try"));
    c.creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0).spawn().map(drop).map_err(|e| {
        let _ = std::fs::rename(exe, &new);
        let _ = std::fs::rename(&old, exe);
        e.to_string()
    })
}
/// Right after an update the program before it still watches over this one, and Windows keeps the file of whatever is running.
fn make_room(old: &Path, time: Duration) {
    let since = Instant::now();
    while std::fs::remove_file(old).is_err() && old.exists() && since.elapsed() < time {
        std::thread::sleep(Duration::from_millis(200));
    }
}
/// What a program answers to `--version`, if it does so within a moment.
fn says(exe: &Path) -> Option<String> {
    let mut p = Command::new(exe).arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn().ok()?;
    // Whoever looks for viruses wants to see a new program first, and may take a while.
    let end = wait(&mut p, Duration::from_secs(20));
    if end.is_none() {
        let _ = p.kill();
    }
    let out = p.wait_with_output().ok()?;
    end.filter(|ok| *ok).map(|_| String::from_utf8_lossy(&out.stdout).trim().to_string())
}
/// `Some(true)`: it has ended well. `None`: it is still running after that time.
fn wait(p: &mut Child, time: Duration) -> Option<bool> {
    let since = Instant::now();
    loop {
        if let Ok(Some(s)) = p.try_wait() {
            return Some(s.success());
        }
        if since.elapsed() > time {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use goat_core::release::{
        manifest_payload, SignedManifest, MANIFEST_SCHEMA_VERSION, PRODUCTION_UPDATE_KEY,
    };
    use windows::Win32::Security::Cryptography::{
        BCryptExportKey, BCryptFinalizeKeyPair, BCryptGenerateKeyPair, BCryptSignHash,
    };

    fn to_hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    unsafe fn generate_test_keypair() -> (CngKeyGuard, String) {
        unsafe {
            let mut raw = BCRYPT_KEY_HANDLE::default();
            BCryptGenerateKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, &mut raw, 256, 0).ok().unwrap();
            let key = CngKeyGuard(raw);
            BCryptFinalizeKeyPair(key.0, 0).ok().unwrap();
            let mut needed = 0u32;
            BCryptExportKey(key.0, None, BCRYPT_ECCPUBLIC_BLOB, None, &mut needed, 0).ok().unwrap();
            let mut blob = vec![0u8; needed as usize];
            BCryptExportKey(key.0, None, BCRYPT_ECCPUBLIC_BLOB, Some(&mut blob), &mut needed, 0).ok().unwrap();
            assert_eq!(needed as usize, 8 + 64);
            (key, to_hex(&blob[8..]))
        }
    }

    unsafe fn sign_with_test_key(key: BCRYPT_KEY_HANDLE, message: &[u8]) -> String {
        unsafe {
            let mut hash = [0u8; 32];
            BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, message, &mut hash).ok().unwrap();
            let mut needed = 0u32;
            BCryptSignHash(key, None, &hash, None, &mut needed, BCRYPT_FLAGS(0)).ok().unwrap();
            let mut sig = vec![0u8; needed as usize];
            BCryptSignHash(key, None, &hash, Some(&mut sig), &mut needed, BCRYPT_FLAGS(0)).ok().unwrap();
            sig.truncate(needed as usize);
            assert_eq!(sig.len(), 64);
            to_hex(&sig)
        }
    }

    fn sign_manifest(key: BCRYPT_KEY_HANDLE, mut manifest: SignedManifest) -> SignedManifest {
        let payload = manifest_payload(&manifest);
        manifest.signature = unsafe { sign_with_test_key(key, payload.as_bytes()) };
        manifest
    }

    fn sample_manifest_for_payload(payload: &[u8]) -> SignedManifest {
        SignedManifest {
            schema_version: MANIFEST_SCHEMA_VERSION,
            version: "0.7.0".into(),
            channel: "stable".into(),
            arch: "x86_64".into(),
            asset_name: "goat.exe".into(),
            url: "https://github.com/hl2802/goat/releases/download/v0.7.0/goat.exe".into(),
            size: payload.len() as u64,
            sha256: sha256(payload),
            min_supported_version: "0.6.0".into(),
            issued_at: "2026-12-31T00:00:00Z".into(),
            signature: String::new(),
        }
    }

    #[test]
    fn handover_args_fail_closed_on_invalid_input_and_disabled_updates() {
        assert!(!AUTO_INSTALL_ENABLED);
        assert_eq!(PRODUCTION_UPDATE_KEY, None);
        assert!(parse_handover_args("", "0.6.0").is_none());
        assert!(parse_handover_args("0", "0.6.0").is_none());
        assert!(parse_handover_args("1234", "0.6").is_none());
        assert!(parse_handover_args("1234", "0.6.0;calc").is_none());
        assert_eq!(parse_handover_args("1234", "0.6.1"), Some((1234, "0.6.1".into())));
        assert!(handover("1234", "0.6.1").is_err(), "must fail closed while updates are disabled");
    }

    #[test]
    fn cng_signed_manifest_and_payload_verification_fixtures() {
        let (key, pub_hex) = unsafe { generate_test_keypair() };
        let payload = b"MZ-simulated-goat-binary-payload-v0.7.0";
        let signed = sign_manifest(key.0, sample_manifest_for_payload(payload));
        let json = serde_json::to_string(&signed).unwrap();

        // 1. Valid signed manifest + payload passes end-to-end.
        let verified = verify_manifest_bytes(&json, Some(&pub_hex), Version(0, 6, 0), "x86_64").unwrap();
        assert_eq!(verified.version, Version(0, 7, 0));
        assert!(verify_downloaded_payload(&verified, payload).is_ok());

        // 2. Production key unprovisioned fails closed.
        assert_eq!(
            verify_manifest_bytes(&json, PRODUCTION_UPDATE_KEY, Version(0, 6, 0), "x86_64"),
            Err(ManifestError::UnprovisionedKey)
        );

        // 3. Tampered signature fails.
        let mut bad_sig = signed.clone();
        let flipped = if bad_sig.signature.starts_with('0') { "1" } else { "0" };
        bad_sig.signature.replace_range(0..1, flipped);
        assert_eq!(
            verify_manifest_bytes(&serde_json::to_string(&bad_sig).unwrap(), Some(&pub_hex), Version(0, 6, 0), "x86_64"),
            Err(ManifestError::InvalidSignature)
        );

        // 4. Tampered SHA-256 / size / payload fails.
        let mut tampered_sha = signed.clone();
        tampered_sha.sha256 = "0".repeat(64);
        assert_eq!(
            verify_manifest_bytes(&serde_json::to_string(&tampered_sha).unwrap(), Some(&pub_hex), Version(0, 6, 0), "x86_64"),
            Err(ManifestError::InvalidSignature)
        );
        let mut bad_sha_fmt = signed.clone();
        bad_sha_fmt.sha256 = "not-a-sha".into();
        assert_eq!(
            verify_manifest_bytes(&serde_json::to_string(&bad_sha_fmt).unwrap(), Some(&pub_hex), Version(0, 6, 0), "x86_64"),
            Err(ManifestError::InvalidSha256)
        );
        let mut zero_size = signed.clone();
        zero_size.size = 0;
        assert_eq!(
            verify_manifest_bytes(&serde_json::to_string(&zero_size).unwrap(), Some(&pub_hex), Version(0, 6, 0), "x86_64"),
            Err(ManifestError::InvalidSize)
        );
        assert!(verify_downloaded_payload(&verified, b"MZ-tampered-payload").is_err());
        assert!(verify_downloaded_payload(&verified, b"MZ-simulated-goat-binary-payload-v0.7.x").is_err());

        // 5. Wrong architecture fails.
        assert_eq!(
            verify_manifest_bytes(&json, Some(&pub_hex), Version(0, 6, 0), "aarch64"),
            Err(ManifestError::ArchMismatch)
        );

        // 6. Downgrade / stale replay fails.
        assert_eq!(
            verify_manifest_bytes(&json, Some(&pub_hex), Version(0, 7, 0), "x86_64"),
            Err(ManifestError::NotNewer)
        );
        let mut stale_floor = sample_manifest_for_payload(payload);
        stale_floor.min_supported_version = "0.8.0".into();
        let stale_floor = sign_manifest(key.0, stale_floor);
        assert_eq!(
            verify_manifest_bytes(&serde_json::to_string(&stale_floor).unwrap(), Some(&pub_hex), Version(0, 6, 0), "x86_64"),
            Err(ManifestError::DowngradeBlocked)
        );
        assert_eq!(
            release::verify_manifest_with_floor(&json, Some(&pub_hex), Version(0, 6, 0), Version(0, 8, 0), "x86_64", verify_ecdsa_p256_sha256),
            Err(ManifestError::DowngradeBlocked)
        );

        // 7. Non-HTTPS or wrong-repo URL fails.
        for bad_url in [
            "http://github.com/hl2802/goat/releases/download/v0.7.0/goat.exe",
            "https://github.com/attacker/goat/releases/download/v0.7.0/goat.exe",
            "https://evil.example/goat.exe",
        ] {
            let mut m = signed.clone();
            m.url = bad_url.into();
            assert_eq!(
                verify_manifest_bytes(&serde_json::to_string(&m).unwrap(), Some(&pub_hex), Version(0, 6, 0), "x86_64"),
                Err(ManifestError::UntrustedUrl),
                "{bad_url}"
            );
        }

        // 8. Malformed JSON / wrong schema fails.
        assert_eq!(
            verify_manifest_bytes("{invalid json", Some(&pub_hex), Version(0, 6, 0), "x86_64"),
            Err(ManifestError::InvalidJson)
        );
        let mut bad_schema = signed;
        bad_schema.schema_version = 99;
        assert_eq!(
            verify_manifest_bytes(&serde_json::to_string(&bad_schema).unwrap(), Some(&pub_hex), Version(0, 6, 0), "x86_64"),
            Err(ManifestError::UnsupportedSchema)
        );
    }

    #[test]
    fn authenticated_handover_request_and_pid_reuse_protection() {
        let me = util::process_identity(std::process::id()).unwrap();
        let target = format!("{}:{}:{}", me.pid, me.create_time, me.session_id);
        let nonce = "abcdef0123456789abcdef0123456789";

        let req = parse_handover_request(&target, "0.7.0", nonce).unwrap();
        assert_eq!(req.identity, me);
        assert_eq!(req.version, Version(0, 7, 0));
        assert_eq!(req.nonce.as_deref(), Some(nonce));

        // Disabled AUTO_INSTALL_ENABLED must fail closed even with valid identity & nonce.
        assert!(handover_with_nonce(&target, "0.7.0", nonce).is_err());

        // Malformed identities, bad versions, and invalid nonces rejected.
        for (t, v, n) in [
            ("1234", "0.7.0", nonce),
            ("0:100:1", "0.7.0", nonce),
            ("1234:0:1", "0.7.0", nonce),
            (&target, "v0.7.0", nonce),
            (&target, "0.7", nonce),
            (&target, "0.7.0", "bad-nonce!"),
        ] {
            assert!(parse_handover_request(t, v, n).is_none(), "{t} {v} {n}");
            assert!(handover_with_nonce(t, v, n).is_err());
        }

        let state = HandoverState {
            schema_version: MANIFEST_SCHEMA_VERSION,
            parent_pid: me.pid,
            parent_create_time: me.create_time,
            parent_session_id: me.session_id,
            target_version: "0.7.0".into(),
            nonce: nonce.into(),
            old_exe_name: "goat.old.exe".into(),
            issued_at_unix: 1_767_139_200,
        };
        assert!(validate_handover_state(&state, &req).is_ok());

        // PID reuse (different create_time) fails both HandoverState validation and open_verified.
        let reused_req = HandoverRequest {
            identity: ProcessIdentity { create_time: me.create_time ^ 1, ..me },
            ..req.clone()
        };
        assert!(validate_handover_state(&state, &reused_req).is_err());
        assert!(util::open_verified(reused_req.identity, windows::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION).is_none());

        // Missing or wrong nonce fails HandoverState validation.
        let no_nonce = HandoverRequest { nonce: None, ..req.clone() };
        assert!(validate_handover_state(&state, &no_nonce).is_err());
        let wrong_nonce = HandoverRequest { nonce: Some("0000000000000000".into()), ..req };
        assert!(validate_handover_state(&state, &wrong_nonce).is_err());
    }

    #[test]
    fn isolated_staging_and_simulated_handover_rollback() {
        let (key, pub_hex) = unsafe { generate_test_keypair() };
        let payload = b"MZ-verified-candidate-0.7.0";
        let signed = sign_manifest(key.0, sample_manifest_for_payload(payload));
        let manifest = verify_manifest_bytes(&serde_json::to_string(&signed).unwrap(), Some(&pub_hex), Version(0, 6, 0), "x86_64").unwrap();

        let dir = std::env::temp_dir().join(format!("goat-m7-stage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Tampered payload refused before writing.
        assert!(stage_verified_candidate(&dir, &manifest, b"MZ-wrong").is_err());

        // Verified candidate staged into isolated directory.
        let staged = stage_verified_candidate(&dir, &manifest, payload).unwrap();
        assert!(staged.exists());
        assert_eq!(std::fs::read(&staged).unwrap(), payload);

        // Simulated handover rollback restores .old.exe and records Memory.failed.
        let exe_path = dir.join("goat.exe");
        let old_path = old(&exe_path);
        let memory_path = dir.join("update.json");
        std::fs::write(&old_path, b"MZ-previous-0.6.0").unwrap();
        std::fs::write(&exe_path, payload).unwrap();

        assert!(!simulate_handover_rollback(&exe_path, &memory_path, Version(0, 7, 0), true).unwrap());
        assert!(simulate_handover_rollback(&exe_path, &memory_path, Version(0, 7, 0), false).unwrap());

        assert_eq!(std::fs::read(&exe_path).unwrap(), b"MZ-previous-0.6.0");
        assert!(!old_path.exists());
        let mut mem: release::Memory = goat_core::store::load(&memory_path);
        assert_eq!(mem.failed, "0.7.0");
        assert_eq!(mem.begin(Version(0, 6, 0)), Some(release::News::Failed("0.7.0".into())));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names_of_the_files() {
        let exe = Path::new(r"C:\Some.folder\goat.exe");
        assert_eq!(new(exe), Path::new(r"C:\Some.folder\goat.new.exe"));
        assert_eq!(old(exe).with_extension("").with_extension("exe"), exe);
    }
    /// Two updates in a row: the second one waits for the watch of the first to end.
    #[test]
    fn waits_for_a_file_in_use() {
        use std::os::windows::fs::OpenOptionsExt;
        let old = std::env::temp_dir().join(format!("goat-room-{}.exe", std::process::id()));
        std::fs::write(&old, "the one before").unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&old).unwrap();
        make_room(&old, Duration::from_millis(100));
        assert!(old.exists());
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        make_room(&old, Duration::from_secs(20));
        assert!(!old.exists());
        t.join().unwrap();
    }
    /// Something that is not the program must leave the running one alone.
    #[test]
    fn a_wrong_file_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("goat-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("goat.exe");
        std::fs::write(&exe, "the old one").unwrap();
        let r = Release { version: release::Version(9, 9, 9), notes: vec![], url: String::new(), api: String::new(), size: 0, sum: String::new(), page: String::new() };
        assert!(replace(&exe, b"not a program", &r, false).is_err());
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "the old one");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
