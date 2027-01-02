// ABOUTME: Thin IPC commands (§3.1) that open an address in the user's default browser: the fixed
// ABOUTME: install pages, and a document's http(s) links. The webview never navigates or fetches them.

use std::ffi::OsStr;
use std::io;

use serde::Serialize;
use tauri::{State, Url};

use super::system_opener::open_with_system;
use crate::store::log::{AppEvent, AppLog, ErrorValue};

/// Every address Emend may hand to the operating system. The provider install pages (FR-X-7) are
/// mirrored by `src/onboarding/providerMeta.ts`.
pub const ALLOWED_ADDRESSES: [&str; 2] = [
    "https://code.claude.com/docs/en/quickstart",
    "https://docs.github.com/copilot/how-tos/copilot-cli",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExternalLinkError {
    AddressNotAllowed,
    OpenFailed,
}

/// Hands `url` to `open` when it is exactly one of `ALLOWED_ADDRESSES`, and refuses it otherwise.
pub fn open_external_link_with(
    url: &str,
    open: impl FnOnce(&str) -> io::Result<()>,
) -> Result<(), ExternalLinkError> {
    if !ALLOWED_ADDRESSES.contains(&url) {
        return Err(ExternalLinkError::AddressNotAllowed);
    }
    open(url).map_err(|_| ExternalLinkError::OpenFailed)
}

/// [`open_external_link_with`], recording an opener that failed in `log` (TD-34). The record never
/// holds the address.
pub fn open_external_link_logging(
    url: &str,
    log: &AppLog,
    open: impl FnOnce(&str) -> io::Result<()>,
) -> Result<(), ExternalLinkError> {
    open_external_link_with(url, |address| {
        open(address).inspect_err(|error| {
            log.record(AppEvent::ExternalLinkOpenFailed(ErrorValue::io(error)))
        })
    })
}

/// Hands `url` to `open`, as the URL it parses to, when it is an `http` or `https` address, and
/// refuses it otherwise.
pub fn open_web_link_with(
    url: &str,
    open: impl FnOnce(&str) -> io::Result<()>,
) -> Result<(), ExternalLinkError> {
    // The parser forgives surrounding space and embedded tabs; an address with either is refused.
    let lower = url.to_ascii_lowercase();
    let written_as_web = (lower.starts_with("http:") || lower.starts_with("https:"))
        && !url.chars().any(char::is_control);
    let parsed = written_as_web
        .then(|| Url::parse(url).ok())
        .flatten()
        .filter(Url::has_host)
        .ok_or(ExternalLinkError::AddressNotAllowed)?;
    open(parsed.as_str()).map_err(|_| ExternalLinkError::OpenFailed)
}

/// [`open_web_link_with`], recording an opener that failed in `log` (TD-34). The record never holds
/// the address.
pub fn open_web_link_logging(
    url: &str,
    log: &AppLog,
    open: impl FnOnce(&str) -> io::Result<()>,
) -> Result<(), ExternalLinkError> {
    open_web_link_with(url, |address| {
        open(address).inspect_err(|error| {
            log.record(AppEvent::ExternalLinkOpenFailed(ErrorValue::io(error)))
        })
    })
}

#[tauri::command]
pub async fn open_web_link(url: String, log: State<'_, AppLog>) -> Result<(), ExternalLinkError> {
    let log = log.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        open_web_link_logging(&url, &log, |address| open_with_system(OsStr::new(address)))
    })
    .await
    .unwrap_or(Err(ExternalLinkError::OpenFailed))
}

/// `async` + `spawn_blocking` for the same reason as `detect_providers`: the operating system's
/// handler may be slow, and a sync command would hold the Tauri main thread while it is.
#[tauri::command]
pub async fn open_external_link(
    url: String,
    log: State<'_, AppLog>,
) -> Result<(), ExternalLinkError> {
    let log = log.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        open_external_link_logging(&url, &log, |address| open_with_system(OsStr::new(address)))
    })
    .await
    .unwrap_or(Err(ExternalLinkError::OpenFailed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attempt(url: &str) -> (Result<(), ExternalLinkError>, Vec<String>) {
        let mut opened = Vec::new();
        let result = open_external_link_with(url, |address| {
            opened.push(address.to_string());
            Ok(())
        });
        (result, opened)
    }

    #[test]
    fn external_link_hands_each_listed_address_to_the_opener_unchanged() {
        for url in ALLOWED_ADDRESSES {
            assert_eq!(attempt(url), (Ok(()), vec![url.to_string()]));
        }
    }

    #[test]
    fn external_link_refuses_every_address_not_on_the_list_without_opening_it() {
        for url in [
            "",
            "https://example.com/",
            "http://code.claude.com/docs/en/quickstart",
            "https://code.claude.com/docs/en/quickstart/",
            "https://code.claude.com/docs/en/quickstart?next=https://example.com",
            "https://code.claude.com/docs/en/quickstart.example.com",
            "https://code.claude.com/docs/en",
            "HTTPS://CODE.CLAUDE.COM/docs/en/quickstart",
            " https://docs.github.com/copilot/how-tos/copilot-cli",
            "https://docs.github.com/copilot/how-tos/copilot-cli\n",
            "file:///etc/passwd",
            "/Applications/Calculator.app",
        ] {
            assert_eq!(
                attempt(url),
                (Err(ExternalLinkError::AddressNotAllowed), Vec::new()),
                "{url:?}"
            );
        }
    }

    #[test]
    fn external_link_reports_a_browser_that_cannot_be_opened() {
        let result = open_external_link_with(ALLOWED_ADDRESSES[0], |_| {
            Err(io::Error::other("no browser"))
        });

        assert_eq!(result, Err(ExternalLinkError::OpenFailed));
    }

    fn attempt_web(url: &str) -> (Result<(), ExternalLinkError>, Vec<String>) {
        let mut opened = Vec::new();
        let result = open_web_link_with(url, |address| {
            opened.push(address.to_string());
            Ok(())
        });
        (result, opened)
    }

    #[test]
    fn web_link_hands_http_and_https_addresses_to_the_opener() {
        for (url, handed) in [
            ("http://example.com/a?b=c#d", "http://example.com/a?b=c#d"),
            ("https://example.com/", "https://example.com/"),
            ("HTTPS://Example.com", "https://example.com/"),
            ("https://example.com/a b", "https://example.com/a%20b"),
        ] {
            assert_eq!(
                attempt_web(url),
                (Ok(()), vec![handed.to_string()]),
                "{url}"
            );
        }
    }

    #[test]
    fn web_link_refuses_every_address_that_is_not_http_or_https_without_opening_it() {
        for url in [
            "",
            "mailto:a@example.com",
            "file:///etc/passwd",
            "ftp://example.com/",
            "javascript:alert(1)",
            "ms-settings:network",
            "httpx://example.com/",
            "/Applications/Calculator.app",
            r"C:\Windows\System32\calc.exe",
            r"\\host\share\run.exe",
            "www.example.com",
            "//example.com/",
            " https://example.com/",
            "ht\ttps://example.com/",
            "https://exa\nmple.com/",
            "http://",
        ] {
            assert_eq!(
                attempt_web(url),
                (Err(ExternalLinkError::AddressNotAllowed), Vec::new()),
                "{url:?}"
            );
        }
    }

    #[test]
    fn web_link_reports_a_browser_that_cannot_be_opened() {
        let result = open_web_link_with("https://example.com/", |_| {
            Err(io::Error::other("no browser"))
        });

        assert_eq!(result, Err(ExternalLinkError::OpenFailed));
    }
}
