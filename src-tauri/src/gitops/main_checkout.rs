// ABOUTME: Owns every Emend write to the main checkout's index and branch ref: the TD-8 automatic
// ABOUTME: checkpoint commit of documents and sidecars on `main`, never pushed (tech-design §3.2c).

mod attributes;
mod locks;
mod scope;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod write_hold_tests;

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::SystemTime;

use git2::{ErrorCode, Index, IndexEntry, IndexTime, Oid, Repository, Signature, Tree};
use sha2::{Digest, Sha256};

use attributes::Attributes;
#[doc(hidden)]
pub use locks::Reflog;
use locks::{Branch, Checkout, Journal, ReflogLength, BRANCH};
pub(super) use scope::is_portable_sidecar;
#[doc(hidden)]
pub use scope::NameRules;
use scope::Scope;

use crate::store::atomic;
use crate::store::log::{ErrorValue, ProjectEvent, ProjectLog};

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
    /// A file in scope has taken the place of a folder holding something the checkpoint may not
    /// remove, or the reverse.
    PathCollision,
    /// Git holds two spellings of a name that this disk cannot tell apart, so nothing says which one
    /// a file on it is.
    AmbiguousSpelling,
    /// `main` is itself a symbolic ref, which publishing a checkpoint would replace.
    SymbolicBranch,
    LinksUnsupported,
    /// Git's attributes put an external filter, such as git-crypt's, on a file in scope. libgit2
    /// would not run it, so a commit would hold the file's plain text.
    ExternalFilter,
    /// The caller gave up waiting before the checkpoint wrote its journal.
    Abandoned,
}

/// Lets a caller give up on a checkpoint that has not yet written its journal. Once
/// [`abandon`](Self::abandon) returns, the journal either exists, and the checkpoint finishes, or
/// is never written, and the checkpoint moves no ref.
#[derive(Debug, Default)]
pub struct Abandonment(Mutex<bool>);

impl Abandonment {
    pub fn abandon(&self) {
        *self.lock() = true;
    }

    /// Runs `publish` unless the checkpoint is abandoned, holding off [`abandon`](Self::abandon)
    /// until it returns.
    fn unless_abandoned<T>(&self, publish: impl FnOnce() -> T) -> Option<T> {
        let abandoned = self.lock();
        (!*abandoned).then(publish)
    }

    fn lock(&self) -> MutexGuard<'_, bool> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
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

impl CheckpointError {
    /// What the log records of this error.
    pub fn value(&self) -> ErrorValue {
        match self {
            Self::Io(error) => ErrorValue::io(error),
            Self::Git(error) => ErrorValue::git(error),
        }
    }
}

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
    /// The journal is on disk under its temporary name, and does not yet count as written.
    JournalStaged,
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
    /// Overrides the checkout's own rules, so a test can run one platform's rules on another.
    name_rules: Option<NameRules>,
    log: ProjectLog,
}

impl MainCheckout {
    pub fn new(project_root: &Path) -> MainCheckout {
        MainCheckout {
            project_root: project_root.to_path_buf(),
            name_rules: None,
            log: ProjectLog::default(),
        }
    }

    /// Records what a checkpoint could not do in `log`.
    pub fn logging(mut self, log: ProjectLog) -> MainCheckout {
        self.log = log;
        self
    }

    #[doc(hidden)]
    pub fn with_name_rules(project_root: &Path, name_rules: NameRules) -> MainCheckout {
        MainCheckout {
            name_rules: Some(name_rules),
            ..MainCheckout::new(project_root)
        }
    }

    /// Finishes or discards a checkpoint that a dead process left behind.
    pub fn recover(&self) -> Result<(), CheckpointError> {
        let Some(repo) = self.repository()? else {
            return Ok(());
        };
        let checkout = checkout_of(&repo, &self.log);
        let _lane = checkout.lane()?;
        locks::recover(&repo, &checkout)?;
        Ok(())
    }

    /// Commits the project's documents and sidecars onto `main` when they changed. It never
    /// pushes, and never commits or unstages anything the author staged.
    ///
    /// It takes TD-7's write hold under the checkout's lane, so a caller must not already have the
    /// hold.
    pub fn checkpoint(
        &self,
        identity: &CommitIdentity,
        when: git2::Time,
    ) -> Result<Checkpoint, CheckpointError> {
        self.checkpoint_observed(identity, when, &mut |_| ControlFlow::Continue(()))
    }

    /// [`checkpoint`](Self::checkpoint), which `abandonment` can stop short of its journal.
    pub fn checkpoint_abandonable(
        &self,
        identity: &CommitIdentity,
        when: git2::Time,
        abandonment: &Abandonment,
    ) -> Result<Checkpoint, CheckpointError> {
        self.run(identity, when, abandonment, &mut |_| {
            ControlFlow::Continue(())
        })
    }

    /// [`checkpoint_abandonable`](Self::checkpoint_abandonable), reporting each step it reaches.
    #[doc(hidden)]
    pub fn checkpoint_abandonable_observed(
        &self,
        identity: &CommitIdentity,
        when: git2::Time,
        abandonment: &Abandonment,
        observer: &mut dyn FnMut(Step) -> ControlFlow<()>,
    ) -> Result<Checkpoint, CheckpointError> {
        self.run(identity, when, abandonment, observer)
    }

    /// Whether the project lies in a Git repository (D12).
    pub fn is_versioned(&self) -> Result<bool, CheckpointError> {
        match self.repository() {
            Ok(repo) => Ok(repo.is_some()),
            // One libgit2 cannot open is still a repository; the checkpoint defers on it.
            Err(CheckpointError::Git(error)) if error.message().contains("refstorage") => Ok(true),
            Err(error) => Err(error),
        }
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
        self.run(identity, when, &Abandonment::default(), observer)
    }

    fn run(
        &self,
        identity: &CommitIdentity,
        when: git2::Time,
        abandonment: &Abandonment,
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
        let checkout = checkout_of(&repo, &self.log);
        let _lane = checkout.lane()?;
        locks::recover(&repo, &checkout)?;

        let workdir = repo
            .workdir()
            .ok_or_else(|| io::Error::other("a bare repository has no checkout"))?;
        let name_rules = match self.name_rules {
            Some(name_rules) => name_rules,
            None => name_rules_of(&repo)?,
        };
        let mut scope = Scope::new(workdir, &self.project_root, name_rules)?;
        scope.log = self.log.clone();
        let transaction = Transaction {
            scope,
            repo: &repo,
            checkout,
            signature: Signature::new(&identity.name, &identity.email, &when)?,
            nonce: uuid::Uuid::new_v4().simple().to_string(),
            abandonment,
        };
        match transaction.run(&mut observer) {
            Ok(outcome) => Ok(outcome),
            Err(Stop::Defer(deferral)) => Ok(Checkpoint::Deferred(deferral)),
            Err(Stop::Fail(error)) => Err(error),
            Err(Stop::Die) => Err(io::Error::other("checkpoint interrupted").into()),
        }
    }
}

/// The name rules `git init` recorded for this checkout's disk. Git reads the first only on macOS.
fn name_rules_of(repo: &Repository) -> Result<NameRules, git2::Error> {
    let config = repo.config()?;
    let is_set = |key| config.get_bool(key).unwrap_or(false);
    Ok(NameRules {
        composes: cfg!(target_os = "macos") && is_set("core.precomposeunicode"),
        ignores_case: is_set("core.ignorecase"),
    })
}

fn checkout_of(repo: &Repository, log: &ProjectLog) -> Checkout {
    Checkout {
        log: log.clone(),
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
    abandonment: &'repo Abandonment,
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
        let on_disk = read_index(&self.checkout.index())?;
        let digest = on_disk.as_ref().map(|(bytes, _)| sha256(bytes));
        let mut index = self.parse_index(on_disk.as_ref().map(|(bytes, _)| bytes.as_slice()))?;
        if let Some((_, written)) = on_disk {
            distrust_racy_entries(&mut index, written)?;
        }
        let parent_commit = self.repo.find_commit(parent)?;
        let parent_tree = parent_commit.tree()?;
        let parent_files = files_of(&parent_tree)?;
        self.check_staging(&index, &parent_files)?;
        self.check_locks()?;
        if !self.checkout.supports_links(&self.nonce)? {
            return Err(Stop::Defer(Deferral::LinksUnsupported));
        }
        observer.reached(Step::IndexRead)?;

        // Step 3. Its blobs are the checkpoint's first objects, and step 5 needs them flushed too.
        enable_object_fsync()?;
        // A delivery is a document and its change record, so TD-7's write hold spans the listing
        // and every read, and nothing after them (§3.2c (8)).
        let changes = {
            let _hold = atomic::hold_document_writes();
            self.snapshot(&index, &parent_files, observer)?
        };

        // Step 4.
        if changes.is_empty() {
            return Ok(Checkpoint::Unchanged);
        }
        if displaces_another(&index, &changes, self.scope.rules()) {
            return Err(Stop::Defer(Deferral::PathCollision));
        }
        let tree_id = self.write_tree(&parent_tree, &changes)?;
        if tree_id == parent_tree.id() {
            return Ok(Checkpoint::Unchanged);
        }

        // Step 5.
        let message = self.message(&changes);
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
        let journal = match self.prepare(
            &mut index,
            &changes,
            &head,
            digest,
            (parent, commit),
            observer,
        ) {
            Ok(journal) => journal,
            Err(stop) => {
                if !matches!(stop, Stop::Die) {
                    locks::abort(&self.checkout, &self.nonce)?;
                }
                return Err(stop);
            }
        };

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
        match locks::branch(self.repo)? {
            Branch::At(id) => Ok(id),
            Branch::Absent => Err(Stop::Defer(Deferral::UnbornBranch)),
            Branch::Symbolic => Err(Stop::Defer(Deferral::SymbolicBranch)),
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
        let sidecar_rules = self.sidecar_rules(parent)?;
        let staged: Vec<IndexEntry> = index.iter().collect();
        let held = staged
            .iter()
            .filter_map(|entry| std::str::from_utf8(&entry.path).ok())
            .chain(parent.keys().map(String::as_str));
        let files = walk
            .files_as_recorded(held)
            .ok_or(Stop::Defer(Deferral::AmbiguousSpelling))?;

        // Every file is chosen, and its attributes read, before the first blob is written: a
        // filtered file's plain text must not reach the object database.
        let mut chosen = Vec::new();
        for (read, (path, &file)) in files.iter().enumerate() {
            let committed = parent.get(path);
            if skipped(path) {
                continue;
            }
            // Untracked and ignored stays out, as `git add` leaves it. A tracked document is still
            // recorded; a tracked sidecar only if `.emend/.gitignore` allows it.
            if committed.is_none() && self.repo.is_path_ignored(path)? {
                continue;
            }
            if self.leaves_out(path, sidecar_rules.as_ref())? {
                continue;
            }
            chosen.push((read, path, file, committed));
        }
        let workdir = self
            .repo
            .workdir()
            .ok_or_else(|| io::Error::other("a bare repository has no checkout"))?;
        let mut attributes =
            Attributes::load(self.repo, workdir, index, parent, self.scope.rules())?;
        // Those on disk, and those the last commit holds, deleted ones included.
        for &(_, path, ..) in &chosen {
            if attributes.filters(path)? {
                return Err(Stop::Defer(Deferral::ExternalFilter));
            }
        }
        for path in parent.keys().filter(|path| self.scope.contains(path)) {
            if !self.leaves_out(path, sidecar_rules.as_ref())? && attributes.filters(path)? {
                return Err(Stop::Defer(Deferral::ExternalFilter));
            }
        }

        let mut changes = BTreeMap::new();
        for (read, path, file, committed) in chosen {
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
                && !files.contains_key(path)
                && !walk.is_unknown(path)
                && !skipped(path)
            {
                changes.insert(path.clone(), None);
            }
        }
        Ok(changes)
    }

    /// Whether `path` is a sidecar that `.emend/.gitignore` keeps out of the checkpoint.
    fn leaves_out(
        &self,
        path: &str,
        rules: Option<&crate::store::gitignore::IgnoreProbe>,
    ) -> Result<bool, Stop> {
        match (self.scope.sidecar_path(path), rules) {
            (Some(sidecar), Some(rules)) => Ok(rules.ignores(sidecar)?),
            _ => Ok(false),
        }
    }

    /// The `.emend/.gitignore` on disk and the last commit's, or `None` where neither exists. An
    /// edit or a deletion that no commit holds yet must not let a file the committed rules ignore
    /// into this commit (TD-12).
    fn sidecar_rules(
        &self,
        parent: &BTreeMap<String, Blob>,
    ) -> Result<Option<crate::store::gitignore::IgnoreProbe>, Stop> {
        let mut sources = Vec::new();
        for (path, blob) in parent {
            if self.scope.is_emend_gitignore(path) {
                sources.push(self.repo.find_blob(blob.id)?.content().to_vec());
            }
        }
        sources.extend(read_if_present(&self.scope.emend_gitignore())?);
        if sources.is_empty() {
            return Ok(None);
        }
        let directory = self.checkout.ignore_probe(&self.nonce);
        // In the Git directory, so no watcher sees it.
        let log = self.checkout.log.clone();
        let probe = crate::store::gitignore::IgnoreProbe::load(directory, &sources, log)?;
        Ok(Some(probe))
    }

    fn write_tree(
        &self,
        parent: &Tree<'_>,
        changes: &BTreeMap<String, Option<Blob>>,
    ) -> Result<Oid, Stop> {
        let mut index = Index::new()?;
        index.read_tree(parent)?;
        if displaces_another(&index, changes, self.scope.rules()) {
            return Err(Stop::Defer(Deferral::PathCollision));
        }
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
    fn prepare(
        &self,
        index: &mut Index,
        changes: &BTreeMap<String, Option<Blob>>,
        head: &[u8],
        digest: Option<String>,
        (parent, commit): (Oid, Oid),
        observer: &mut Observer<'_>,
    ) -> Result<Journal, Stop> {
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

        let journal = Journal {
            parent: parent.to_string(),
            commit: commit.to_string(),
            index_digest: digest.clone(),
            nonce: self.nonce.clone(),
            index_pin: locks::identity(&index_pin)?,
            head_pin: locks::identity(&head_pin)?,
            ref_pin: locks::identity(&ref_pin)?,
            reflogs: Vec::new(),
        };
        // Written out first: this can stall, and an abandonment meanwhile must still hold.
        locks::stage_journal(checkout, &journal)?;
        observer.reached(Step::JournalStaged)?;
        self.abandonment
            .unless_abandoned(|| locks::publish_journal(checkout, &self.nonce))
            .ok_or(Stop::Defer(Deferral::Abandoned))??;
        observer.reached(Step::JournalWritten)?;

        take_lock(&index_pin, &checkout.index_lock(), &checkout.log)?;
        observer.reached(Step::IndexLocked)?;
        take_lock(&head_pin, &checkout.head_lock(), &checkout.log)?;
        observer.reached(Step::HeadLocked)?;

        let index_now = read_if_present(&checkout.index())?;
        if fs::read(checkout.head())? != head || index_now.as_deref().map(sha256) != digest {
            return Err(Stop::Defer(Deferral::CheckoutChanged));
        }
        observer.reached(Step::Validated)?;

        take_lock(&ref_pin, &checkout.branch_lock(), &checkout.log)?;
        observer.reached(Step::BranchLocked)?;
        if locks::branch(self.repo)? != Branch::At(parent) {
            return Err(Stop::Defer(Deferral::CheckoutChanged));
        }
        observer.reached(Step::BranchChecked)?;
        Ok(journal)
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
fn take_lock(pin: &Path, lock: &Path, log: &ProjectLog) -> Result<(), Stop> {
    match fs::hard_link(pin, lock) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            Err(Stop::Defer(Deferral::Locked))
        }
        Err(error) => {
            log.record(ProjectEvent::CheckpointLinksRefused(ErrorValue::io(&error)));
            Err(Stop::Defer(Deferral::LinksUnsupported))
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

/// The index file's bytes, and the second it was written.
fn read_index(path: &Path) -> io::Result<Option<(Vec<u8>, u64)>> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let written = file
        .metadata()?
        .modified()?
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(Some((bytes, written)))
}

/// Has Git compare the content of each file that was modified no earlier than the second the index
/// was `written` in. Such a file may have been edited again after it was staged with no change to
/// its cached size and time. Git knows this from the index file's own time, which a rewrite moves
/// on, so a rewrite records a size of zero, Git's own mark for an entry it must not trust. libgit2
/// does this only for an index that a repository owns.
fn distrust_racy_entries(index: &mut Index, written: u64) -> Result<(), git2::Error> {
    // The index stores the time as an unsigned 32-bit number.
    let racy: Vec<IndexEntry> = index
        .iter()
        .filter(|entry| u64::from(entry.mtime.seconds() as u32) >= written)
        .collect();
    for mut entry in racy {
        entry.file_size = 0;
        index.add(&entry)?;
    }
    Ok(())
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

/// Whether adding a changed path would push out an entry that `changes` does not delete: a file
/// where the path needs a folder, files under the path itself, or the path in another spelling. libgit2 drops these silently, or
/// under `rules` keeps two entries that cannot both be on this disk.
fn displaces_another(
    index: &Index,
    changes: &BTreeMap<String, Option<Blob>>,
    rules: NameRules,
) -> bool {
    let deleted = |path: &[u8]| {
        std::str::from_utf8(path).is_ok_and(|path| matches!(changes.get(path), Some(None)))
    };
    let kept: BTreeMap<Vec<u8>, Vec<u8>> = index
        .iter()
        .map(|entry| entry.path)
        .filter(|path| !deleted(path))
        .map(|path| match std::str::from_utf8(&path) {
            Ok(name) => (rules.identity(name).into_owned().into_bytes(), path),
            Err(_) => (path.clone(), path),
        })
        .collect();
    let added = changes.iter().filter(|(_, blob)| blob.is_some());
    added.map(|(path, _)| path).any(|added| {
        let path = rules.identity(added);
        let folder = format!("{path}/").into_bytes();
        let inside = kept.range(folder.clone()..).next();
        let respelled = kept.get(path.as_bytes());
        path.match_indices('/')
            .any(|(end, _)| kept.contains_key(&path.as_bytes()[..end]))
            || inside.is_some_and(|(entry, _)| entry.starts_with(&folder))
            || respelled.is_some_and(|entry| entry != added.as_bytes())
    })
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
