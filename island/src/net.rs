//! The few requests goat makes to the internet, each for something the
//! user asked for (lyrics, weather, wallpapers). No cookies and nothing in
//! Windows' web cache; what is kept, the callers keep in the data folder.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use windows::Foundation::{
    AsyncOperationCompletedHandler, AsyncOperationWithProgressCompletedHandler, AsyncStatus, IAsyncOperation, IAsyncOperationWithProgress, Uri,
};
use windows::Storage::Streams::{DataReader, InputStreamOptions};
use windows::Win32::Foundation::{ERROR_TIMEOUT, E_INVALIDARG};
use windows::Web::Http::Filters::{HttpBaseProtocolFilter, HttpCacheReadBehavior, HttpCacheWriteBehavior, HttpCookieUsageBehavior};
use windows::Web::Http::{HttpClient, HttpCompletionOption};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::{Error, HSTRING, Interface, Result, RuntimeType};

use crate::log;

const USER_AGENT: &str = "goat";
/// Larger answers are refused (40 MiB).
pub const MAX_BYTES: u32 = 40 * 1024 * 1024;
/// The most a JSON answer may be (4 MiB).
pub const MAX_JSON: u32 = 4 * 1024 * 1024;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const STREAM_TIMEOUT: Duration = Duration::from_secs(10);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(30);

/// Rejects empty, non-HTTPS, whitespace-containing, or hostless URLs before
/// creating a `Uri` or issuing a network request.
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

fn effective_cap(most: u32) -> u32 {
    most.min(MAX_BYTES)
}

fn timeout_error() -> Error {
    Error::from_hresult(ERROR_TIMEOUT.into())
}

fn wait_bounded<T>(rx: &mpsc::Receiver<T>, timeout: Duration) -> std::result::Result<T, ()> {
    if timeout.is_zero() {
        return rx.try_recv().map_err(|_| ());
    }
    match rx.recv_timeout(timeout) {
        Ok(v) => Ok(v),
        Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => Err(()),
    }
}

fn await_progress<T, P>(op: &IAsyncOperationWithProgress<T, P>, timeout: Duration) -> Result<T>
where
    T: RuntimeType + 'static,
    P: RuntimeType + 'static,
{
    let (tx, rx) = mpsc::sync_channel(1);
    op.SetCompleted(&AsyncOperationWithProgressCompletedHandler::new(move |_, status| {
        let _ = tx.try_send(status);
        Ok(())
    }))?;
    match wait_bounded(&rx, timeout) {
        Ok(AsyncStatus::Completed) | Ok(_) => op.GetResults(),
        Err(()) => {
            let _ = op.Cancel();
            Err(timeout_error())
        }
    }
}

fn await_op<T>(op: &IAsyncOperation<T>, timeout: Duration) -> Result<T>
where
    T: RuntimeType + 'static,
{
    let (tx, rx) = mpsc::sync_channel(1);
    op.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, status| {
        let _ = tx.try_send(status);
        Ok(())
    }))?;
    match wait_bounded(&rx, timeout) {
        Ok(AsyncStatus::Completed) | Ok(_) => op.GetResults(),
        Err(()) => {
            let _ = op.Cancel();
            Err(timeout_error())
        }
    }
}

/// JSON in UTF-8, with or without a byte-order mark in front.
fn parse_json(body: &[u8]) -> Option<serde_json::Value> {
    serde_json::from_slice(body.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(body)).ok()
}

pub struct Net(HttpClient);

impl Net {
    pub fn new() -> Result<Net> {
        let filter = HttpBaseProtocolFilter::new()?;
        filter.SetAllowUI(false)?;
        // Windows' own unpacking fails on the weather service's compressed
        // answers (0x80072F8F: decoding failed), so plain ones are asked for.
        filter.SetAutomaticDecompression(false)?;
        filter.SetCookieUsageBehavior(HttpCookieUsageBehavior::NoCookies)?;
        let cache = filter.CacheControl()?;
        cache.SetReadBehavior(HttpCacheReadBehavior::NoCache)?;
        cache.SetWriteBehavior(HttpCacheWriteBehavior::NoCache)?;
        let client = HttpClient::Create(&filter)?;
        client.DefaultRequestHeaders()?.UserAgent()?.TryParseAdd(&HSTRING::from(USER_AGENT))?;
        Ok(Net(client))
    }

    /// At most `MAX_JSON` bytes are read: every answer we ask for is far
    /// smaller, and a server could otherwise send without end.
    pub fn json(&self, url: &str) -> Result<Option<serde_json::Value>> {
        let Some(body) = self.bytes_up_to(url, MAX_JSON)? else { return Ok(None) };
        Ok(parse_json(&body))
    }

    pub fn bytes(&self, url: &str) -> Result<Option<Vec<u8>>> {
        self.bytes_up_to(url, MAX_BYTES)
    }

    /// The answer's bytes, when there are at most `most.min(MAX_BYTES)` of them.
    pub fn bytes_up_to(&self, url: &str, most: u32) -> Result<Option<Vec<u8>>> {
        if !is_https_url(url) {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        let cap = effective_cap(most);
        let uri = Uri::CreateUri(&HSTRING::from(url.trim()))?;
        if !uri.SchemeName()?.to_string_lossy().eq_ignore_ascii_case("https") {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        let deadline = Instant::now() + TOTAL_TIMEOUT;
        // Only the headers first: the body is read below, a piece at a time, with bounded waits.
        let req = self.0.GetWithOptionAsync(&uri, HttpCompletionOption::ResponseHeadersRead)?;
        let resp = await_progress(&req, CONNECT_TIMEOUT)?;
        if let Ok(msg) = resp.RequestMessage()
            && let Ok(final_uri) = msg.RequestUri()
            && !final_uri.SchemeName()?.to_string_lossy().eq_ignore_ascii_case("https")
        {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        if !resp.IsSuccessStatusCode()? {
            return Ok(None);
        }
        // Refused before reading, when the server says how long it is.
        let said = resp.Content()?.Headers()?.ContentLength().ok().and_then(|n| n.Value().ok());
        if said.is_some_and(|n| n > u64::from(cap)) {
            return Ok(None);
        }
        let stream_op = resp.Content()?.ReadAsInputStreamAsync()?;
        let stream = await_progress(&stream_op, deadline.saturating_duration_since(Instant::now()).min(STREAM_TIMEOUT))?;
        let reader = DataReader::CreateDataReader(&stream)?;
        reader.SetInputStreamOptions(InputStreamOptions::Partial)?;
        read_capped(
            || {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(timeout_error());
                }
                let load_op: IAsyncOperation<u32> = reader.LoadAsync(PIECE)?.cast()?;
                let n = await_op(&load_op, remaining.min(STREAM_TIMEOUT))?;
                let mut piece = vec![0u8; n as usize];
                reader.ReadBytes(&mut piece)?;
                Ok(piece)
            },
            cap,
        )
    }
}

/// How much of an answer is read at a time.
const PIECE: u32 = 64 * 1024;

/// The pieces `next` gives until an empty one, or `None` as soon as they
/// come to more than `most` bytes (the rest is never read).
fn read_capped(mut next: impl FnMut() -> Result<Vec<u8>>, most: u32) -> Result<Option<Vec<u8>>> {
    let mut out = Vec::new();
    loop {
        let piece = next()?;
        if piece.is_empty() {
            return Ok(Some(out));
        }
        out.extend_from_slice(&piece);
        if out.len() > most as usize {
            return Ok(None);
        }
    }
}

/// Runs `job` on a thread of its own, ready for `Net`.
pub fn spawn(name: &str, job: impl FnOnce() + Send + 'static) {
    let spawned = std::thread::Builder::new().name(name.into()).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        job();
    });
    if let Err(e) = spawned {
        log::debug(&format!("{name} thread failed: {e}"));
    }
}

pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_is_read_with_or_without_a_byte_order_mark() {
        assert_eq!(parse_json(b"{\"a\":1}"), Some(serde_json::json!({"a": 1})));
        assert_eq!(parse_json(b"\xEF\xBB\xBF[1,2]"), Some(serde_json::json!([1, 2])));
        assert_eq!(parse_json(b"not json"), None);
    }

    #[test]
    fn an_answer_too_long_is_given_up_without_reading_the_rest() {
        let mut asked = 0;
        let got = read_capped(
            || {
                asked += 1;
                Ok(vec![7u8; 4])
            },
            10,
        );
        assert_eq!(got.unwrap(), None);
        assert_eq!(asked, 3, "stopped at the chunk that went over");
        let mut parts = vec![vec![1u8, 2], vec![3], vec![]].into_iter();
        assert_eq!(read_capped(|| Ok(parts.next().unwrap_or_default()), 3).unwrap(), Some(vec![1, 2, 3]), "exactly the most is fine");
    }

    #[test]
    fn query_values_are_percent_encoded() {
        assert_eq!(url_encode("AC/DC & Me ü"), "AC%2FDC%20%26%20Me%20%C3%BC");
        assert_eq!(url_encode("a-b_c.d~"), "a-b_c.d~");
    }

    #[test]
    fn https_scheme_size_limits_and_timeout_guards_work() {
        assert_eq!(MAX_JSON, 4 * 1024 * 1024);
        assert_eq!(MAX_BYTES, 40 * 1024 * 1024);
        assert_eq!(effective_cap(MAX_BYTES + 1024), MAX_BYTES);
        assert_eq!(effective_cap(MAX_JSON), MAX_JSON);

        assert!(is_https_url("https://api.open-meteo.com/v1/forecast"));
        for bad in [
            "",
            "http://example.com/a",
            "file:///C:/secret.txt",
            "javascript:alert(1)",
            "https://",
            "https:///path",
            "https://:8443/path",
            "https://example.com/a b",
        ] {
            assert!(!is_https_url(bad), "{bad}");
        }

        let (_tx, rx) = mpsc::sync_channel::<()>(1);
        assert_eq!(wait_bounded(&rx, Duration::from_millis(5)), Err(()));

        let net = Net::new().unwrap();
        assert!(net.bytes_up_to("http://example.com/test", 1024).is_err());
        assert!(net.bytes_up_to("file:///C:/Windows/win.ini", 1024).is_err());
        assert!(net.json("http://example.com/test.json").is_err());
    }
}
