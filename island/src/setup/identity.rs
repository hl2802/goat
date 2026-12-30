//! Manifest conversion for local build fixtures. Portable goat installs no certificate.
use crate::i18n::trf;
#[cfg(test)]
use windows::core::{PCWSTR, w};

#[cfg(test)]
const NAME: &str = "goat.Personal";
#[cfg(test)]
const PUBLISHER: &str = "CN=goat Dev";
#[cfg(test)]
const VERSION: (u16, u16, u16, u16) = (1, 0, 2, 0);
/// Part of the certificate's subject.
#[cfg(test)]
const SUBJECT: PCWSTR = w!("goat Dev");

/// In front of the name in the manifest, and the two ends it can have.
const NAMED: &[u8] = b"packageName=\"goat.";
const APP: &[u8; 8] = b"Personal";
const SETUP: &[u8; 8] = b"SetupApp";

/// `program` as one of the package (`app`), or as a setup.
pub fn belonging(program: &[u8], app: bool) -> std::result::Result<Vec<u8>, String> {
    let name = NAMED.len()..NAMED.len() + APP.len();
    let is_name = |w: &[u8]| w.starts_with(NAMED) && w.ends_with(b"\"") && (w[name.clone()] == *APP || w[name.clone()] == *SETUP);
    let places: Vec<usize> = program.windows(name.end + 1).enumerate().filter(|(_, w)| is_name(w)).map(|(i, _)| i + name.start).collect();
    let &[at] = &places[..] else { return Err(trf("This file isn't whole ({} names)", &[&places.len()])) };
    let mut out = program.to_vec();
    out[at..at + APP.len()].copy_from_slice(if app { APP } else { SETUP });
    Ok(out)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// The administrator's question was answered with No.
    #[cfg(test)]
    Declined,
    Failed(String),
}

#[cfg(test)]
fn same_folder(a: &str, b: &str) -> bool {
    let plain = |s: &str| s.trim_end_matches('\\').to_lowercase();
    plain(a) == plain(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_package_is_the_one_in_the_manifest() {
        let m = include_str!("../../package/content/AppxManifest.xml");
        let (a, b, c, d) = VERSION;
        assert!(m.contains(&format!("Name=\"{NAME}\" Publisher=\"{PUBLISHER}\" Version=\"{a}.{b}.{c}.{d}\"")));
        // The installed exe's manifest must name the same one.
        let exe = belonging(include_bytes!("../../res/app.manifest"), true).unwrap();
        assert!(String::from_utf8(exe).unwrap().contains(&format!("publisher=\"{PUBLISHER}\" packageName=\"{NAME}\"")));
        assert!(PUBLISHER.ends_with(&unsafe { SUBJECT.to_string() }.unwrap()));
    }

    #[test]
    fn a_program_changes_sides_and_back() {
        let setup = include_bytes!("../../res/app.manifest");
        let app = belonging(setup, true).unwrap();
        assert_ne!(app, setup);
        assert_eq!(belonging(&app, true).unwrap(), app);
        assert_eq!(belonging(&app, false).unwrap(), setup);
        assert!(belonging(b"something else", true).is_err());
        assert!(belonging(&[&app[..], &app[..]].concat(), true).is_err());
    }

    #[test]
    fn folders_are_the_same_whatever_their_case() {
        assert!(same_folder(r"C:\A\goat\", r"c:\a\goat"));
        assert!(!same_folder(r"C:\A\goat", r"C:\A"));
    }
}
