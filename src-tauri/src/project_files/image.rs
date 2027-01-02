// ABOUTME: The one route by which a project's image file reaches the window (§3.3b, TD-35): resolves
// ABOUTME: the address, confines it, checks where the opened file really is, and reads it.

use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use percent_encoding::percent_decode_str;
use serde::Serialize;

use crate::commands::path_confine::confine;

/// The largest image file the route serves (§3.3b (5)).
const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

/// What the window gets back for one image (§3.3b (1)).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum ImageReply {
    Served {
        #[serde(rename = "dataUrl")]
        data_url: String,
    },
    Missing,
    Unreadable,
    TooLarge,
}

/// The places the route can be held, so that a test can change the filesystem there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RouteStep {
    /// The path is confined and not yet opened.
    PathChecked,
    /// The file is open and not yet located.
    Opened,
    /// The open file is inside the project and none of it has been read.
    LocationChecked,
    /// The size is within the limit and the contents are not yet read.
    SizeChecked,
    /// The file has been dealt with and its location is not yet checked again.
    ImageRead,
}

/// Loads the image that `address`, as written in the document at `document_path`, names in the
/// project at `root`. `root` is the real location recorded when the project opened.
pub fn load_image(root: &Path, document_path: &str, address: &str) -> ImageReply {
    load_image_with(
        root,
        document_path,
        address,
        &mut |_| {},
        &open_file_location,
    )
}

/// [`load_image`], calling `reach` at each [`RouteStep`] and asking `locate` where the open file
/// really is.
fn load_image_with(
    root: &Path,
    document_path: &str,
    address: &str,
    reach: &mut dyn FnMut(RouteStep),
    locate: &dyn Fn(&File) -> io::Result<PathBuf>,
) -> ImageReply {
    if has_scheme(address) {
        return ImageReply::Unreadable;
    }
    let Some(real) = resolve(root, document_path, address) else {
        return ImageReply::Missing;
    };
    reach(RouteStep::PathChecked);

    let mut file = match open(&real) {
        Ok(file) => file,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return ImageReply::Missing
        }
        Err(_) => return ImageReply::Unreadable,
    };
    reach(RouteStep::Opened);

    // The open file's own location, not the path's: a path can be replaced after it is checked.
    let inside = |file: &File| locate(file).is_ok_and(|location| location.starts_with(root));
    if !inside(&file) {
        return ImageReply::Missing;
    }
    reach(RouteStep::LocationChecked);
    let reply = read_image(&mut file, &real, reach);
    reach(RouteStep::ImageRead);
    if inside(&file) {
        reply
    } else {
        ImageReply::Missing
    }
}

/// Whether `address` starts with a scheme. A single letter before the colon is a Windows drive.
fn has_scheme(address: &str) -> bool {
    address.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && scheme.starts_with(|first: char| first.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}

/// Steps 1 to 4 of §3.3b (2): the real location of the file `address` names, or `None` where the
/// route refuses the address or there is no file there.
fn resolve(root: &Path, document_path: &str, address: &str) -> Option<PathBuf> {
    let written = &address[..address.find(['?', '#']).unwrap_or(address.len())];
    let decoded = percent_decode_str(written).decode_utf8().ok()?;
    if address.contains('\0')
        || decoded.is_empty()
        || decoded.contains('\0')
        || is_absolute(&decoded)
    {
        return None;
    }

    if document_path.is_empty() || document_path.contains('\0') || is_absolute(document_path) {
        return None;
    }
    let mut parts = Vec::new();
    push_parts(&mut parts, document_path)?;
    parts.pop()?;
    push_parts(&mut parts, &decoded)?;

    let confined = confine(root, &parts.join("/")).ok()?;
    let real = confined.canonicalize().ok()?;
    real.starts_with(root).then_some(real)
}

/// Whether `path` starts at a root, a Windows drive or a network prefix, on any system.
fn is_absolute(path: &str) -> bool {
    let mut chars = path.chars();
    match chars.next() {
        Some('/' | '\\') => true,
        Some(first) => first.is_ascii_alphabetic() && chars.next() == Some(':'),
        None => false,
    }
}

/// Adds `path` to `parts`, resolving `.` and `..` in its text. `None` where it climbs above the
/// first of `parts`.
fn push_parts(parts: &mut Vec<String>, path: &str) -> Option<()> {
    for component in Path::new(path).components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::Normal(part) => {
                let part = part.to_str()?;
                // No Windows file name holds a colon, and joining `C:x` would leave the root.
                if cfg!(windows) && part.contains(':') {
                    return None;
                }
                parts.push(part.to_string());
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(())
}

/// Opens `path` for reading without waiting, so that a pipe put there cannot hold the route.
fn open(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NONBLOCK);
    options.open(path)
}

/// §3.3b (4) and (5): the type and the limit, all read through the open `file`, whose real
/// location is `path`.
fn read_image(file: &mut File, path: &Path, reach: &mut dyn FnMut(RouteStep)) -> ImageReply {
    let Ok(metadata) = file.metadata() else {
        return ImageReply::Unreadable;
    };
    if !metadata.is_file() {
        return ImageReply::Unreadable;
    }
    if metadata.len() > MAX_IMAGE_BYTES {
        return ImageReply::TooLarge;
    }
    reach(RouteStep::SizeChecked);

    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    // One byte past the limit is enough to show that the file has grown beyond it.
    if file
        .take(MAX_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return ImageReply::Unreadable;
    }
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return ImageReply::TooLarge;
    }
    let Some(mime) = image_type(&bytes, path) else {
        return ImageReply::Unreadable;
    };
    let mut data_url = format!("data:{mime};base64,");
    STANDARD.encode_string(&bytes, &mut data_url);
    ImageReply::Served { data_url }
}

/// The type of §3.3b (4) that `bytes` are, or that the name of an SVG file says they are.
fn image_type(bytes: &[u8], path: &Path) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
            .then_some("image/svg+xml")
    }
}

/// Where the system says the open `file` is. It asks about the file, never about a path.
#[cfg(target_os = "linux")]
fn open_file_location(file: &File) -> io::Result<PathBuf> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::MetadataExt;

    // Linux still names the old place of a deleted file, with a note on the end.
    if file.metadata()?.nlink() == 0 {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

#[cfg(target_os = "macos")]
fn open_file_location(file: &File) -> io::Result<PathBuf> {
    use std::ffi::{CStr, OsStr};
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;

    let mut path = [0u8; libc::PATH_MAX as usize];
    // SAFETY: the descriptor is open, and `F_GETPATH` writes at most `PATH_MAX` bytes.
    let result = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, path.as_mut_ptr()) };
    if result == -1 {
        return Err(io::Error::last_os_error());
    }
    let path = CStr::from_bytes_until_nul(&path).map_err(io::Error::other)?;
    Ok(PathBuf::from(OsStr::from_bytes(path.to_bytes())))
}

#[cfg(windows)]
fn open_file_location(file: &File) -> io::Result<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFinalPathNameByHandleW, FILE_NAME_NORMALIZED, VOLUME_NAME_DOS,
    };

    let mut path = vec![0u16; 512];
    loop {
        // SAFETY: the handle is open, and the buffer is as long as the length passed with it.
        let length = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                path.as_mut_ptr(),
                path.len() as u32,
                FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
            )
        } as usize;
        if length == 0 {
            return Err(io::Error::last_os_error());
        }
        // A length that does not fit is the size the buffer needs.
        if length < path.len() {
            return Ok(PathBuf::from(OsString::from_wide(&path[..length])));
        }
        path.resize(length, 0);
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn open_file_location(_file: &File) -> io::Result<PathBuf> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

#[cfg(test)]
mod tests;
