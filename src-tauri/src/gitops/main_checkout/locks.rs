// ABOUTME: The main-checkout lane, the pins behind Emend's Git locks, the checkpoint journal and
// ABOUTME: recovery of an interrupted checkpoint (tech-design §3.2c (1), (4)).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use fs4::FileExt;
use serde::{Deserialize, Serialize};

const LANE_FILE: &str = "emend-checkout.lock";
const JOURNAL_FILE: &str = "emend-checkpoint.json";
const PIN_PREFIXES: [&str; 3] = ["emend-index-", "emend-head-", "emend-ref-"];
const JOURNAL_TEMPORARY_PREFIX: &str = "emend-checkpoint-";
/// The scratch repository that answers what `.emend/.gitignore` alone ignores.
const IGNORE_PROBE_PREFIX: &str = "emend-ignore-";

/// The one branch a checkpoint commits to (TD-8).
pub(super) const BRANCH: &str = "refs/heads/main";

/// The files of one checkout that the checkpoint protocol reads and writes.
pub(super) struct Checkout {
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
}

impl Checkout {
    pub fn index(&self) -> PathBuf {
        self.git_dir.join("index")
    }
    pub fn index_lock(&self) -> PathBuf {
        self.git_dir.join("index.lock")
    }
    pub fn head(&self) -> PathBuf {
        self.git_dir.join("HEAD")
    }
    pub fn head_lock(&self) -> PathBuf {
        self.git_dir.join("HEAD.lock")
    }
    pub fn branch_ref(&self) -> PathBuf {
        self.common_dir.join(BRANCH)
    }
    pub fn branch_lock(&self) -> PathBuf {
        self.common_dir.join(format!("{BRANCH}.lock"))
    }
    pub fn branch_reflog(&self) -> PathBuf {
        self.common_dir.join("logs").join(BRANCH)
    }
    pub fn head_reflog(&self) -> PathBuf {
        self.git_dir.join("logs").join("HEAD")
    }
    pub fn journal(&self) -> PathBuf {
        self.git_dir.join(JOURNAL_FILE)
    }
    pub fn journal_temporary(&self, nonce: &str) -> PathBuf {
        self.git_dir
            .join(format!("{JOURNAL_TEMPORARY_PREFIX}{nonce}.tmp"))
    }
    pub fn index_pin(&self, nonce: &str) -> PathBuf {
        self.git_dir.join(format!("emend-index-{nonce}"))
    }
    pub fn head_pin(&self, nonce: &str) -> PathBuf {
        self.git_dir.join(format!("emend-head-{nonce}"))
    }
    pub fn ref_pin(&self, nonce: &str) -> PathBuf {
        self.git_dir.join(format!("emend-ref-{nonce}"))
    }
    pub fn ignore_probe(&self, nonce: &str) -> PathBuf {
        self.git_dir.join(format!("{IGNORE_PROBE_PREFIX}{nonce}"))
    }

    /// Takes the exclusive OS lock every Emend writer of this checkout shares, waiting for it.
    /// Dropping the returned file releases it, as does the death of its holder.
    pub fn lane(&self) -> io::Result<File> {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.git_dir.join(LANE_FILE))?;
        FileExt::lock(&file)?;
        Ok(file)
    }
}

/// A file's identity on its filesystem, which no other file shares while it exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct FileIdentity {
    volume: u64,
    file: u128,
}

#[cfg(unix)]
pub(super) fn identity(path: &Path) -> io::Result<FileIdentity> {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::symlink_metadata(path)?;
    Ok(FileIdentity {
        volume: metadata.dev(),
        file: u128::from(metadata.ino()),
    })
}

#[cfg(windows)]
pub(super) fn identity(path: &Path) -> io::Result<FileIdentity> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileIdInfo, GetFileInformationByHandleEx, FILE_ID_INFO,
    };

    // `File::open` shares read, write and delete, so this never blocks a Git writer.
    let file = File::open(path)?;
    let mut info: FILE_ID_INFO = unsafe { std::mem::zeroed() };
    let succeeded = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle() as _,
            FileIdInfo,
            (&mut info as *mut FILE_ID_INFO).cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
    };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(FileIdentity {
        volume: info.VolumeSerialNumber,
        file: u128::from_le_bytes(info.FileId.Identifier),
    })
}

/// What one checkpoint recorded so that any later lane holder can finish or discard it.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Journal {
    pub parent: String,
    pub commit: String,
    pub index_digest: Option<String>,
    pub nonce: String,
    pub index_pin: FileIdentity,
    pub head_pin: FileIdentity,
    pub ref_pin: FileIdentity,
    /// The reflogs the checkpoint is about to append to, recorded under the branch ref lock.
    #[serde(default)]
    pub reflogs: Vec<ReflogLength>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct ReflogLength {
    pub log: Reflog,
    /// `None` where the checkpoint creates the file.
    pub length: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reflog {
    Branch,
    Head,
}

impl Reflog {
    pub(super) fn path(self, checkout: &Checkout) -> PathBuf {
        match self {
            Reflog::Branch => checkout.branch_reflog(),
            Reflog::Head => checkout.head_reflog(),
        }
    }
}

pub(super) fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Creates the journal, refusing to replace one that exists. A hard link is the no-replace rename
/// both platforms offer.
pub(super) fn create_journal(checkout: &Checkout, journal: &Journal) -> io::Result<()> {
    let temporary = checkout.journal_temporary(&journal.nonce);
    write_synced(&temporary, &serde_json::to_vec(journal)?)?;
    fs::hard_link(&temporary, checkout.journal())?;
    fs::remove_file(temporary)
}

pub(super) fn replace_journal(checkout: &Checkout, journal: &Journal) -> io::Result<()> {
    let temporary = checkout.journal_temporary(&journal.nonce);
    write_synced(&temporary, &serde_json::to_vec(journal)?)?;
    fs::rename(temporary, checkout.journal())
}

fn read_journal(checkout: &Checkout) -> io::Result<Option<Journal>> {
    match fs::read(checkout.journal()) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether `lock` is Emend's: the same file as the pin the journal names for it. Its bytes are
/// never consulted, so a later Git writer's lock never passes.
fn is_ours(lock: &Path, pin: &Path, recorded: FileIdentity) -> io::Result<bool> {
    let same = |path: &Path| match identity(path) {
        Ok(found) => Ok(found == recorded),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    };
    Ok(same(pin)? && same(lock)?)
}

pub(super) fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Removes this checkpoint's own locks, journal and pins, leaving anyone else's.
pub(super) fn abort(checkout: &Checkout, nonce: &str, journal: Option<&Journal>) -> io::Result<()> {
    if let Some(journal) = journal {
        for (lock, pin, recorded) in [
            (
                checkout.branch_lock(),
                checkout.ref_pin(nonce),
                journal.ref_pin,
            ),
            (
                checkout.head_lock(),
                checkout.head_pin(nonce),
                journal.head_pin,
            ),
            (
                checkout.index_lock(),
                checkout.index_pin(nonce),
                journal.index_pin,
            ),
        ] {
            if is_ours(&lock, &pin, recorded)? {
                fs::remove_file(lock)?;
            }
        }
    }
    remove_if_present(&checkout.journal_temporary(nonce))?;
    // A journal that cannot be read is not this checkpoint's, and stays where it is.
    if matches!(read_journal(checkout), Ok(Some(found)) if found.nonce == nonce) {
        fs::remove_file(checkout.journal())?;
    }
    remove_pins(checkout, nonce)
}

pub(super) fn remove_pins(checkout: &Checkout, nonce: &str) -> io::Result<()> {
    remove_if_present(&checkout.index_pin(nonce))?;
    remove_if_present(&checkout.head_pin(nonce))?;
    remove_if_present(&checkout.ref_pin(nonce))
}

/// Finishes or discards a dead checkpoint of this checkout. The caller holds the lane, which
/// proves that any journal or pin found here has no live owner.
pub(super) fn recover(repo: &git2::Repository, checkout: &Checkout) -> io::Result<()> {
    let Some(journal) = read_journal(checkout)? else {
        return remove_strays(checkout);
    };
    let nonce = journal.nonce.as_str();
    let head_lock_is_ours = is_ours(
        &checkout.head_lock(),
        &checkout.head_pin(nonce),
        journal.head_pin,
    )?;

    if is_ours(
        &checkout.branch_lock(),
        &checkout.ref_pin(nonce),
        journal.ref_pin,
    )? {
        for recorded in &journal.reflogs {
            if recorded.log == Reflog::Head && !head_lock_is_ours {
                continue;
            }
            let path = recorded.log.path(checkout);
            match recorded.length {
                None => remove_if_present(&path)?,
                Some(length) => match OpenOptions::new().write(true).open(path) {
                    Ok(file) => {
                        if file.metadata()?.len() > length {
                            file.set_len(length)?;
                            file.sync_all()?;
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                },
            }
        }
        fs::remove_file(checkout.branch_lock())?;
    }

    let index_lock_is_ours = is_ours(
        &checkout.index_lock(),
        &checkout.index_pin(nonce),
        journal.index_pin,
    )?;
    if index_lock_is_ours {
        let branch = repo
            .refname_to_id(BRANCH)
            .map_err(io::Error::other)?
            .to_string();
        if branch == journal.commit {
            fs::rename(checkout.index_lock(), checkout.index())?;
        } else {
            fs::remove_file(checkout.index_lock())?;
        }
    }

    if head_lock_is_ours {
        fs::remove_file(checkout.head_lock())?;
    }
    remove_if_present(&checkout.journal_temporary(nonce))?;
    fs::remove_file(checkout.journal())?;
    remove_pins(checkout, nonce)
}

/// With no journal there is no Emend lock, so any pin or journal temporary here is litter.
fn remove_strays(checkout: &Checkout) -> io::Result<()> {
    for entry in fs::read_dir(&checkout.git_dir)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let pin = PIN_PREFIXES.iter().any(|prefix| name.starts_with(prefix));
        let temporary = name.starts_with(JOURNAL_TEMPORARY_PREFIX) && name.ends_with(".tmp");
        if pin || temporary {
            remove_if_present(&entry.path())?;
        } else if name.starts_with(IGNORE_PROBE_PREFIX) {
            fs::remove_dir_all(entry.path())?;
        }
    }
    Ok(())
}
