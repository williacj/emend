// ABOUTME: Thin IPC command (§3.1) that says where a link written in a document leads: a document in
// ABOUTME: the project, a missing one, something else, or outside it. It opens and creates nothing.

use std::ffi::OsStr;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use super::document::{is_supported_document_path, unsupported_document_message, CommandError};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DocumentLinkTarget {
    /// A document in the project, under the project-relative path a tab is keyed on.
    Document { path: String },
    /// Nothing is there, and it would be in the project.
    Missing { path: String },
    /// Something in the project that Emend does not open (FR-ED-9).
    NotDocument { reason: String },
    /// A file outside the project, or a symbolic link that leads to one.
    Outside,
}

/// How many symbolic links a chain that ends in nothing is followed through.
const LINK_CHAIN_LIMIT: usize = 16;

/// Says where `address`, a file path written in a link, leads. A relative address starts from the
/// folder of `document`, or from the project root where the document has no path.
#[tauri::command]
pub fn resolve_document_link(
    root: String,
    document: Option<String>,
    address: String,
) -> Result<DocumentLinkTarget, CommandError> {
    // A network address is never looked up: merely reading one contacts the host.
    if address.starts_with(r"\\") || address.starts_with("//") {
        return Ok(DocumentLinkTarget::Outside);
    }
    let root = Path::new(&root).canonicalize()?;
    let folder = document
        .as_deref()
        .and_then(|document| Path::new(document).parent())
        .unwrap_or(Path::new(""));
    let target = lexically_joined(&root, &[folder, Path::new(&address)]);

    let real = match target.canonicalize() {
        Ok(real) => Some(real),
        Err(_) if leads_outside(&root, &target) => return Ok(DocumentLinkTarget::Outside),
        Err(error) if names_nothing(&target, &error) => None,
        Err(error) => return Err(error.into()),
    };
    if real.as_ref().is_some_and(|real| !real.starts_with(&root)) {
        return Ok(DocumentLinkTarget::Outside);
    }
    // The path as the link spells it, or where it really is when the link named the project by
    // another spelling of its root.
    let relative = match target.strip_prefix(&root) {
        Ok(relative) => on_disk_spelling(&root, relative),
        Err(_) => match real.as_ref().and_then(|real| real.strip_prefix(&root).ok()) {
            Some(relative) => relative.to_path_buf(),
            None => return Ok(DocumentLinkTarget::Outside),
        },
    };
    let path = relative.to_string_lossy().replace('\\', "/");

    Ok(match real {
        None => DocumentLinkTarget::Missing { path },
        Some(real) if real.is_dir() => DocumentLinkTarget::NotDocument {
            reason: format!("{path} is a folder, not a document."),
        },
        Some(real)
            if is_supported_document_path(&real) && is_supported_document_path(&relative) =>
        {
            DocumentLinkTarget::Document { path }
        }
        Some(_) => DocumentLinkTarget::NotDocument {
            reason: unsupported_document_message(&relative),
        },
    })
}

/// `parts` applied to `base` one after another as a URL is resolved: `..` removes the segment
/// before it, whatever that segment is on disk.
fn lexically_joined(base: &Path, parts: &[&Path]) -> PathBuf {
    let mut joined = base.to_path_buf();
    for component in parts.iter().flat_map(|part| part.components()) {
        match component {
            Component::Prefix(prefix) => joined = PathBuf::from(prefix.as_os_str()),
            Component::RootDir => joined.push(component),
            Component::CurDir => {}
            Component::ParentDir => {
                joined.pop();
            }
            Component::Normal(name) => joined.push(name),
        }
    }
    joined
}

/// Whether `target`, which does not resolve to a file, would lie outside `root`: its deepest folder
/// is outside, or a symbolic link on the way points outside.
fn leads_outside(root: &Path, target: &Path) -> bool {
    let mut target = target.to_path_buf();
    for _ in 0..LINK_CHAIN_LIMIT {
        let Some((existing, real)) = target
            .ancestors()
            .find_map(|ancestor| Some((ancestor, ancestor.canonicalize().ok()?)))
        else {
            return true;
        };
        if !real.starts_with(root) {
            return true;
        }
        let Ok(rest) = target.strip_prefix(existing) else {
            return true;
        };
        let mut rest = rest.components();
        let Some(first) = rest.next() else {
            return false;
        };
        let Ok(points_at) = std::fs::read_link(real.join(first)) else {
            return false;
        };
        target = lexically_joined(&real, &[&points_at, rest.as_path()]);
    }
    true
}

/// Whether the failure to resolve `target` means that no file is there.
fn names_nothing(target: &Path, error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory | io::ErrorKind::InvalidFilename
    ) || !target.try_exists().unwrap_or(true)
}

/// `relative` with each name spelled as the filesystem holds it, so that a case-only difference
/// opens no second tab. A symbolic link keeps its own name.
fn on_disk_spelling(root: &Path, relative: &Path) -> PathBuf {
    let mut written = root.to_path_buf();
    let mut spelled = PathBuf::new();
    for component in relative.components() {
        written.push(component);
        let held = match std::fs::symlink_metadata(&written) {
            Ok(metadata) if !metadata.is_symlink() => written.canonicalize().ok(),
            _ => None,
        };
        let name: &OsStr = held
            .as_deref()
            .and_then(Path::file_name)
            .unwrap_or(component.as_os_str());
        spelled.push(name);
    }
    spelled
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn project() -> TempDir {
        let root = TempDir::new().unwrap();
        fs::create_dir(root.path().join("notes")).unwrap();
        fs::write(root.path().join("guide.md"), "g").unwrap();
        fs::write(root.path().join("notes/outline.md"), "o").unwrap();
        fs::write(root.path().join("notes/chart.png"), "p").unwrap();
        root
    }

    fn resolve(root: &TempDir, document: Option<&str>, address: &str) -> DocumentLinkTarget {
        resolve_document_link(
            root.path().to_string_lossy().into_owned(),
            document.map(str::to_string),
            address.to_string(),
        )
        .unwrap()
    }

    fn document(path: &str) -> DocumentLinkTarget {
        DocumentLinkTarget::Document { path: path.into() }
    }

    fn missing(path: &str) -> DocumentLinkTarget {
        DocumentLinkTarget::Missing { path: path.into() }
    }

    #[test]
    fn document_link_starts_a_relative_address_from_the_documents_folder() {
        let root = project();
        let from = Some("notes/outline.md");
        for address in ["outline.md", "./outline.md"] {
            assert_eq!(resolve(&root, from, address), document("notes/outline.md"));
        }
        assert_eq!(resolve(&root, from, "../guide.md"), document("guide.md"));
        assert_eq!(
            resolve(&root, Some("guide.md"), "notes/outline.md"),
            document("notes/outline.md")
        );
        assert_eq!(resolve(&root, from, "guide.md"), missing("notes/guide.md"));
    }

    #[test]
    fn document_link_starts_an_untitled_documents_address_from_the_project_root() {
        let root = project();
        assert_eq!(resolve(&root, None, "guide.md"), document("guide.md"));
        assert_eq!(resolve(&root, None, "outline.md"), missing("outline.md"));
    }

    #[test]
    fn document_link_reports_a_missing_document_and_creates_nothing() {
        let root = project();
        for address in ["gone/new.md", "guide.md/inside.md"] {
            assert_eq!(resolve(&root, None, address), missing(address));
        }
        assert!(!root.path().join("gone").exists());
    }

    #[test]
    fn document_link_refuses_what_is_in_the_project_but_is_no_document() {
        let root = project();
        for address in ["notes/chart.png", "notes"] {
            let DocumentLinkTarget::NotDocument { reason } = resolve(&root, None, address) else {
                panic!("{address} was not refused");
            };
            assert!(reason.contains(address), "{reason}");
        }
    }

    #[test]
    fn document_link_judges_an_address_that_leaves_the_project_as_outside() {
        let root = project();
        let elsewhere = TempDir::new().unwrap();
        fs::write(elsewhere.path().join("secret.md"), "s").unwrap();
        let absolute = elsewhere.path().join("secret.md");
        for address in [
            "../secret.md",
            "../../no-such-file.md",
            absolute.to_str().unwrap(),
            r"\\host\share\a.md",
            "//host/share/a.md",
        ] {
            assert_eq!(
                resolve(&root, None, address),
                DocumentLinkTarget::Outside,
                "{address}"
            );
        }
    }

    #[test]
    fn document_link_accepts_an_absolute_address_of_a_project_document() {
        let root = project();
        let absolute = root.path().canonicalize().unwrap().join("guide.md");
        assert_eq!(
            resolve(&root, None, absolute.to_str().unwrap()),
            document("guide.md")
        );
    }

    #[cfg(unix)]
    #[test]
    fn document_link_refuses_a_symbolic_link_that_leads_outside_as_outside() {
        use std::os::unix::fs::symlink;
        let root = project();
        let elsewhere = TempDir::new().unwrap();
        fs::write(elsewhere.path().join("secret.md"), "s").unwrap();
        let outside = elsewhere.path();
        symlink(outside.join("secret.md"), root.path().join("file.md")).unwrap();
        symlink(outside, root.path().join("folder")).unwrap();
        symlink(outside.join("gone.md"), root.path().join("dangling.md")).unwrap();
        symlink("dangling.md", root.path().join("chain.md")).unwrap();
        for address in [
            "file.md",
            "folder/secret.md",
            "folder/gone.md",
            "dangling.md",
            "chain.md",
        ] {
            assert_eq!(
                resolve(&root, None, address),
                DocumentLinkTarget::Outside,
                "{address}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn document_link_keeps_the_spelling_of_a_symbolic_link_that_stays_inside() {
        use std::os::unix::fs::symlink;
        let root = project();
        symlink("notes", root.path().join("alias")).unwrap();
        symlink("nowhere.md", root.path().join("broken.md")).unwrap();
        assert_eq!(
            resolve(&root, None, "alias/outline.md"),
            document("alias/outline.md")
        );
        assert_eq!(resolve(&root, None, "broken.md"), missing("broken.md"));
    }
}
