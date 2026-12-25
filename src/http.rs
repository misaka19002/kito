//! Sending a request on a worker thread, so the window never waits on the network.

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use cpui::Waker;

use crate::model::{BodyKind, Param, Request};

/// Bodies longer than this are cut before they reach the view, which redraws them each frame.
const BODY_DISPLAY_LIMIT: usize = 2 * 1024 * 1024;

/// What came back, or why nothing did.
pub struct Outcome {
    /// 0 when the request failed before a response arrived.
    pub status: u16,
    pub reason: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    /// The body re-indented as JSON, when it is JSON.
    pub json: Option<String>,
    pub elapsed: Duration,
    /// Bytes received, before the display limit.
    pub size: usize,
    pub url: String,
    pub error: Option<String>,
}

impl Outcome {
    fn failed(url: String, started: Instant, error: String) -> Outcome {
        Outcome {
            status: 0,
            reason: String::new(),
            headers: Vec::new(),
            body: String::new(),
            json: None,
            elapsed: started.elapsed(),
            size: 0,
            url,
            error: Some(error),
        }
    }

    /// The body as the response panel shows it.
    pub fn view(&self, pretty: bool) -> &str {
        match (&self.json, pretty) {
            (Some(json), true) => json,
            _ => &self.body,
        }
    }

    /// `200 OK`, or `Failed` when no response arrived.
    pub fn status_text(&self) -> String {
        if self.status == 0 {
            "Failed".to_string()
        } else if self.reason.is_empty() {
            self.status.to_string()
        } else {
            format!("{} {}", self.status, self.reason)
        }
    }
}

/// Runs `request` and hands the outcome, tagged with the request's id so the tab that asked for it
/// can show it, to the window, which wakes to draw it.
pub fn spawn(
    request: Request,
    timeout: Duration,
    sender: Sender<(u64, Outcome)>,
    waker: Option<Waker>,
) {
    let id = request.id;
    std::thread::spawn(move || {
        let outcome = execute(&request, timeout);
        let _ = sender.send((id, outcome));
        if let Some(waker) = waker {
            waker.wake();
        }
    });
}

/// Sends `request` and reads the whole response. Blocks.
pub fn execute(request: &Request, timeout: Duration) -> Outcome {
    let url = with_query(&normalize(&request.url), &request.params);
    let started = Instant::now();

    let client = match reqwest::blocking::Client::builder()
        .timeout(timeout)
        .build()
    {
        Ok(client) => client,
        Err(error) => return Outcome::failed(url, started, describe(&error)),
    };

    let method = reqwest::Method::from_bytes(request.method.as_str().as_bytes())
        .unwrap_or(reqwest::Method::GET);
    let mut builder = client.request(method, &url);

    let (mut has_content_type, mut has_user_agent) = (false, false);
    for header in request.headers.iter().filter(|h| h.enabled) {
        let name = header.name.trim();
        if name.is_empty() {
            continue;
        }
        has_content_type |= name.eq_ignore_ascii_case("content-type");
        has_user_agent |= name.eq_ignore_ascii_case("user-agent");
        builder = builder.header(name, header.value.as_str());
    }
    if !has_user_agent {
        builder = builder.header("user-agent", concat!("kito/", env!("CARGO_PKG_VERSION")));
    }

    let body = request.body.trim();
    if request.body_kind != BodyKind::None && !body.is_empty() {
        if let (false, Some(content_type)) = (has_content_type, request.body_kind.content_type()) {
            builder = builder.header("content-type", content_type);
        }
        builder = builder.body(request.body.clone());
    }

    let response = match builder.send() {
        Ok(response) => response,
        Err(error) => return Outcome::failed(url, started, describe(&error)),
    };

    let status = response.status();
    let headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.to_string(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        })
        .collect();

    let bytes = match response.bytes() {
        Ok(bytes) => bytes,
        Err(error) => {
            return Outcome {
                status: status.as_u16(),
                reason: status.canonical_reason().unwrap_or_default().to_string(),
                headers,
                ..Outcome::failed(url, started, describe(&error))
            }
        }
    };

    let size = bytes.len();
    let mut body =
        String::from_utf8_lossy(&bytes[..bytes.len().min(BODY_DISPLAY_LIMIT)]).into_owned();
    if size > BODY_DISPLAY_LIMIT {
        body.push_str(&format!(
            "\n\n[kito: {} bytes not shown]",
            size - BODY_DISPLAY_LIMIT
        ));
    }
    let json = serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|value| serde_json::to_string_pretty(&value).ok());

    Outcome {
        status: status.as_u16(),
        reason: status.canonical_reason().unwrap_or_default().to_string(),
        headers,
        body,
        json,
        elapsed: started.elapsed(),
        size,
        url,
        error: None,
    }
}

/// Adds a scheme where the user left it out, so `httpbin.org/get` still sends.
pub fn normalize(url: &str) -> String {
    let url = url.trim();
    if url.is_empty() || url.contains("://") {
        url.to_string()
    } else {
        format!("https://{url}")
    }
}

/// Appends the enabled parameters to `url`, keeping any query it already has.
pub fn with_query(url: &str, params: &[Param]) -> String {
    let query: Vec<String> = params
        .iter()
        .filter(|param| param.enabled && !param.name.trim().is_empty())
        .map(|param| format!("{}={}", quote(param.name.trim()), quote(param.value.trim())))
        .collect();
    if query.is_empty() {
        return url.to_string();
    }
    let separator = if !url.contains('?') {
        "?"
    } else if url.ends_with('?') || url.ends_with('&') {
        ""
    } else {
        "&"
    };
    format!("{url}{separator}{}", query.join("&"))
}

/// Percent-encodes everything but the unreserved characters of RFC 3986.
pub fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The message with the underlying causes, which reqwest alone tends to leave out.
fn describe(error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        let text = cause.to_string();
        if !message.contains(&text) {
            message.push_str(": ");
            message.push_str(&text);
        }
        source = cause.source();
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    fn param(name: &str, value: &str) -> Param {
        Param {
            enabled: true,
            name: name.to_string(),
            value: value.to_string(),
        }
    }

    #[test]
    fn a_bare_host_gets_https() {
        assert_eq!(normalize(" httpbin.org/get "), "https://httpbin.org/get");
        assert_eq!(normalize("http://a.b"), "http://a.b");
        assert_eq!(normalize(""), "");
    }

    #[test]
    fn parameters_join_the_existing_query() {
        assert_eq!(with_query("https://a.b/p", &[]), "https://a.b/p");
        assert_eq!(
            with_query("https://a.b/p", &[param("q", "a b")]),
            "https://a.b/p?q=a%20b"
        );
        assert_eq!(
            with_query("https://a.b/p?x=1", &[param("y", "2")]),
            "https://a.b/p?x=1&y=2"
        );
        assert_eq!(
            with_query("https://a.b/p?", &[param("y", "2")]),
            "https://a.b/p?y=2"
        );
    }

    #[test]
    fn disabled_and_unnamed_parameters_are_left_out() {
        let mut off = param("q", "1");
        off.enabled = false;
        let blank = param("  ", "1");
        assert_eq!(with_query("https://a.b", &[off, blank]), "https://a.b");
    }
}
