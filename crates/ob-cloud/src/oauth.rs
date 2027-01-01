//! OAuth 2 pieces shared by the providers: PKCE, the browser, a one-shot loopback listener
//! for the redirect, and form posts to token endpoints.

use anyhow::{bail, Context, Result};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The provider rejected the saved sign-in; the person has to sign in again.
#[derive(Debug)]
pub struct SignInRequired(pub &'static str);

impl std::fmt::Display for SignInRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Sign in to {} again.", self.0)
    }
}

impl std::error::Error for SignInRequired {}

/// A random string of URL-safe characters.
pub fn random_token() -> String {
    let mut bytes = Vec::with_capacity(32);
    bytes.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    bytes.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    URL_SAFE_NO_PAD.encode(bytes)
}

/// A PKCE verifier and its S256 challenge.
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

impl Pkce {
    pub fn new() -> Self {
        let verifier = random_token();
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        Pkce {
            verifier,
            challenge,
        }
    }
}

impl Default for Pkce {
    fn default() -> Self {
        Self::new()
    }
}

/// `key=value&…` with values percent-encoded.
pub fn query(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => match u8::from_str_radix(&text[i + 1..i + 3], 16) {
                Ok(byte) => {
                    out.push(byte);
                    i += 2;
                }
                Err(_) => out.push(b'%'),
            },
            byte => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The value of `key` in a query string.
pub fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        (decode(k) == key).then(|| decode(v))
    })
}

pub fn open_browser(url: &str) -> Result<()> {
    webbrowser::open(url).context("Could not open the web browser")
}

/// A listener on 127.0.0.1 for the provider's redirect back to this app.
pub struct Loopback {
    listener: TcpListener,
    pub redirect_uri: String,
}

impl Loopback {
    /// Listens on any free port; for providers that accept any loopback port (Google).
    pub fn bind() -> Result<Self> {
        Self::bind_at(0, "")
    }

    /// Listens on a fixed port, for providers that need the exact redirect URI registered
    /// (Dropbox). `path` starts with `/` or is empty.
    pub fn bind_at(port: u16, path: &str) -> Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port))
            .context("Could not listen for the sign-in reply")?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        Ok(Loopback {
            listener,
            redirect_uri: format!("http://127.0.0.1:{port}{path}"),
        })
    }

    /// Waits for the browser's redirect and returns the `code`, after checking `state`.
    pub fn wait_for_code(&self, state: &str, cancel: &AtomicBool) -> Result<String> {
        let deadline = Instant::now() + Duration::from_secs(300);
        loop {
            if cancel.load(Ordering::Relaxed) {
                bail!("Sign-in cancelled.");
            }
            if Instant::now() > deadline {
                bail!("Sign-in timed out. Try again.");
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if let Some(result) = answer(stream, state)? {
                        return result;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(e) => return Err(e).context("The sign-in reply could not be read"),
            }
        }
    }
}

/// Reads one request. Returns None for requests that aren't the redirect (a favicon).
fn answer(stream: TcpStream, state: &str) -> Result<Option<Result<String>>> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let target = line.split_whitespace().nth(1).unwrap_or_default();
    let Some((_, query)) = target.split_once('?') else {
        respond(stream, 404, "Not found.")?;
        return Ok(None);
    };
    let result = if let Some(error) = query_value(query, "error") {
        Err(anyhow::anyhow!("Sign-in was not completed ({error})."))
    } else if query_value(query, "state").as_deref() != Some(state) {
        Err(anyhow::anyhow!(
            "The sign-in reply did not match this request. Try again."
        ))
    } else {
        query_value(query, "code")
            .filter(|code| !code.is_empty())
            .context("The sign-in reply had no code.")
    };
    let page = if result.is_ok() {
        "Signed in. You can close this window and return to Jolly Budget."
    } else {
        "Sign-in did not finish. Return to Jolly Budget and try again."
    };
    respond(stream, 200, page)?;
    Ok(Some(result))
}

fn respond(mut stream: TcpStream, status: u16, text: &str) -> Result<()> {
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>Jolly Budget</title><body style=\"font-family:sans-serif;padding:3em\"><p>{text}</p>"
    );
    write!(
        stream,
        "HTTP/1.1 {status} OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    Ok(())
}

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(90)))
        .build()
        .into()
}

/// Reads a response body as text, at most `limit` bytes.
pub fn text(response: &mut ureq::http::Response<ureq::Body>, limit: u64) -> Result<String> {
    Ok(response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_string()?)
}

/// Posts a form to a token endpoint and returns the JSON reply.
pub fn token_request(
    url: &str,
    fields: &[(&str, &str)],
    provider: &'static str,
) -> Result<serde_json::Value> {
    let mut response = agent()
        .post(url)
        .send_form(fields.iter().copied())
        .with_context(|| format!("Could not reach {provider}"))?;
    let status = response.status().as_u16();
    let body = text(&mut response, 1 << 20)?;
    if status == 400 || status == 401 {
        let value: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
        if value["error"] == "invalid_grant" {
            return Err(SignInRequired(provider).into());
        }
        bail!(
            "{provider} refused the sign-in: {}",
            value["error_description"]
                .as_str()
                .or(value["error"].as_str())
                .unwrap_or("unknown error")
        );
    }
    if status != 200 {
        bail!("{provider} sign-in failed (HTTP {status}).");
    }
    serde_json::from_str(&body).context("The sign-in reply was not JSON")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_is_s256_of_the_verifier() {
        let pkce = Pkce::new();
        assert_eq!(pkce.verifier.len(), 43);
        assert_eq!(
            pkce.challenge,
            URL_SAFE_NO_PAD.encode(Sha256::digest(pkce.verifier.as_bytes()))
        );
    }

    #[test]
    fn query_strings_round_trip() {
        let q = query(&[("redirect_uri", "http://127.0.0.1:5/"), ("scope", "a b")]);
        assert_eq!(q, "redirect_uri=http%3A%2F%2F127.0.0.1%3A5%2F&scope=a%20b");
        assert_eq!(
            query_value("code=4%2F0A+b&state=x", "code").as_deref(),
            Some("4/0A b")
        );
    }

    #[test]
    fn loopback_returns_the_code_and_checks_state() {
        let loopback = Loopback::bind().unwrap();
        let address = loopback
            .redirect_uri
            .trim_start_matches("http://")
            .to_owned();
        let browser = std::thread::spawn(move || {
            let mut stream = TcpStream::connect(&address).unwrap();
            write!(
                stream,
                "GET /?state=s1&code=abc HTTP/1.1\r\nHost: x\r\n\r\n"
            )
            .unwrap();
            let mut reply = String::new();
            std::io::Read::read_to_string(&mut stream, &mut reply).unwrap();
            reply
        });
        let code = loopback
            .wait_for_code("s1", &AtomicBool::new(false))
            .unwrap();
        assert_eq!(code, "abc");
        assert!(browser.join().unwrap().contains("Signed in"));
    }
}
