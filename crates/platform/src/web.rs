//! Fetching documents, and new versions of the program.
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::{ERROR_TIMEOUT, E_INVALIDARG};
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Handle> {
        if p.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Handle(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

/// Maximum size for JSON/feed text responses (4 MiB).
pub const MAX_JSON: usize = 4 * 1024 * 1024;
/// Maximum size for binary downloads (40 MiB).
pub const MAX_BYTES: usize = 40 * 1024 * 1024;

const RESOLVE_TIMEOUT_MS: i32 = 5_000;
const CONNECT_TIMEOUT_MS: i32 = 5_000;
const SEND_TIMEOUT_MS: i32 = 5_000;
const RECEIVE_TIMEOUT_MS: i32 = 10_000;
const TOTAL_GET_TIMEOUT: Duration = Duration::from_secs(30);
const TOTAL_FETCH_TIMEOUT: Duration = Duration::from_secs(90);

/// Rejects empty, non-HTTPS, whitespace-containing, or hostless URLs before
/// opening a network handle.
pub fn is_https_url(url: &str) -> bool {
    if url.chars().any(char::is_control) {
        return false;
    }
    let t = url.trim();
    if t.is_empty() || t.chars().any(char::is_whitespace) {
        return false;
    }
    let Some(rest) = t.get(..8).filter(|p| p.eq_ignore_ascii_case("https://")).map(|_| &t[8..]) else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty() && !host.starts_with(':')
}

fn exceeds_limit(len: u64, limit: usize) -> bool {
    len > limit as u64
}

pub fn get(url: &str) -> Result<String> {
    fetch_bounded(url, MAX_JSON, TOTAL_GET_TIMEOUT, |_| {}).map(|b| String::from_utf8_lossy(&b).into_owned())
}

pub fn json(url: &str) -> Result<String> {
    fetch_bounded(url, MAX_JSON, TOTAL_GET_TIMEOUT, |_| {}).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// The server has answered that there is no such thing.
pub fn missing(e: &Error) -> bool {
    e.code() == status(404)
}
fn status(code: u32) -> HRESULT {
    HRESULT(0x8019_0000u32 as i32 | code as i32)
}

/// Not more than `limit.min(MAX_BYTES)` bytes. `so_far` hears how many there are.
pub fn fetch(url: &str, limit: usize, so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    fetch_bounded(url, limit.min(MAX_BYTES), TOTAL_FETCH_TIMEOUT, so_far)
}

fn fetch_bounded(url: &str, limit: usize, total_timeout: Duration, mut so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    if !is_https_url(url) {
        return Err(E_INVALIDARG.into());
    }
    let effective_limit = limit.min(MAX_BYTES);
    unsafe {
        let wide: Vec<u16> = url.trim().encode_utf16().collect();
        // A length of 0 tells WinHTTP to look for a terminating NUL, which wide does not have.
        if wide.is_empty() {
            return Err(E_INVALIDARG.into());
        }
        let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, ..Default::default() };
        WinHttpCrackUrl(&wide, 0, &mut u)?;
        // Nothing the shell fetches has a reason to travel unencrypted.
        if u.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS {
            return Err(E_INVALIDARG.into());
        }
        let host = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszHostName.0, u.dwHostNameLength as usize));
        // SAFETY: the host pointer lies inside wide, which outlives this block.
        let after = u.lpszHostName.0.offset_from(wide.as_ptr()) as usize + u.dwHostNameLength as usize;
        let path = HSTRING::from_wide(&request_path(&wide[after..]));
        let agent = HSTRING::from(concat!("goat/", env!("CARGO_PKG_VERSION")));
        let s = Handle::new(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(s.0, RESOLVE_TIMEOUT_MS, CONNECT_TIMEOUT_MS, SEND_TIMEOUT_MS, RECEIVE_TIMEOUT_MS)?;
        // No compression: with it, reading fails on some machines, and the documents are small.
        let c = Handle::new(WinHttpConnect(s.0, &host, u.nPort, 0))?;
        let r = Handle::new(WinHttpOpenRequest(c.0, w!("GET"), &path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
        WinHttpSetOption(Some(r.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&policy.to_ne_bytes()))?;
        let deadline = Instant::now() + total_timeout;
        WinHttpSendRequest(r.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
        if code != 200 {
            return Err(Error::new(status(code), format!("HTTP {code}")));
        }
        let mut content_len = [0u16; 32];
        let mut content_bytes = (content_len.len() * 2) as u32;
        if WinHttpQueryHeaders(
            r.0,
            WINHTTP_QUERY_CONTENT_LENGTH,
            None,
            Some(content_len.as_mut_ptr().cast()),
            &mut content_bytes,
            std::ptr::null_mut(),
        )
        .is_ok()
        {
            let units = (content_bytes as usize / 2).min(content_len.len());
            if let Ok(said) = String::from_utf16_lossy(&content_len[..units]).trim().parse::<u64>() {
                if exceeds_limit(said, effective_limit) {
                    return Err(Error::new(E_INVALIDARG, "response exceeds size limit"));
                }
            }
        }
        let mut out = vec![];
        let mut b = [0u8; 16384];
        loop {
            if Instant::now() > deadline {
                return Err(Error::from_hresult(ERROR_TIMEOUT.into()));
            }
            let mut n = 0;
            WinHttpReadData(r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n)?;
            if n == 0 {
                break;
            }
            if exceeds_limit((out.len() as u64).saturating_add(u64::from(n)), effective_limit) {
                return Err(Error::new(E_INVALIDARG, "response exceeds size limit"));
            }
            out.extend_from_slice(&b[..n as usize]);
            so_far(out.len());
        }
        Ok(out)
    }
}

/// What follows the host in a URL, as the path of a request: `:port` is dropped, a missing path
/// becomes `/` (also before a query), and the `#fragment` is never sent.
fn request_path(rest: &[u16]) -> Vec<u16> {
    let rest = rest.strip_prefix(&[b':' as u16]).map_or(rest, |r| {
        let n = r.iter().take_while(|c| (b'0' as u16..=b'9' as u16).contains(c)).count();
        &r[n..]
    });
    let rest = &rest[..rest.iter().position(|c| *c == b'#' as u16).unwrap_or(rest.len())];
    let mut out = vec![];
    if rest.first() != Some(&(b'/' as u16)) {
        out.push(b'/' as u16);
    }
    out.extend_from_slice(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn path(s: &str) -> String {
        String::from_utf16(&request_path(&s.encode_utf16().collect::<Vec<_>>())).unwrap()
    }
    #[test]
    fn a_missing_path_is_the_root() {
        assert_eq!(path(""), "/");
        assert_eq!(path("?ics=1"), "/?ics=1");
        assert_eq!(path(":8443"), "/");
        assert_eq!(path(":8443?x=1#f"), "/?x=1");
    }
    #[test]
    fn paths_stay_and_fragments_go() {
        assert_eq!(path("/a/b?x=1#frag"), "/a/b?x=1");
        assert_eq!(path(":443/cal.ics#top"), "/cal.ics");
    }
    #[test]
    fn only_https_is_fetched() {
        assert!(fetch("http://example.com/a", 10, |_| {}).is_err());
        assert!(fetch("file:///C:/secret.txt", 10, |_| {}).is_err());
        assert!(fetch("", 10, |_| {}).is_err());
        assert!(get("http://example.com/a").is_err());
        assert!(json("http://example.com/a").is_err());
    }

    #[test]
    fn https_scheme_and_size_bounds_are_enforced() {
        assert_eq!(MAX_JSON, 4 * 1024 * 1024);
        assert_eq!(MAX_BYTES, 40 * 1024 * 1024);
        assert!(is_https_url("https://example.com/path?x=1"));
        assert!(is_https_url("  HTTPS://api.github.com/repos/hl2802/goat/releases/latest  "));
        for bad in [
            "",
            "http://example.com/a",
            "file:///C:/a",
            "javascript:alert(1)",
            "https://",
            "https:///path",
            "https://:443/path",
            "https://example.com/a b",
            "https://example.com/\n",
        ] {
            assert!(!is_https_url(bad), "{bad}");
        }
        assert!(!exceeds_limit(MAX_JSON as u64, MAX_JSON));
        assert!(exceeds_limit(MAX_JSON as u64 + 1, MAX_JSON));
        assert!(!exceeds_limit(MAX_BYTES as u64, MAX_BYTES));
        assert!(exceeds_limit(MAX_BYTES as u64 + 1, MAX_BYTES));
    }
}
