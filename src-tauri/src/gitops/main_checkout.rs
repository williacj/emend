// ABOUTME: Owns every Emend write to the main checkout's index and branch ref: the TD-8 automatic
// ABOUTME: checkpoint commit of documents and sidecars on `main`, never pushed (tech-design §3.2c).

mod locks;
mod scope;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use git2::{ErrorCode, Index, IndexEntry, IndexTime, Oid, Repository, Signature, Tree};
use sha2::{Digest, Sha256};

#[doc(hidden)]
pub use locks::Reflog;
use locks::{Checkout, Journal, ReflogLength, BRANCH};
use scope::Scope;

const REGULAR: u32 = 0o100644;
const EXECUTABLE: u32 = 0o100755;
const SKIP_WORKTREE: u16 = 1 << 14;

/// The identity a machine commit carries as both author and committer (D39).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitIdentity {
    pub name: String,
    pub email: String,
}

impl CommitIdentity {
    /// FR-X-13's identity when no GitHub account is connected.
    pub fn without_account() -> CommitIdentity {
        CommitIdentity {
            name: "Emend".into(),
            email: "noreply@emend.invalid".into(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Checkpoint {
    /// D12: the project is not in a Git repository, so nothing was written.
    Unversioned,
    /// Nothing in scope differs from the last commit.
    Unchanged,
    Committed(Oid),
    /// The checkout is not in a state to commit to; the next debounce expiry retries.
    Deferred(Deferral),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deferral {
    DetachedHead,
    NotMain,
    UnbornBranch,
    OperationInProgress,
    UnsupportedRefStorage,
    /// Another writer holds one of Git's locks.
    Locked,
    /// The index holds unmerged entries or in-scope staging Emend did not write.
    Staged,
    /// `HEAD`, the branch or the index changed while the checkpoint was being built.
    CheckoutChanged,
    LinksUnsupported,
}

#[derive(Debug)]
pub enum CheckpointError {
    Io(io::Error),
    Git(git2::Error),
}

impl fmt::Display for CheckpointError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "checkpoint file operation failed: {error}"),
            Self::Git(error) => write!(formatter, "checkpoint Git operation failed: {error}"),
        }
    }
}

impl std::error::Error for CheckpointError {}

impl From<io::Error> for CheckpointError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<git2::Error> for CheckpointError {
    fn from(error: git2::Error) -> Self {
        Self::Git(error)
    }
}

/// The boundaries of §3.2c (2), where a test interleaves another actor or kills the checkpoint.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    HeadRead,
    IndexRead,
    /// Between two files of the snapshot: after the named number have been read.
    Snapshotted(usize),
    CommitWritten,
    PinsWritten,
    JournalWritten,
    IndexLocked,
    HeadLocked,
    Validated,
    BranchLocked,
    BranchChecked,
    ReflogsRecorded,
    ReflogAppended(Reflog),
    BranchMoved,
    IndexPublished,
    HeadUnlocked,
    JournalRemoved,
}

enum Stop {
    Defer(Deferral),
    Fail(CheckpointError),
    /// A test's simulated process death: nothing is cleaned up.
    Die,
}

impl<E: Into<CheckpointError>> From<E> for Stop {
    fn from(error: E) -> Self {
        Stop::Fail(error.into())
    }
}

/// Told of each step the checkpoint reaches.
struct Observer<'a>(&'a mut dyn FnMut(Step) -> ControlFlow<()>);

impl Observer<'_> {
    fn reached(&mut self, step: Step) -> Result<(), Stop> {
        match (self.0)(step) {
            ControlFlow::Continue(()) => Ok(()),
            ControlFlow::Break(()) => Err(Stop::Die),
        }
    }
}

/// One open project's access to the checkout it lies in. The repository is discovered on every
/// operation, so a folder the author versions after opening it is picked up.
pub struct MainCheckout {
    project_root: PathBuf,
}

impl MainCheckout {
    pub fn new(project_root: &Path) -> MainCheckout {
        MainCheckout {
            project_root: project_root.to_path_buf(),
        }
    }

    /// Finishes or discards a checkpoint that a dead process left behind.
    pub fn recover(&self) -> Result<(), CheckpointError> {
        let Some(repo) = self.repository()? else {
            return Ok(());
        };
        let checkout = checkout_of(&repo);
        let _lane = checkout.lane()?;
        locks::recover(&repo, &checkout)?;
        Ok(())
    }

    /// Commits the project's documents and sidecars onto `main` when they changed. It never
    /// pushes, and never commits or unstages anything the author staged.
    pub fn checkpoint(
        &self,
        identity: &CommitIdentity,
        when: git2::Time,
    ) -> Result<Checkpoint, CheckpointError> {
        self.checkpoint_observed(identity, when, &mut |_| ControlFlow::Continue(()))
    }

    fn repository(&self) -> Result<Option<Repository>, CheckpointError> {
        match Repository::discover(&self.project_root) {
            Ok(repo) => Ok(Some(repo)),
            Err(error) if error.code() == ErrorCode::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// [`checkpoint`](Self::checkpoint), calling `observer` at each step. `Break` stands for the
    /// process dying there, so the race tests can leave a real interrupted checkpoint behind.
    #[doc(hidden)]
    pub fn checkpoint_observed(
        &self,
        identity: &CommitIdentity,
        when: git2::Time,
        observer: &mut dyn FnMut(Step) -> ControlFlow<()>,
    ) -> Result<Checkpoint, CheckpointError> {
        let mut observer = Observer(observer);
        let repo = match self.repository() {
            Ok(Some(repo)) => repo,
            Ok(None) => return Ok(Checkpoint::Unversioned),
            // libgit2 refuses to open a repository with a ref backend it does not know.
            Err(CheckpointError::Git(error)) if error.message().contains("refstorage") => {
                return Ok(Checkpoint::Deferred(Deferral::UnsupportedRefStorage))
            }
            Err(error) => return Err(error),
        };
        let checkout = checkout_of(&repo);
        let _lane = checkout.lane()?;
        locks::recover(&repo, &checkout)?;

        let workdir = repo
            .workdir()
            .ok_or_else(|| io::Error::other("a bare repository has no checkout"))?;
        let transaction = Transaction {
            scope: Scope::new(workdir, &self.project_root)?,
            repo: &repo,
            checkout,
            signature: Signature::new(&identity.name, &identity.email, &when)?,
            nonce: uuid::Uuid::new_v4().simple().to_string(),
        };
        match transaction.run(&mut observer) {
            Ok(outcome) => Ok(outcome),
            Err(Stop::Defer(deferral)) => Ok(Checkpoint::Deferred(deferral)),
            Err(Stop::Fail(error)) => Err(error),
            Err(Stop::Die) => Err(io::Error::other("checkpoint interrupted").into()),
        }
    }
}

fn checkout_of(repo: &Repository) -> Checkout {
    Checkout {
        git_dir: repo.path().to_path_buf(),
        common_dir: repo.commondir().to_path_buf(),
    }
}

struct Transaction<'repo> {
    repo: &'repo Repository,
    checkout: Checkout,
    scope: Scope,
    signature: Signature<'static>,
    nonce: String,
}

/// One path's content in a tree or an index.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Blob {
    id: Oid,
    mode: u32,
}

impl Transaction<'_> {
    fn run(&self, observer: &mut Observer<'_>) -> Result<Checkpoint, Stop> {
        // Step 1.
        let head = fs::read(self.checkout.head())?;
        let parent = self.check_head()?;
        observer.reached(Step::HeadRead)?;

        // Step 2.
        let index_bytes = read_if_present(&self.checkout.index())?;
        let digest = index_bytes.as_deref().map(sha256);
        let mut index = self.parse_index(index_bytes.as_deref())?;
        let parent_commit = self.repo.find_commit(parent)?;
        let parent_tree = parent_commit.tree()?;
        let parent_files = files_of(&parent_tree)?;
        self.check_staging(&index, &parent_files)?;
        self.check_locks()?;
        observer.reached(Step::IndexRead)?;

        // Step 3.
        let changes = self.snapshot(&index, &parent_files, observer)?;

        // Step 4.
        if changes.is_empty() {
            return Ok(Checkpoint::Unchanged);
        }
        let tree_id = self.write_tree(&parent_tree, &changes)?;
        if tree_id == parent_tree.id() {
            return Ok(Checkpoint::Unchanged);
        }

        // Step 5.
        let message = self.message(&changes);
        enable_object_fsync()?;
        let commit = self.repo.commit(
            None,
            &self.signature,
            &self.signature,
            &message,
            &self.repo.find_tree(tree_id)?,
            &[&parent_commit],
        )?;
        observer.reached(Step::CommitWritten)?;

        // Steps 6 to 10's condition on the parent. A failure here removes only this
        // checkpoint's own files.
        let mut journal = None;
        if let Err(stop) = self.prepare(
            &mut index,
            &changes,
            &head,
            digest,
            (parent, commit),
            &mut journal,
            observer,
        ) {
            if !matches!(stop, Stop::Die) {
                locks::abort(&self.checkout, &self.nonce, journal.as_ref())?;
            }
            return Err(stop);
        }
        let journal = journal.ok_or_else(|| io::Error::other("the journal was not written"))?;

        // The rest of step 10, and steps 11 and 12. A failure here is handled as a crash.
        if let Err(stop) = self.publish(journal, (parent, commit), &message, observer) {
            if !matches!(stop, Stop::Die) {
                locks::recover(self.repo, &self.checkout)?;
            }
            return Err(stop);
        }
        Ok(Checkpoint::Committed(commit))
    }

    /// Returns the commit `main` names, deferring unless the checkout is ready for a commit on it.
    fn check_head(&self) -> Result<Oid, Stop> {
        let storage = self.repo.config()?.get_string("extensions.refstorage");
        if storage.is_ok_and(|storage| !storage.eq_ignore_ascii_case("files")) {
            return Err(Stop::Defer(Deferral::UnsupportedRefStorage));
        }
        let head = self.repo.find_reference("HEAD")?;
        let Some(branch) = head.symbolic_target() else {
            return Err(Stop::Defer(Deferral::DetachedHead));
        };
        if self.repo.state() != git2::RepositoryState::Clean {
            return Err(Stop::Defer(Deferral::OperationInProgress));
        }
        if branch != BRANCH {
            return Err(Stop::Defer(Deferral::NotMain));
        }
        match self.repo.refname_to_id(BRANCH) {
            Ok(id) => Ok(id),
            Err(error) if error.code() == ErrorCode::NotFound => {
                Err(Stop::Defer(Deferral::UnbornBranch))
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Parses the bytes read once from the index, through a scratch copy that becomes the pin.
    fn parse_index(&self, bytes: Option<&[u8]>) -> Result<Index, Stop> {
        let scratch = self.checkout.index_pin(&self.nonce);
        if let Some(bytes) = bytes {
            fs::write(&scratch, bytes)?;
        }
        let index = Index::open(&scratch);
        locks::remove_if_present(&scratch)?;
        Ok(index?)
    }

    fn check_staging(&self, index: &Index, parent: &BTreeMap<String, Blob>) -> Result<(), Stop> {
        if index.has_conflicts() {
            return Err(Stop::Defer(Deferral::Staged));
        }
        let mut staged = BTreeMap::new();
        for entry in index.iter() {
            if let Ok(path) = std::str::from_utf8(&entry.path) {
                if self.scope.contains(path) {
                    let blob = Blob {
                        id: entry.id,
                        mode: entry.mode,
                    };
                    staged.insert(path.to_string(), blob);
                }
            }
        }
        let committed = parent.iter().filter(|(path, _)| self.scope.contains(path));
        if !committed.eq(staged.iter()) {
            return Err(Stop::Defer(Deferral::Staged));
        }
        Ok(())
    }

    fn check_locks(&self) -> Result<(), Stop> {
        for lock in [
            self.checkout.index_lock(),
            self.checkout.head_lock(),
            self.checkout.branch_lock(),
        ] {
            if lock.symlink_metadata().is_ok() {
                return Err(Stop::Defer(Deferral::Locked));
            }
        }
        Ok(())
    }

    /// Writes a blob for each in-scope file and returns the paths that differ from the parent,
    /// with `None` for a deletion.
    fn snapshot(
        &self,
        index: &Index,
        parent: &BTreeMap<String, Blob>,
        observer: &mut Observer<'_>,
    ) -> Result<BTreeMap<String, Option<Blob>>, Stop> {
        let walk = self.scope.walk()?;
        let trusts_modes = self
            .repo
            .config()?
            .get_bool("core.filemode")
            .unwrap_or(cfg!(unix));
        // A sparse checkout leaves these off disk without their being deleted.
        let skipped = |path: &str| {
            index
                .get_path(Path::new(path), 0)
                .is_some_and(|entry| entry.flags_extended & SKIP_WORKTREE != 0)
        };
        let mut sidecar_rules = None;
        let mut changes = BTreeMap::new();

        for (read, (path, file)) in walk.files.iter().enumerate() {
            let committed = parent.get(path);
            if skipped(path) {
                continue;
            }
            if self.repo.is_path_ignored(path)? {
                // Untracked and ignored stays out, as `git add` leaves it. A tracked document is
                // still recorded; a tracked sidecar only if `.emend/.gitignore` allows it.
                let Some(_) = committed else { continue };
                if let Some(sidecar) = self.scope.sidecar_path(path) {
                    if sidecar_rules.is_none() {
                        sidecar_rules = Some(SidecarRules::load(
                            self.checkout.ignore_probe(&self.nonce),
                            &self.scope.emend_gitignore(),
                        )?);
                    }
                    if let Some(rules) = &sidecar_rules {
                        if rules.ignores(sidecar)? {
                            continue;
                        }
                    }
                }
            }
            let mode = match committed {
                Some(blob) if !trusts_modes => blob.mode,
                _ if trusts_modes && is_executable(file)? => EXECUTABLE,
                _ => REGULAR,
            };
            let blob = Blob {
                id: self.repo.blob_path(file)?,
                mode,
            };
            if committed != Some(&blob) {
                changes.insert(path.clone(), Some(blob));
            }
            observer.reached(Step::Snapshotted(read + 1))?;
        }

        for (path, blob) in parent {
            let is_file = blob.mode == REGULAR || blob.mode == EXECUTABLE;
            if is_file
                && self.scope.contains(path)
                && !walk.files.contains_key(path)
                && !walk.is_unknown(path)
                && !skipped(path)
            {
                changes.insert(path.clone(), None);
            }
        }
        Ok(changes)
    }

    fn write_tree(
        &self,
        parent: &Tree<'_>,
        changes: &BTreeMap<String, Option<Blob>>,
    ) -> Result<Oid, Stop> {
        let mut index = Index::new()?;
        index.read_tree(parent)?;
        apply(&mut index, changes)?;
        Ok(index.write_tree_to(self.repo)?)
    }

    /// `checkpoint: <document>`, naming a document ahead of a sidecar.
    fn message(&self, changes: &BTreeMap<String, Option<Blob>>) -> String {
        let named = changes
            .keys()
            .find(|path| !self.scope.is_sidecar(path))
            .or_else(|| changes.keys().next());
        let name = named
            .and_then(|path| path.rsplit('/').next())
            .unwrap_or_default()
            .replace(['\n', '\r'], " ");
        match changes.len() {
            0 | 1 => format!("checkpoint: {name}"),
            count => format!("checkpoint: {name} and {} more", count - 1),
        }
    }

    /// Steps 6 to 9, and step 10's lock and condition on the parent.
    #[allow(clippy::too_many_arguments)]
    fn prepare(
        &self,
        index: &mut Index,
        changes: &BTreeMap<String, Option<Blob>>,
        head: &[u8],
        digest: Option<String>,
        (parent, commit): (Oid, Oid),
        journal: &mut Option<Journal>,
        observer: &mut Observer<'_>,
    ) -> Result<(), Stop> {
        let checkout = &self.checkout;
        let index_pin = checkout.index_pin(&self.nonce);
        let head_pin = checkout.head_pin(&self.nonce);
        let ref_pin = checkout.ref_pin(&self.nonce);
        apply(index, changes)?;
        index.write()?;
        OpenOptions::new()
            .write(true)
            .open(&index_pin)?
            .sync_all()?;
        locks::write_synced(&head_pin, head)?;
        locks::write_synced(&ref_pin, format!("{commit}\n").as_bytes())?;
        observer.reached(Step::PinsWritten)?;

        let record = journal.insert(Journal {
            parent: parent.to_string(),
            commit: commit.to_string(),
            index_digest: digest.clone(),
            nonce: self.nonce.clone(),
            index_pin: locks::identity(&index_pin)?,
            head_pin: locks::identity(&head_pin)?,
            ref_pin: locks::identity(&ref_pin)?,
            reflogs: Vec::new(),
        });
        locks::create_journal(checkout, record)?;
        observer.reached(Step::JournalWritten)?;

        take_lock(&index_pin, &checkout.index_lock())?;
        observer.reached(Step::IndexLocked)?;
        take_lock(&head_pin, &checkout.head_lock())?;
        observer.reached(Step::HeadLocked)?;

        let index_now = read_if_present(&checkout.index())?;
        if fs::read(checkout.head())? != head || index_now.as_deref().map(sha256) != digest {
            return Err(Stop::Defer(Deferral::CheckoutChanged));
        }
        observer.reached(Step::Validated)?;

        take_lock(&ref_pin, &checkout.branch_lock())?;
        observer.reached(Step::BranchLocked)?;
        if self.repo.refname_to_id(BRANCH)? != parent {
            return Err(Stop::Defer(Deferral::CheckoutChanged));
        }
        observer.reached(Step::BranchChecked)?;
        Ok(())
    }

    /// Step 10's reflogs and ref publication, then the index's publication and the cleanup.
    fn publish(
        &self,
        mut journal: Journal,
        (parent, commit): (Oid, Oid),
        message: &str,
        observer: &mut Observer<'_>,
    ) -> Result<(), Stop> {
        let checkout = &self.checkout;
        let creates_reflogs = match self.repo.config()?.get_string("core.logallrefupdates") {
            Ok(value) => {
                value.eq_ignore_ascii_case("always")
                    || git2::Config::parse_bool(value.as_str()).unwrap_or(false)
            }
            Err(_) => true,
        };
        for log in [Reflog::Branch, Reflog::Head] {
            let length = match fs::metadata(log.path(checkout)) {
                Ok(metadata) => Some(metadata.len()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(error) => return Err(error.into()),
            };
            if length.is_some() || creates_reflogs {
                journal.reflogs.push(ReflogLength { log, length });
            }
        }
        locks::replace_journal(checkout, &journal)?;
        observer.reached(Step::ReflogsRecorded)?;

        let time = self.signature.when();
        let offset = time.offset_minutes().unsigned_abs();
        let entry = format!(
            "{parent} {commit} {} <{}> {} {}{:02}{:02}\t{message}\n",
            self.signature.name().unwrap_or_default(),
            self.signature.email().unwrap_or_default(),
            time.seconds(),
            time.sign(),
            offset / 60,
            offset % 60,
        );
        for recorded in &journal.reflogs {
            let path = recorded.log.path(checkout);
            if let Some(directory) = path.parent() {
                fs::create_dir_all(directory)?;
            }
            let mut file = OpenOptions::new().create(true).append(true).open(path)?;
            file.write_all(entry.as_bytes())?;
            file.sync_all()?;
            observer.reached(Step::ReflogAppended(recorded.log))?;
        }

        fs::rename(checkout.branch_lock(), checkout.branch_ref())?;
        observer.reached(Step::BranchMoved)?;
        fs::rename(checkout.index_lock(), checkout.index())?;
        observer.reached(Step::IndexPublished)?;
        fs::remove_file(checkout.head_lock())?;
        observer.reached(Step::HeadUnlocked)?;
        fs::remove_file(checkout.journal())?;
        observer.reached(Step::JournalRemoved)?;
        locks::remove_pins(checkout, &self.nonce)?;
        Ok(())
    }
}

/// Has libgit2 flush every object it writes from now on, so a commit is durable before a ref
/// names it. The option is process-wide and only ever turned on.
fn enable_object_fsync() -> Result<(), git2::Error> {
    static ENABLED: OnceLock<i32> = OnceLock::new();
    let code = *ENABLED.get_or_init(|| {
        git2::Oid::zero(); // Initializes libgit2 before the raw call.
                           // SAFETY: the option takes one int and only sets a global flag; `OnceLock` runs it once.
        unsafe {
            libgit2_sys::git_libgit2_opts(
                libgit2_sys::GIT_OPT_ENABLE_FSYNC_GITDIR as std::os::raw::c_int,
                1 as std::os::raw::c_int,
            )
        }
    });
    if code < 0 {
        return Err(git2::Error::from_str(
            "libgit2 refused to enable object fsync",
        ));
    }
    Ok(())
}

/// Takes a Git lock as a hard link to its pin, which is Git's own exclusive create.
fn take_lock(pin: &Path, lock: &Path) -> Result<(), Stop> {
    match fs::hard_link(pin, lock) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            Err(Stop::Defer(Deferral::Locked))
        }
        Err(error) => {
            eprintln!("Emend's checkpoint could not link a Git lock: {error}");
            Err(Stop::Defer(Deferral::LinksUnsupported))
        }
    }
}

/// The committed `.emend/.gitignore` alone, asked through a scratch repository so that none of the
/// author's other ignore rules answer for it.
struct SidecarRules {
    directory: PathBuf,
    repo: Repository,
}

impl SidecarRules {
    /// `directory` is in the Git directory, so no watcher sees it.
    fn load(directory: PathBuf, gitignore: &Path) -> Result<SidecarRules, CheckpointError> {
        let repo = Repository::init(&directory)?;
        let rules = SidecarRules { directory, repo };
        let mut config = rules.repo.config()?;
        config.set_str(
            "core.excludesfile",
            &rules.directory.join("no-excludes").to_string_lossy(),
        )?;
        locks::remove_if_present(&rules.repo.path().join("info").join("exclude"))?;
        if let Some(bytes) = read_if_present(gitignore)? {
            fs::write(rules.directory.join(".gitignore"), bytes)?;
        }
        Ok(rules)
    }

    fn ignores(&self, sidecar: &str) -> Result<bool, git2::Error> {
        self.repo.is_path_ignored(sidecar)
    }
}

impl Drop for SidecarRules {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.directory) {
            eprintln!("Emend could not remove its ignore-rule probe: {error}");
        }
    }
}

fn read_if_present(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn files_of(tree: &Tree<'_>) -> Result<BTreeMap<String, Blob>, git2::Error> {
    let mut index = Index::new()?;
    index.read_tree(tree)?;
    Ok(index
        .iter()
        .filter_map(|entry| {
            let blob = Blob {
                id: entry.id,
                mode: entry.mode,
            };
            Some((String::from_utf8(entry.path).ok()?, blob))
        })
        .collect())
}

/// Sets each changed path in `index`, deletions first so a file can give way to a folder.
fn apply(index: &mut Index, changes: &BTreeMap<String, Option<Blob>>) -> Result<(), git2::Error> {
    for (path, _) in changes.iter().filter(|(_, blob)| blob.is_none()) {
        index.remove_path(Path::new(path))?;
    }
    for (path, blob) in changes {
        let Some(blob) = blob else { continue };
        index.add(&IndexEntry {
            ctime: IndexTime::new(0, 0),
            mtime: IndexTime::new(0, 0),
            dev: 0,
            ino: 0,
            mode: blob.mode,
            uid: 0,
            gid: 0,
            file_size: 0,
            id: blob.id,
            flags: 0,
            flags_extended: 0,
            path: path.clone().into_bytes(),
        })?;
    }
    Ok(())
}

#[cfg(unix)]
fn is_executable(path: &Path) -> io::Result<bool> {
    use std::os::unix::fs::PermissionsExt;
    Ok(fs::metadata(path)?.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(_path: &Path) -> io::Result<bool> {
    Ok(false)
}
