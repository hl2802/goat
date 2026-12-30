//! Clipboard history: newest first, pinned items kept, unpinned capped,
//! saved as JSON in the data folder (atomic temp-then-rename).

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::i18n::fold;
use crate::kept;

pub const MAX_TEXT_BYTES: usize = 1 << 20;
pub const MAX_IMAGE_BYTES: usize = 25 << 20;
pub const MAX_IMAGE_DIR_BYTES: u64 = 200 << 20;
/// All kept text together; keeps the history file small.
pub const MAX_TOTAL_TEXT_BYTES: usize = 20 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipKind {
    Text,
    Link,
    Image,
    Files,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClipItem {
    pub id: u64,
    pub kind: ClipKind,
    pub text: Option<String>,
    pub files: Vec<String>,
    pub image_file: Option<String>,
    pub pinned: bool,
    pub at_ms: i64,
    /// Copied from a password manager or an app that asked to stay out of
    /// history: shown masked, kept encrypted on disk, never searched.
    #[serde(default)]
    pub private: bool,
    /// The program it was copied from (file name), when known.
    #[serde(default)]
    pub app: Option<String>,
}

#[derive(Debug, Default)]
pub struct ClipStore {
    /// Newest first.
    pub items: Vec<ClipItem>,
    max_unpinned: usize,
}

impl ClipStore {
    #[cfg(test)]
    pub fn new(max_unpinned: usize) -> Self {
        ClipStore { items: Vec::new(), max_unpinned }
    }

    /// Adds `item` as the newest. Copying the same thing again bumps the
    /// newest item instead of duplicating it. Returns image files that
    /// pruning dropped, for the caller to delete.
    pub fn add(&mut self, item: ClipItem) -> Vec<String> {
        if let Some(top) = self.items.first_mut()
            && same_content(top, &item) {
                top.at_ms = item.at_ms;
                return Vec::new();
            }
        self.items.insert(0, item);
        self.prune()
    }

    fn prune(&mut self) -> Vec<String> {
        let mut unpinned = 0;
        let mut dropped = Vec::new();
        self.items.retain(|i| {
            if i.pinned {
                return true;
            }
            unpinned += 1;
            if unpinned <= self.max_unpinned {
                return true;
            }
            dropped.extend(i.image_file.clone());
            false
        });
        self.cap_text();
        dropped
    }

    /// Drops the oldest unpinned text items until all text fits the budget.
    fn cap_text(&mut self) {
        let len = |i: &ClipItem| i.text.as_ref().map_or(0, |t| t.len());
        let mut total: usize = self.items.iter().map(len).sum();
        while total > MAX_TOTAL_TEXT_BYTES {
            let Some(at) = self.items.iter().skip(1).rposition(|i| !i.pinned && len(i) > 0).map(|p| p + 1) else { break };
            total -= len(&self.items[at]);
            self.items.remove(at);
        }
    }

    /// Changes the cap on unpinned items; returns pruned image files.
    pub fn set_max(&mut self, max_unpinned: usize) -> Vec<String> {
        self.max_unpinned = max_unpinned;
        self.prune()
    }

    pub fn pin(&mut self, id: u64, on: bool) {
        if let Some(i) = self.items.iter_mut().find(|i| i.id == id) {
            i.pinned = on;
        }
    }

    /// Removes an item; returns its image file, if any, for deletion.
    pub fn remove(&mut self, id: u64) -> Option<String> {
        let at = self.items.iter().position(|i| i.id == id)?;
        self.items.remove(at).image_file
    }

    pub fn clear_unpinned(&mut self) -> Vec<String> {
        let mut dropped = Vec::new();
        self.items.retain(|i| {
            if !i.pinned {
                dropped.extend(i.image_file.clone());
            }
            i.pinned
        });
        dropped
    }

    /// Items whose text or file names contain `q` (any case), in `tab`.
    pub fn search(&self, q: &str, tab: Option<ClipKind>) -> Vec<&ClipItem> {
        let q = fold(q.trim());
        self.items
            .iter()
            .filter(|i| tab.is_none_or(|t| i.kind == t))
            .filter(|i| {
                q.is_empty()
                    || !i.private
                        && (i.text.as_ref().is_some_and(|t| fold(t).contains(&q)) || i.files.iter().any(|f| fold(f).contains(&q)))
            })
            .collect()
    }

    /// Writes `<path>.tmp`, then renames it over `path`.
    /// A private item's text and file names are sealed (DPAPI) first; what
    /// fails to seal is left out rather than written in the clear.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let items: Vec<ClipItem> = self.items.iter().filter_map(|i| if i.private { sealed(i) } else { Some(i.clone()) }).collect();
        let json = serde_json::to_vec(&items).map_err(io::Error::other)?;
        kept::write(path, json)
    }

    /// A missing or unreadable file gives an empty history.
    pub fn load(path: &Path, max: usize) -> ClipStore {
        let items = kept::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<ClipItem>>(&b).ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|i| if i.private { unsealed(i) } else { Some(i) })
            // A picture is only ever a file in the pictures folder: a name
            // that leads anywhere else was not written by us.
            .filter(|i| i.image_file.as_deref().is_none_or(plain_name))
            .collect();
        let mut s = ClipStore { items, max_unpinned: max };
        s.prune();
        s
    }
}

/// A file name alone: no folder, drive or way up.
pub fn plain_name(f: &str) -> bool {
    !f.is_empty() && f != "." && f != ".." && !f.contains(['/', '\\', ':']) && !f.chars().any(char::is_control)
}

/// `None` when file names fail to seal: the item is then not saved at all.
fn sealed(i: &ClipItem) -> Option<ClipItem> {
    use super::secret::seal;
    let files = i.files.iter().map(|f| seal(f)).collect::<Option<Vec<_>>>()?;
    Some(ClipItem { text: i.text.as_deref().and_then(seal), files, ..i.clone() })
}

/// `None` when sealed parts can't be read (another account's file). File names
/// kept before they were sealed (1.4.0 and older) are read as they are.
fn unsealed(i: ClipItem) -> Option<ClipItem> {
    use super::secret::{is_sealed, unseal};
    let text = match &i.text {
        Some(t) => Some(unseal(t)?),
        None => None,
    };
    let files = i.files.iter().map(|f| if is_sealed(f) { unseal(f) } else { Some(f.clone()) }).collect::<Option<Vec<_>>>()?;
    Some(ClipItem { text, files, ..i })
}

fn same_content(a: &ClipItem, b: &ClipItem) -> bool {
    a.kind == b.kind && a.text == b.text && a.files == b.files && a.kind != ClipKind::Image
}

/// `Link` for a lone http(s) URL, otherwise `Text`.
pub fn classify_text(s: &str) -> ClipKind {
    let t = s.trim();
    let url = (t.starts_with("https://") || t.starts_with("http://")) && !t.contains(char::is_whitespace);
    if url { ClipKind::Link } else { ClipKind::Text }
}

pub fn accept_text(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= MAX_TEXT_BYTES
}

/// Image files to delete, oldest unpinned first, until the rest fit `cap`.
/// Each entry is (file, bytes, pinned, copied at).
pub fn prune_images(sizes: &[(String, u64, bool, i64)], cap: u64) -> Vec<String> {
    let mut total: u64 = sizes.iter().map(|s| s.1).sum();
    let mut old: Vec<_> = sizes.iter().filter(|s| !s.2).collect();
    old.sort_by_key(|s| s.3);
    let mut out = Vec::new();
    for (file, bytes, _, _) in old {
        if total <= cap {
            break;
        }
        total -= bytes;
        out.push(file.clone());
    }
    out
}

/// Summary of raw legacy private clipboard items found on disk before `ClipStore::load`
/// silently drops unsealed entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LegacyPrivateReport {
    pub unsealed_private_text: usize,
    pub unsealed_private_files: usize,
    pub private_images: usize,
    pub private_image_files_on_disk: usize,
    pub sealed_private_items: usize,
    pub legacy_items: usize,
    pub capture_private_enabled: bool,
    pub unreadable: bool,
}

impl LegacyPrivateReport {
    pub fn has_legacy_private(&self) -> bool {
        self.legacy_items > 0 || self.private_image_files_on_disk > 0
    }
}

fn classify_legacy_private(item: &ClipItem) -> (bool, bool, bool) {
    if !item.private {
        return (false, false, false);
    }
    let unsealed_text = item.text.as_deref().is_some_and(|t| !super::secret::is_sealed(t));
    let unsealed_files = item.files.iter().any(|f| !super::secret::is_sealed(f));
    let private_image = item.kind == ClipKind::Image || item.image_file.is_some();
    (unsealed_text, unsealed_files, private_image)
}

fn read_raw_history(history_path: &Path) -> io::Result<Option<Vec<ClipItem>>> {
    match kept::read(history_path) {
        Ok(bytes) => {
            let items = serde_json::from_slice::<Vec<ClipItem>>(&bytes)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            Ok(Some(items))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn config_capture_private(config_path: Option<&Path>) -> bool {
    let Some(path) = config_path else {
        return false;
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    crate::config::parse(&text).is_ok_and(|c| c.clipboard.capture_private)
}

fn default_config_for_history(history_path: &Path) -> Option<std::path::PathBuf> {
    history_path.parent()?.parent().map(|d| d.join("config.toml"))
}

/// Scans raw `history.json` and `images/` on disk for legacy unsealed private items
/// and private PNGs without logging any item contents or paths.
pub fn scan_legacy_private(history_path: &Path, images_dir: &Path) -> LegacyPrivateReport {
    let cfg = default_config_for_history(history_path);
    scan_legacy_private_with_config(history_path, images_dir, cfg.as_deref())
}

pub fn scan_legacy_private_with_config(history_path: &Path, images_dir: &Path, config_path: Option<&Path>) -> LegacyPrivateReport {
    let mut report = LegacyPrivateReport {
        capture_private_enabled: config_capture_private(config_path),
        ..LegacyPrivateReport::default()
    };
    let items = match read_raw_history(history_path) {
        Ok(Some(items)) => items,
        Ok(None) => return report,
        Err(_) => {
            report.unreadable = true;
            return report;
        }
    };
    for item in &items {
        if !item.private {
            continue;
        }
        let (unsealed_text, unsealed_files, private_image) = classify_legacy_private(item);
        if unsealed_text {
            report.unsealed_private_text += 1;
        }
        if unsealed_files {
            report.unsealed_private_files += 1;
        }
        if private_image {
            report.private_images += 1;
            if let Some(name) = item.image_file.as_deref()
                && plain_name(name)
                && images_dir.join(name).is_file()
            {
                report.private_image_files_on_disk += 1;
            }
        }
        if unsealed_text || unsealed_files || private_image {
            report.legacy_items += 1;
        } else {
            report.sealed_private_items += 1;
        }
    }
    report
}

/// Removes targeted legacy unsealed private items and their `plain_name`-verified PNGs
/// from `history_path` and `images_dir` while preserving normal, pinned, and properly
/// sealed items. Never logs sensitive contents or paths.
pub fn purge_legacy_private(history_path: &Path, images_dir: &Path) -> io::Result<LegacyPrivateReport> {
    let cfg = default_config_for_history(history_path);
    let mut report = LegacyPrivateReport {
        capture_private_enabled: config_capture_private(cfg.as_deref()),
        ..LegacyPrivateReport::default()
    };
    let Some(items) = read_raw_history(history_path)? else {
        return Ok(report);
    };
    let mut kept_items = Vec::with_capacity(items.len());
    let mut remove_images = Vec::new();
    for item in items {
        let (unsealed_text, unsealed_files, private_image) = classify_legacy_private(&item);
        if unsealed_text {
            report.unsealed_private_text += 1;
        }
        if unsealed_files {
            report.unsealed_private_files += 1;
        }
        if private_image {
            report.private_images += 1;
            if let Some(name) = item.image_file.as_deref()
                && plain_name(name)
                && images_dir.join(name).is_file()
            {
                report.private_image_files_on_disk += 1;
                remove_images.push(name.to_string());
            }
        }
        if unsealed_text || unsealed_files || private_image {
            report.legacy_items += 1;
        } else {
            if item.private {
                report.sealed_private_items += 1;
            }
            kept_items.push(item);
        }
    }
    if report.has_legacy_private() {
        let json = serde_json::to_vec(&kept_items).map_err(io::Error::other)?;
        kept::write(history_path, json)?;
        for name in remove_images {
            let _ = std::fs::remove_file(images_dir.join(name));
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(id: u64, s: &str) -> ClipItem {
        ClipItem { id, kind: classify_text(s), text: Some(s.into()), files: vec![], image_file: None, pinned: false, at_ms: id as i64, private: false , app: None}
    }

    fn image(id: u64, file: &str) -> ClipItem {
        ClipItem { id, kind: ClipKind::Image, text: None, files: vec![], image_file: Some(file.into()), pinned: false, at_ms: id as i64, private: false , app: None}
    }

    fn secret(id: u64, s: &str) -> ClipItem {
        ClipItem { private: true, ..text(id, s) }
    }

    #[test]
    fn private_text_is_never_saved_as_plain_text() {
        let d = temp_dir("private");
        let path = d.join("clipboard.json");
        let mut s = ClipStore::new(10);
        s.add(secret(1, "hunter2-secret"));
        s.save(&path).unwrap();
        let raw = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
        assert!(!raw.contains("hunter2"), "{raw}");
        let back = ClipStore::load(&path, 10);
        assert_eq!(back.items[0].text.as_deref(), Some("hunter2-secret"));
        assert!(back.items[0].private);
        let _ = std::fs::remove_dir_all(&d);
    }

    fn secret_files(id: u64, files: &[&str]) -> ClipItem {
        ClipItem { id, kind: ClipKind::Files, text: None, files: files.iter().map(|f| f.to_string()).collect(), image_file: None, pinned: false, at_ms: id as i64, private: true, app: None }
    }

    #[test]
    fn private_file_names_are_sealed_too_and_older_plain_ones_still_load() {
        let d = temp_dir("private-files");
        let path = d.join("clipboard.json");
        let mut s = ClipStore::new(10);
        s.add(secret_files(1, &[r"C:\Users\me\tax-2026.pdf"]));
        s.save(&path).unwrap();
        let raw = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
        assert!(!raw.contains("tax-2026"), "{raw}");
        let back = ClipStore::load(&path, 10);
        assert_eq!(back.items[0].files, vec![r"C:\Users\me\tax-2026.pdf".to_string()]);
        // As 1.4.0 wrote them: plain names in a private item.
        std::fs::write(&path, serde_json::to_vec(&vec![secret_files(2, &["plain.txt"])]).unwrap()).unwrap();
        assert_eq!(ClipStore::load(&path, 10).items[0].files, vec!["plain.txt".to_string()]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_picture_named_outside_its_folder_is_not_loaded() {
        assert!(plain_name("1734.png"));
        for bad in ["", ".", "..", r"..\..\x.png", "../x.png", r"C:\x.png", "C:x.png", "a\nb.png"] {
            assert!(!plain_name(bad), "{bad:?}");
        }
        let d = temp_dir("names");
        let path = d.join("clipboard.json");
        std::fs::write(&path, serde_json::to_vec(&vec![image(1, "ok.png"), image(2, r"..\..\evil.png")]).unwrap()).unwrap();
        let back = ClipStore::load(&path, 10);
        assert_eq!(back.items.iter().map(|i| i.id).collect::<Vec<_>>(), vec![1]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn search_never_matches_private_file_names() {
        let mut s = ClipStore::new(10);
        s.add(secret_files(1, &["passwords.kdbx"]));
        assert!(s.search("passwords", None).is_empty());
        assert_eq!(s.search("", None).len(), 1, "still listed");
    }

    #[test]
    fn search_never_matches_private_text() {
        let mut s = ClipStore::new(10);
        s.add(secret(1, "hunter2"));
        assert!(s.search("hunter", None).is_empty());
        assert_eq!(s.search("", None).len(), 1, "still listed");
    }

    #[test]
    fn total_text_is_capped_oldest_unpinned_first() {
        let mut s = ClipStore::new(100);
        let big = "a".repeat(MAX_TEXT_BYTES);
        let n = (MAX_TOTAL_TEXT_BYTES / MAX_TEXT_BYTES) + 3;
        s.add(text(0, &format!("pinned{big}")));
        s.pin(0, true);
        for i in 1..=n {
            s.add(text(i as u64, &format!("{i}{big}")));
        }
        let total: usize = s.items.iter().filter_map(|i| i.text.as_ref()).map(|t| t.len()).sum();
        assert!(total <= MAX_TOTAL_TEXT_BYTES + MAX_TEXT_BYTES + 8, "{total}");
        assert!(s.items.iter().any(|i| i.id == 0), "pinned kept");
        assert!(!s.items.iter().any(|i| i.id == 1), "oldest unpinned dropped");
        assert!(s.items.iter().any(|i| i.id == n as u64), "newest kept");
    }

    #[test]
    fn lowering_the_cap_prunes_and_returns_images() {
        let mut s = ClipStore::new(5);
        s.add(image(1, "a.png"));
        s.add(text(2, "b"));
        s.add(text(3, "c"));
        assert_eq!(s.set_max(2), vec!["a.png".to_string()]);
        assert_eq!(s.items.len(), 2);
    }

    #[test]
    fn add_dedupes_against_newest() {
        let mut s = ClipStore::new(10);
        s.add(text(1, "a"));
        s.add(text(2, "b"));
        s.add(text(3, "b"));
        assert_eq!(s.items.len(), 2);
        assert_eq!(s.items[0].text.as_deref(), Some("b"));
        assert_eq!(s.items[0].at_ms, 3, "bumped to the newest time");
        s.add(text(4, "a"));
        assert_eq!(s.items.len(), 3, "only the newest item is compared");
    }

    #[test]
    fn prune_keeps_pinned_and_caps_unpinned_at_max() {
        let mut s = ClipStore::new(3);
        s.add(text(1, "one"));
        s.pin(1, true);
        for (i, t) in ["two", "three", "four", "five"].iter().enumerate() {
            s.add(text(i as u64 + 2, t));
        }
        assert_eq!(s.items.len(), 4);
        assert!(s.items.iter().any(|i| i.id == 1 && i.pinned));
        assert!(!s.items.iter().any(|i| i.id == 2), "oldest unpinned pruned");
    }

    #[test]
    fn pruned_images_are_returned_for_deletion() {
        let mut s = ClipStore::new(1);
        s.add(image(1, "a.png"));
        assert_eq!(s.add(text(2, "x")), vec!["a.png".to_string()]);
    }

    #[test]
    fn remove_and_clear_return_image_files() {
        let mut s = ClipStore::new(10);
        s.add(image(1, "a.png"));
        s.add(image(2, "b.png"));
        s.add(text(3, "keep"));
        s.pin(3, true);
        assert_eq!(s.remove(1), Some("a.png".into()));
        assert_eq!(s.clear_unpinned(), vec!["b.png".to_string()]);
        assert_eq!(s.items.len(), 1);
    }

    #[test]
    fn classify_link_vs_text() {
        assert_eq!(classify_text("https://x.y/z"), ClipKind::Link);
        assert_eq!(classify_text("  http://x.y  "), ClipKind::Link);
        assert_eq!(classify_text("see https://x.y"), ClipKind::Text);
        assert_eq!(classify_text("ftp://x.y"), ClipKind::Text);
    }

    #[test]
    fn rejects_text_over_1mib() {
        assert!(accept_text("hi"));
        assert!(!accept_text(""));
        assert!(!accept_text(" \n\t "));
        assert!(!accept_text(&"a".repeat(MAX_TEXT_BYTES + 1)));
        assert!(accept_text(&"a".repeat(MAX_TEXT_BYTES)));
    }

    #[test]
    fn search_is_case_insensitive_and_filters_tab() {
        let mut s = ClipStore::new(10);
        s.add(text(1, "Hello World"));
        s.add(text(2, "https://hello.example"));
        s.add(ClipItem { id: 3, kind: ClipKind::Files, text: None, files: vec![r"C:\x\HELLO.txt".into()], image_file: None, pinned: false, at_ms: 3, private: false , app: None});
        assert_eq!(s.search("hello", None).len(), 3);
        let links = s.search("HELLO", Some(ClipKind::Link));
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].id, 2);
        assert_eq!(s.search("", Some(ClipKind::Text)).len(), 1);
        s.add(text(4, "Işık faturası"));
        assert_eq!(s.search("IŞIK", None).len(), 1, "the Turkish i's too");
    }

    #[test]
    fn prune_images_removes_oldest_unpinned_until_under_cap() {
        let sizes = vec![
            ("old.png".to_string(), 50, false, 1),
            ("pinned.png".to_string(), 50, true, 0),
            ("mid.png".to_string(), 50, false, 2),
            ("new.png".to_string(), 50, false, 3),
        ];
        assert_eq!(prune_images(&sizes, 120), vec!["old.png".to_string(), "mid.png".to_string()]);
        assert!(prune_images(&sizes, 500).is_empty());
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("np-clip-{name}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        d
    }

    #[test]
    fn save_is_atomic_temp_then_rename() {
        let d = temp_dir("save");
        let path = d.join("clipboard.json");
        let mut s = ClipStore::new(10);
        s.add(text(1, "a"));
        s.add(image(2, "b.png"));
        s.save(&path).unwrap();
        assert!(!d.join("clipboard.json.tmp").exists());
        let back = ClipStore::load(&path, 10);
        assert_eq!(back.items, s.items);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn corrupt_file_loads_empty() {
        let d = temp_dir("corrupt");
        let path = d.join("clipboard.json");
        std::fs::write(&path, "{not json").unwrap();
        assert!(ClipStore::load(&path, 10).items.is_empty());
        assert!(ClipStore::load(&d.join("missing.json"), 10).items.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn scan_and_purge_legacy_private_targets_only_unsealed_private_items_and_private_pngs() {
        let d = temp_dir("legacy-purge");
        let clip_dir = d.join("clipboard");
        let images_dir = clip_dir.join("images");
        std::fs::create_dir_all(&images_dir).unwrap();
        let history_path = clip_dir.join("history.json");
        let cfg_path = d.join("config.toml");
        std::fs::write(&cfg_path, "[clipboard]\ncapture_private = true\n").unwrap();

        // Write PNGs: one private legacy PNG, one normal PNG, and an outside file that traversal must never touch.
        std::fs::write(images_dir.join("priv.png"), b"priv-png").unwrap();
        std::fs::write(images_dir.join("normal.png"), b"normal-png").unwrap();
        let outside = d.join("keep-outside.png");
        std::fs::write(&outside, b"outside").unwrap();

        // Raw history on disk:
        // - normal pinned text
        // - normal image
        // - sealed private text (should survive)
        // - legacy unsealed private text (even if pinned, unsealed secret must be purged)
        // - legacy unsealed private files
        // - legacy private image (priv.png)
        // - legacy private image with path traversal (item purged, outside file untouched)
        let sealed_pw = super::super::secret::seal("already-sealed").unwrap();
        let raw_items = vec![
            ClipItem { pinned: true, ..text(1, "normal pinned note") },
            image(2, "normal.png"),
            ClipItem { text: Some(sealed_pw), ..secret(3, "") },
            ClipItem { pinned: true, ..secret(4, "plaintext-password-123") },
            secret_files(5, &[r"C:\Users\me\secrets.kdbx"]),
            ClipItem { private: true, ..image(6, "priv.png") },
            ClipItem { private: true, ..image(7, r"..\keep-outside.png") },
        ];
        kept::write(&history_path, serde_json::to_vec(&raw_items).unwrap()).unwrap();

        // Verify ClipStore::load would silently drop item 4 without rewriting disk.
        let loaded = ClipStore::load(&history_path, 20);
        assert!(!loaded.items.iter().any(|i| i.id == 4));

        let report = scan_legacy_private(&history_path, &images_dir);
        assert_eq!(report.unsealed_private_text, 1);
        assert_eq!(report.unsealed_private_files, 1);
        assert_eq!(report.private_images, 2);
        assert_eq!(report.private_image_files_on_disk, 1);
        assert_eq!(report.sealed_private_items, 1);
        assert_eq!(report.legacy_items, 4);
        assert!(report.capture_private_enabled);
        assert!(report.has_legacy_private());
        assert!(!report.unreadable);

        let purged = purge_legacy_private(&history_path, &images_dir).unwrap();
        assert_eq!(purged, report);

        // Targeted private PNG is gone; normal PNG and outside file remain intact.
        assert!(!images_dir.join("priv.png").exists());
        assert!(images_dir.join("normal.png").exists());
        assert!(outside.exists());

        // Normal, pinned, and sealed private items remain; legacy unsealed/private image items are gone.
        let after = scan_legacy_private(&history_path, &images_dir);
        assert!(!after.has_legacy_private());
        assert_eq!(after.sealed_private_items, 1);

        let loaded_after = ClipStore::load(&history_path, 20);
        let ids: Vec<u64> = loaded_after.items.iter().map(|i| i.id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
        assert_eq!(loaded_after.items[2].text.as_deref(), Some("already-sealed"));

        // Corrupt history file fails closed without overwriting.
        std::fs::write(&history_path, "{corrupt").unwrap();
        let bad_scan = scan_legacy_private(&history_path, &images_dir);
        assert!(bad_scan.unreadable);
        assert!(purge_legacy_private(&history_path, &images_dir).is_err());

        let _ = std::fs::remove_dir_all(&d);
    }
}
