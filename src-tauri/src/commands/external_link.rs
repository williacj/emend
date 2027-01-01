// ABOUTME: Thin IPC command (§3.1) that opens a web address in the user's default browser, only
// ABOUTME: for the fixed addresses listed here; the webview never navigates or fetches them.

use std::io;

use serde::Serialize;
use tauri::State;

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

/// `async` + `spawn_blocking` for the same reason as `detect_providers`: the operating system's
/// handler may be slow, and a sync command would hold the Tauri main thread while it is.
#[tauri::command]
pub async fn open_external_link(
    url: String,
    log: State<'_, AppLog>,
) -> Result<(), ExternalLinkError> {
    let log = log.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        open_external_link_logging(&url, &log, open_in_default_browser)
    })
    .await
    .unwrap_or(Err(ExternalLinkError::OpenFailed))
}

#[cfg(unix)]
fn open_in_default_browser(url: &str) -> io::Result<()> {
    // Linux ships no Emend build; `xdg-open` keeps a development build working there.
    let program = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "xdg-open"
    };
    run_opener(std::process::Command::new(program).arg(url))
}

/// A launcher that ran but exited unsuccessfully opened nothing.
#[cfg(unix)]
fn run_opener(command: &mut std::process::Command) -> io::Result<()> {
    let status = command.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "the system opener ended with {status}"
        )))
    }
}

#[cfg(windows)]
fn open_in_default_browser(url: &str) -> io::Result<()> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let address: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
    // SAFETY: `verb` and `address` are NUL-terminated and outlive the call, the remaining pointers
    // may be null, and `CoUninitialize` runs only after a `CoInitializeEx` that succeeded here.
    let outcome = unsafe {
        // The shell may hand the address to a COM extension, so this thread joins an apartment.
        let initialized = CoInitializeEx(
            null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        let outcome = ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            address.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        ) as isize;
        if initialized >= 0 {
            CoUninitialize();
        }
        outcome
    };
    // `ShellExecuteW` reports success as any value above 32.
    if outcome > 32 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "ShellExecuteW failed with {outcome}"
        )))
    }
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

    #[cfg(unix)]
    #[test]
    fn external_link_treats_an_opener_that_fails_or_is_missing_as_not_opened() {
        use std::process::Command;

        assert!(run_opener(&mut Command::new("true")).is_ok());
        assert!(run_opener(&mut Command::new("false")).is_err());
        assert!(run_opener(&mut Command::new("emend-no-such-opener")).is_err());
    }
}
