// ABOUTME: Hands one address or folder to the operating system's own handler. The commands that
// ABOUTME: call it decide what may be handed over; nothing here is reachable from the webview.

use std::ffi::OsStr;
use std::io;

#[cfg(unix)]
pub(crate) fn open_with_system(target: &OsStr) -> io::Result<()> {
    // Linux ships no Emend build; `xdg-open` keeps a development build working there.
    let program = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "xdg-open"
    };
    run_opener(std::process::Command::new(program).arg(target))
}

/// A launcher that ran but exited unsuccessfully opened nothing. The error's text is what the
/// launcher wrote to its error output, which goes to a file so that no program it leaves running
/// can hold this call open.
#[cfg(unix)]
fn run_opener(command: &mut std::process::Command) -> io::Result<()> {
    let said = tempfile::NamedTempFile::new()?;
    let status = command.stderr(said.reopen()?).status()?;
    if status.success() {
        return Ok(());
    }
    let text = std::fs::read(said.path())?;
    Err(io::Error::other(
        String::from_utf8_lossy(&text).into_owned(),
    ))
}

#[cfg(windows)]
pub(crate) fn open_with_system(target: &OsStr) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let address: Vec<u16> = target.encode_wide().chain(Some(0)).collect();
    // SAFETY: `verb` and `address` are NUL-terminated and outlive the call, the remaining pointers
    // may be null, and `CoUninitialize` runs only after a `CoInitializeEx` that succeeded here.
    let (outcome, failure) = unsafe {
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
        // Read before any other call can replace it.
        let failure = io::Error::last_os_error();
        if initialized >= 0 {
            CoUninitialize();
        }
        (outcome, failure)
    };
    // `ShellExecuteW` reports success as any value above 32.
    if outcome > 32 {
        Ok(())
    } else if failure.raw_os_error() == Some(0) {
        // Windows gave no error, and its text for that says the operation succeeded.
        Err(io::Error::other(""))
    } else {
        Err(failure)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn external_link_treats_an_opener_that_fails_or_is_missing_as_not_opened() {
        assert!(run_opener(&mut Command::new("true")).is_ok());
        assert!(run_opener(&mut Command::new("false")).is_err());
        assert!(run_opener(&mut Command::new("emend-no-such-opener")).is_err());
    }

    #[test]
    fn a_failed_opener_reports_its_own_text_and_nothing_where_it_wrote_none() {
        let text = |script: &str| {
            run_opener(Command::new("sh").args(["-c", script]))
                .unwrap_err()
                .to_string()
        };

        assert_eq!(
            text("printf '  no file manager here \\n' >&2; exit 3"),
            "  no file manager here \n"
        );
        assert_eq!(text("exit 3"), "");
    }
}
