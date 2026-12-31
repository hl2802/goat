//! New versions: what GitHub says about the newest one, and what is remembered from one run to the next.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

/// Where releases come from.
pub const REPO: &str = "hl2802/goat";
/// The file of a release that is the program.
const FILE: &str = "goat.exe";
/// Nothing this program has a reason to be bigger than.
pub const LARGEST: u64 = 64 << 20;
/// Production ECDSA P-256 public key (uncompressed X||Y, 128 hex chars).
/// Remains `None` (fail closed) until an owner signing trust root is provisioned.
pub const PRODUCTION_UPDATE_KEY: Option<&str> = None;
/// Current signed manifest & handover state schema version.
pub const MANIFEST_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);
impl Version {
    /// `0.2.0`, also with a `v` in front. A beta has more after that and is not for everybody, so it is none.
    pub fn parse(s: &str) -> Option<Version> {
        let mut n = s.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u32>().ok().filter(|_| p.bytes().all(|b| b.is_ascii_digit())));
        let v = Version(n.next()??, n.next()??, n.next()??);
        n.next().is_none().then_some(v)
    }
    /// The one that is running.
    pub fn own() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or_default()
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Head(String),
    Item(String),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    pub notes: Vec<Note>,
    /// Where the program can be fetched, and the same for somebody who has signed in.
    pub url: String,
    pub api: String,
    pub size: u64,
    /// SHA-256 in small hexadecimal letters.
    pub sum: String,
    pub page: String,
}

/// The answer of `/repos/…/releases/latest`. A release that lacks anything needed to check the file is none.
pub fn read(json: &str) -> Option<Release> {
    let v: Value = serde_json::from_str(json).ok()?;
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    if ["draft", "prerelease"].iter().any(|k| v.get(k).and_then(Value::as_bool).unwrap_or(false)) {
        return None;
    }
    let file = v.get("assets")?.as_array()?.iter().find(|a| text(a, "name") == FILE)?;
    let digest = text(file, "digest").to_lowercase();
    let r = Release {
        version: Version::parse(&text(&v, "tag_name"))?,
        notes: notes(&text(&v, "body")),
        url: text(file, "browser_download_url"),
        api: text(file, "url"),
        size: file.get("size")?.as_u64()?,
        sum: digest.strip_prefix("sha256:")?.into(),
        page: text(&v, "html_url"),
    };
    let ours = r.url.starts_with(&format!("https://github.com/{REPO}/releases/download/"))
        && r.api.starts_with(&format!("https://api.github.com/repos/{REPO}/releases/assets/"))
        && r.page.starts_with(&format!("https://github.com/{REPO}/releases/"));
    let whole = r.sum.len() == 64 && r.sum.bytes().all(|b| b.is_ascii_hexdigit()) && (1..=LARGEST).contains(&r.size);
    (ours && whole).then_some(r)
}

/// The Markdown of a release as plain lines.
fn notes(md: &str) -> Vec<Note> {
    let mut v: Vec<Note> = vec![];
    // Whether the next line still belongs to the last one.
    let mut on = false;
    for l in md.lines().map(str::trim) {
        if l.is_empty() || l.starts_with("<!--") {
            on = false;
        } else if l.starts_with('#') {
            v.push(Note::Head(plain(l.trim_start_matches('#'))));
            on = false;
        } else if let Some(t) = l.strip_prefix("- ").or(l.strip_prefix("* ")) {
            v.push(Note::Item(plain(t)));
            on = true;
        } else if let (true, Some(Note::Item(t) | Note::Text(t))) = (on, v.last_mut()) {
            *t = format!("{t} {}", plain(l));
        } else {
            v.push(Note::Text(plain(l)));
            on = true;
        }
    }
    v.retain(|n| !matches!(n, Note::Head(t) | Note::Item(t) | Note::Text(t) if t.is_empty()));
    v.truncate(60);
    v
}
/// Without the signs that make words bold, and with links reduced to their words.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('[') {
        let Some((b, c)) = rest[a..].find("](").and_then(|b| Some((a + b, a + b + rest[a + b..].find(')')?))) else { break };
        out += &rest[..a];
        out += &rest[a + 1..b];
        rest = &rest[c + 1..];
    }
    out += rest;
    out.replace("**", "").replace('`', "").trim().chars().take(400).collect()
}

/// Kept in `update.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// The version that ran last.
    pub ran: String,
    /// The newest one the user was told about.
    pub told: String,
    /// One that did not start and was taken back.
    pub failed: String,
}
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Updated,
    Failed(String),
}
impl Memory {
    /// Called once at every start: is there something to say about the version now running?
    pub fn begin(&mut self, own: Version) -> Option<News> {
        let was = Version::parse(&std::mem::replace(&mut self.ran, own.to_string()));
        match std::mem::take(&mut self.failed) {
            f if !f.is_empty() => Some(News::Failed(f)),
            _ => was.filter(|w| *w < own).map(|_| News::Updated),
        }
    }
    /// Whether this version is still news. It is only once.
    pub fn tell(&mut self, v: Version) -> bool {
        let new = Version::parse(&self.told).is_none_or(|t| t < v);
        if new {
            self.told = v.to_string();
        }
        new
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedManifest {
    pub schema_version: u32,
    pub version: String,
    pub channel: String,
    pub arch: String,
    pub asset_name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    pub min_supported_version: String,
    pub issued_at: String,
    pub signature: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedManifest {
    pub version: Version,
    pub channel: String,
    pub arch: String,
    pub asset_name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    pub min_supported_version: Version,
    pub issued_at: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManifestError {
    InvalidJson,
    UnsupportedSchema,
    UnprovisionedKey,
    InvalidKey,
    InvalidSignature,
    BadVersion,
    NotNewer,
    DowngradeBlocked,
    ArchMismatch,
    UntrustedUrl,
    InvalidSize,
    InvalidSha256,
    InvalidAssetName,
    EmptyIssuedAt,
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::InvalidJson => "invalid update manifest JSON",
            Self::UnsupportedSchema => "unsupported update manifest schema version",
            Self::UnprovisionedKey => "production update signing key is not provisioned",
            Self::InvalidKey => "invalid update signing public key",
            Self::InvalidSignature => "invalid update manifest signature",
            Self::BadVersion => "invalid semantic version in update manifest",
            Self::NotNewer => "manifest version is not newer than current version",
            Self::DowngradeBlocked => "manifest version violates anti-downgrade floor",
            Self::ArchMismatch => "manifest architecture does not match this system",
            Self::UntrustedUrl => "manifest download URL is not an allowed HTTPS release URL",
            Self::InvalidSize => "manifest payload size is out of allowed bounds",
            Self::InvalidSha256 => "manifest SHA-256 digest is malformed",
            Self::InvalidAssetName => "manifest asset name is invalid",
            Self::EmptyIssuedAt => "manifest issued_at timestamp is missing",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for ManifestError {}

pub fn manifest_payload(m: &SignedManifest) -> String {
    format!(
        "goat-manifest-v1\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
        m.schema_version,
        m.version,
        m.channel,
        m.arch,
        m.asset_name,
        m.url,
        m.size,
        m.sha256.to_ascii_lowercase(),
        m.min_supported_version,
        m.issued_at,
    )
}

fn is_hex_len(s: &str, hex_chars: usize) -> bool {
    s.len() == hex_chars && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn expected_asset_name(arch: &str) -> Option<&'static str> {
    match arch {
        "x86_64" => Some("goat.exe"),
        "aarch64" => Some("goat-arm64.exe"),
        _ => None,
    }
}

pub fn valid_asset_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && matches!(name, "goat.exe" | "goat-arm64.exe")
}

pub fn valid_asset_for_arch(name: &str, arch: &str) -> bool {
    valid_asset_name(name) && expected_asset_name(arch) == Some(name)
}

fn valid_release_url(url: &str) -> bool {
    let prefix = format!("https://github.com/{REPO}/releases/download/");
    url.starts_with(&prefix)
        && url.len() > prefix.len()
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
        && !url.contains("..")
}

pub fn verify_manifest_with<F>(
    json: &str,
    public_key_hex: Option<&str>,
    current_version: Version,
    current_arch: &str,
    verify_sig: F,
) -> Result<VerifiedManifest, ManifestError>
where
    F: FnOnce(&str, &[u8], &str) -> bool,
{
    verify_manifest_with_floor(json, public_key_hex, current_version, current_version, current_arch, verify_sig)
}

pub fn verify_manifest_with_floor<F>(
    json: &str,
    public_key_hex: Option<&str>,
    current_version: Version,
    min_version_floor: Version,
    current_arch: &str,
    verify_sig: F,
) -> Result<VerifiedManifest, ManifestError>
where
    F: FnOnce(&str, &[u8], &str) -> bool,
{
    let key_hex = public_key_hex.ok_or(ManifestError::UnprovisionedKey)?.trim();
    if !is_hex_len(key_hex, 128) {
        return Err(ManifestError::InvalidKey);
    }

    let m: SignedManifest = serde_json::from_str(json).map_err(|_| ManifestError::InvalidJson)?;
    if m.schema_version != MANIFEST_SCHEMA_VERSION {
        return Err(ManifestError::UnsupportedSchema);
    }
    if !valid_asset_name(&m.asset_name) {
        return Err(ManifestError::InvalidAssetName);
    }
    if !matches!(current_arch, "x86_64" | "aarch64") || m.arch != current_arch {
        return Err(ManifestError::ArchMismatch);
    }
    if !valid_asset_for_arch(&m.asset_name, &m.arch) {
        return Err(ManifestError::ArchMismatch);
    }

    let version = Version::parse(&m.version).ok_or(ManifestError::BadVersion)?;
    let min_supported = Version::parse(&m.min_supported_version).ok_or(ManifestError::BadVersion)?;
    if version <= current_version {
        return Err(ManifestError::NotNewer);
    }
    if min_supported > version || version < min_version_floor {
        return Err(ManifestError::DowngradeBlocked);
    }

    if !valid_release_url(&m.url) {
        return Err(ManifestError::UntrustedUrl);
    }
    if !(1..=LARGEST).contains(&m.size) {
        return Err(ManifestError::InvalidSize);
    }
    if !is_hex_len(&m.sha256, 64) {
        return Err(ManifestError::InvalidSha256);
    }
    if m.issued_at.trim().is_empty() || m.issued_at.chars().any(char::is_control) {
        return Err(ManifestError::EmptyIssuedAt);
    }
    if !is_hex_len(&m.signature, 128) {
        return Err(ManifestError::InvalidSignature);
    }

    let payload = manifest_payload(&m);
    if !verify_sig(key_hex, payload.as_bytes(), &m.signature) {
        return Err(ManifestError::InvalidSignature);
    }

    Ok(VerifiedManifest {
        version,
        channel: m.channel,
        arch: m.arch,
        asset_name: m.asset_name,
        url: m.url,
        size: m.size,
        sha256: m.sha256.to_ascii_lowercase(),
        min_supported_version: min_supported,
        issued_at: m.issued_at,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoverState {
    pub schema_version: u32,
    pub parent_pid: u32,
    pub parent_create_time: u64,
    pub parent_session_id: u32,
    pub target_version: String,
    pub nonce: String,
    pub old_exe_name: String,
    pub issued_at_unix: i64,
}

pub fn valid_nonce(nonce: &str) -> bool {
    (16..=128).contains(&nonce.len()) && nonce.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn valid_plain_exe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['/', '\\', ':'])
        && !name.contains("..")
        && !name.chars().any(|c| c.is_whitespace() || c.is_control())
        && name.to_ascii_lowercase().ends_with(".exe")
}

impl HandoverState {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != MANIFEST_SCHEMA_VERSION {
            return Err("unsupported handover state schema".into());
        }
        if self.parent_pid == 0 || self.parent_create_time == 0 {
            return Err("invalid parent process identity in handover state".into());
        }
        if Version::parse(&self.target_version).is_none() {
            return Err("invalid target version in handover state".into());
        }
        if !valid_nonce(&self.nonce) {
            return Err("invalid handover nonce".into());
        }
        if !valid_plain_exe_name(&self.old_exe_name) {
            return Err("invalid old executable name in handover state".into());
        }
        if self.issued_at_unix <= 0 {
            return Err("invalid issued_at_unix in handover state".into());
        }
        Ok(())
    }

    pub fn to_json(&self) -> Result<String, String> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        let state: Self = serde_json::from_str(json).map_err(|e| format!("invalid handover state JSON: {e}"))?;
        state.validate()?;
        Ok(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_PUB_KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const TEST_SIG: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

    fn sample_signed_manifest() -> SignedManifest {
        SignedManifest {
            schema_version: MANIFEST_SCHEMA_VERSION,
            version: "0.7.0".into(),
            channel: "stable".into(),
            arch: "x86_64".into(),
            asset_name: "goat.exe".into(),
            url: "https://github.com/hl2802/goat/releases/download/v0.7.0/goat.exe".into(),
            size: 1_048_576,
            sha256: "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD".into(),
            min_supported_version: "0.6.0".into(),
            issued_at: "2026-12-31T00:00:00Z".into(),
            signature: TEST_SIG.into(),
        }
    }

    fn answer(change: impl Fn(&mut Value)) -> Option<Release> {
        let mut v = serde_json::json!({
            "tag_name": "v0.3.0", "draft": false, "prerelease": false, "html_url": "https://github.com/hl2802/goat/releases/tag/v0.3.0",
            "body": "## New\r\n\r\n- **Updates** from the [program](https://x.y/z) itself,\r\n  with `notes`\r\n* Second\r\n\r\nThanks!\r\n",
            "assets": [{
                "name": "goat.exe", "size": 3000000, "digest": "sha256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD",
                "url": "https://api.github.com/repos/hl2802/goat/releases/assets/1",
                "browser_download_url": "https://github.com/hl2802/goat/releases/download/v0.3.0/goat.exe",
            }],
        });
        change(&mut v);
        read(&v.to_string())
    }

    #[test]
    fn versions() {
        let v = |s| Version::parse(s);
        assert_eq!(v("v0.2.10"), Some(Version(0, 2, 10)));
        assert!(v("0.2.10") > v("0.2.9") && v("1.0.0") > v("0.99.99"));
        for bad in ["", "v", "1.2", "1.2.3.4", "0.3.0-beta", "1.+2.3", "1.2.99999999999"] {
            assert_eq!(v(bad), None, "{bad}");
        }
        assert_eq!(Version::own().to_string(), env!("CARGO_PKG_VERSION"));
    }
    #[test]
    fn a_release() {
        let r = answer(|_| {}).unwrap();
        assert_eq!((r.version, r.size), (Version(0, 3, 0), 3_000_000));
        assert!(r.sum.starts_with("ba7816bf"));
        assert_eq!(r.notes, [Note::Head("New".into()), Note::Item("Updates from the program itself, with notes".into()), Note::Item("Second".into()), Note::Text("Thanks!".into())]);
    }
    /// Whatever cannot be checked, or comes from somewhere else, is not offered.
    #[test]
    fn not_a_release() {
        assert_eq!(answer(|v| v["prerelease"] = true.into()), None);
        assert_eq!(answer(|v| v["assets"][0]["name"] = "goat-arm64.exe".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = Value::Null), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = "sha256:12".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["size"] = (1u64 << 40).into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "https://github.com/hl2802/goat-shell/releases/download/v0.3.0/goat.exe".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "http://github.com/hl2802/goat/releases/download/v0.3.0/goat.exe".into()), None);
        assert_eq!(read(r#"{"message": "Not Found"}"#), None);
    }
    #[test]
    fn told_once() {
        let mut m = Memory::default();
        assert!(m.tell(Version(0, 3, 0)) && !m.tell(Version(0, 3, 0)) && !m.tell(Version(0, 2, 9)) && m.tell(Version(0, 3, 1)));
    }
    #[test]
    fn after_an_update() {
        let mut m = Memory::default();
        // The very first start is no update.
        assert_eq!(m.begin(Version(0, 2, 0)), None);
        assert_eq!(m.begin(Version(0, 3, 0)), Some(News::Updated));
        assert_eq!(m.begin(Version(0, 3, 0)), None);
        // Back to an old one by hand.
        assert_eq!(m.begin(Version(0, 2, 0)), None);
        m.failed = "0.3.1".into();
        assert_eq!(m.begin(Version(0, 2, 0)), Some(News::Failed("0.3.1".into())));
        assert_eq!(m.begin(Version(0, 2, 0)), None);
    }

    #[test]
    fn manifest_fails_closed_when_production_key_unprovisioned() {
        assert_eq!(PRODUCTION_UPDATE_KEY, None);
        let json = serde_json::to_string(&sample_signed_manifest()).unwrap();
        let err = verify_manifest_with(&json, PRODUCTION_UPDATE_KEY, Version(0, 6, 0), "x86_64", |_, _, _| true).unwrap_err();
        assert_eq!(err, ManifestError::UnprovisionedKey);
    }

    #[test]
    fn manifest_verification_enforces_schema_arch_url_downgrade_and_signature() {
        let base = sample_signed_manifest();
        let json = serde_json::to_string(&base).unwrap();
        let ok = verify_manifest_with(&json, Some(TEST_PUB_KEY), Version(0, 6, 0), "x86_64", |k, msg, sig| {
            k == TEST_PUB_KEY && sig == TEST_SIG && msg == manifest_payload(&base).as_bytes()
        })
        .unwrap();
        assert_eq!(ok.version, Version(0, 7, 0));
        assert_eq!(ok.sha256, base.sha256.to_ascii_lowercase());

        assert_eq!(verify_manifest_with(&json, Some("abcd"), Version(0, 6, 0), "x86_64", |_, _, _| true), Err(ManifestError::InvalidKey));
        assert_eq!(verify_manifest_with("{bad", Some(TEST_PUB_KEY), Version(0, 6, 0), "x86_64", |_, _, _| true), Err(ManifestError::InvalidJson));

        let mut bad_schema = base.clone();
        bad_schema.schema_version = 2;
        assert_eq!(
            verify_manifest_with(&serde_json::to_string(&bad_schema).unwrap(), Some(TEST_PUB_KEY), Version(0, 6, 0), "x86_64", |_, _, _| true),
            Err(ManifestError::UnsupportedSchema)
        );

        let mut bad_asset = base.clone();
        bad_asset.asset_name = "../goat.exe".into();
        assert_eq!(
            verify_manifest_with(&serde_json::to_string(&bad_asset).unwrap(), Some(TEST_PUB_KEY), Version(0, 6, 0), "x86_64", |_, _, _| true),
            Err(ManifestError::InvalidAssetName)
        );

        assert_eq!(verify_manifest_with(&json, Some(TEST_PUB_KEY), Version(0, 6, 0), "aarch64", |_, _, _| true), Err(ManifestError::ArchMismatch));

        let mut mismatch_x64_arm = base.clone();
        mismatch_x64_arm.asset_name = "goat-arm64.exe".into();
        assert_eq!(
            verify_manifest_with(&serde_json::to_string(&mismatch_x64_arm).unwrap(), Some(TEST_PUB_KEY), Version(0, 6, 0), "x86_64", |_, _, _| true),
            Err(ManifestError::ArchMismatch)
        );

        let mut mismatch_arm_x64 = base.clone();
        mismatch_arm_x64.arch = "aarch64".into();
        mismatch_arm_x64.asset_name = "goat.exe".into();
        assert_eq!(
            verify_manifest_with(&serde_json::to_string(&mismatch_arm_x64).unwrap(), Some(TEST_PUB_KEY), Version(0, 6, 0), "aarch64", |_, _, _| true),
            Err(ManifestError::ArchMismatch)
        );

        let mut valid_arm = base.clone();
        valid_arm.arch = "aarch64".into();
        valid_arm.asset_name = "goat-arm64.exe".into();
        valid_arm.url = "https://github.com/hl2802/goat/releases/download/v0.7.0/goat-arm64.exe".into();
        assert_eq!(
            verify_manifest_with(&serde_json::to_string(&valid_arm).unwrap(), Some(TEST_PUB_KEY), Version(0, 6, 0), "aarch64", |_, _, _| true)
                .unwrap()
                .asset_name,
            "goat-arm64.exe"
        );
        assert_eq!(verify_manifest_with(&json, Some(TEST_PUB_KEY), Version(0, 7, 0), "x86_64", |_, _, _| true), Err(ManifestError::NotNewer));
        assert_eq!(
            verify_manifest_with_floor(&json, Some(TEST_PUB_KEY), Version(0, 6, 0), Version(0, 8, 0), "x86_64", |_, _, _| true),
            Err(ManifestError::DowngradeBlocked)
        );

        let mut bad_min = base.clone();
        bad_min.min_supported_version = "0.7.1".into();
        assert_eq!(
            verify_manifest_with(&serde_json::to_string(&bad_min).unwrap(), Some(TEST_PUB_KEY), Version(0, 6, 0), "x86_64", |_, _, _| true),
            Err(ManifestError::DowngradeBlocked)
        );

        let mut bad_url = base.clone();
        bad_url.url = "http://github.com/hl2802/goat/releases/download/v0.7.0/goat.exe".into();
        assert_eq!(
            verify_manifest_with(&serde_json::to_string(&bad_url).unwrap(), Some(TEST_PUB_KEY), Version(0, 6, 0), "x86_64", |_, _, _| true),
            Err(ManifestError::UntrustedUrl)
        );

        let mut bad_size = base.clone();
        bad_size.size = LARGEST + 1;
        assert_eq!(
            verify_manifest_with(&serde_json::to_string(&bad_size).unwrap(), Some(TEST_PUB_KEY), Version(0, 6, 0), "x86_64", |_, _, _| true),
            Err(ManifestError::InvalidSize)
        );

        let mut bad_hash = base.clone();
        bad_hash.sha256 = "xyz".into();
        assert_eq!(
            verify_manifest_with(&serde_json::to_string(&bad_hash).unwrap(), Some(TEST_PUB_KEY), Version(0, 6, 0), "x86_64", |_, _, _| true),
            Err(ManifestError::InvalidSha256)
        );

        let mut bad_issued = base.clone();
        bad_issued.issued_at = "  ".into();
        assert_eq!(
            verify_manifest_with(&serde_json::to_string(&bad_issued).unwrap(), Some(TEST_PUB_KEY), Version(0, 6, 0), "x86_64", |_, _, _| true),
            Err(ManifestError::EmptyIssuedAt)
        );

        assert_eq!(verify_manifest_with(&json, Some(TEST_PUB_KEY), Version(0, 6, 0), "x86_64", |_, _, _| false), Err(ManifestError::InvalidSignature));
    }

    #[test]
    fn handover_state_validates_and_round_trips() {
        let state = HandoverState {
            schema_version: MANIFEST_SCHEMA_VERSION,
            parent_pid: 4242,
            parent_create_time: 133_500_000_000_000_000,
            parent_session_id: 1,
            target_version: "0.7.0".into(),
            nonce: "0123456789abcdef0123456789abcdef".into(),
            old_exe_name: "goat.old.exe".into(),
            issued_at_unix: 1_767_139_200,
        };
        let json = state.to_json().unwrap();
        assert_eq!(HandoverState::from_json(&json).unwrap(), state);

        for bad_name in ["", "../goat.exe", r"dir\goat.exe", "goat.dll", "C:goat.exe"] {
            let mut s = state.clone();
            s.old_exe_name = bad_name.into();
            assert!(s.validate().is_err(), "{bad_name:?} should fail");
        }
        for bad_nonce in ["", "short", "zzzzzzzzzzzzzzzz"] {
            let mut s = state.clone();
            s.nonce = bad_nonce.into();
            assert!(s.validate().is_err(), "{bad_nonce:?} should fail");
        }
        let mut zero_ct = state.clone();
        zero_ct.parent_create_time = 0;
        assert!(zero_ct.validate().is_err());
    }
}
