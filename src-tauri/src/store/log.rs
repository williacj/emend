// ABOUTME: Emend's log files (TD-34, tech-design §3.6b): the closed set of events, the record format,
// ABOUTME: the one writer thread, rotation and the limit on kept files.

//! No record has a field that can hold free text. Every value is a constant or a name from a fixed
//! list, a number, a boolean, a time, the project key, or a UUID Emend made, and the types here
//! accept nothing else. So nothing is redacted: there is nothing to redact (FR-X-2).
//!
//! A caller raises an event on an [`AppLog`] or a [`ProjectLog`] and never waits. A handle made by
//! `default()` logs nothing, which is what a caller with no log folder gets.

use std::collections::{HashMap, VecDeque};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;
use serde_json::{json, Value};
use uuid::Uuid;

use super::project_identity;

/// The folder under app-local data, and the log of every event that is not about an open project.
const LOGS: &str = "logs";
const APP_LOG: &str = "app";
const CURRENT: &str = "emend.jsonl";
const LOCK: &str = "lock";
/// A log file never passes this size.
pub const SIZE_LIMIT: u64 = 1_048_576;
/// Rotated files kept in each log.
pub const KEPT_FILES: u32 = 4;
const QUEUE_LIMIT: usize = 1024;
const LOCK_WAIT: Duration = Duration::from_secs(1);
/// How long an exit or a panic waits for the queue to empty.
pub const EXIT_WAIT: Duration = Duration::from_secs(1);
const WRITER_THREAD: &str = "emend-log";

/// What the operating system or libgit2 said went wrong, without its message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ErrorValue {
    pub kind: &'static str,
    pub code: Option<i32>,
}

impl ErrorValue {
    /// An error Emend cannot classify.
    pub const OTHER: ErrorValue = ErrorValue {
        kind: "other",
        code: None,
    };

    pub fn io(error: &io::Error) -> ErrorValue {
        use io::ErrorKind as Kind;
        let kind = match error.kind() {
            Kind::NotFound => "not_found",
            Kind::PermissionDenied => "permission_denied",
            Kind::AlreadyExists => "already_exists",
            Kind::NotADirectory => "not_a_directory",
            Kind::IsADirectory => "is_a_directory",
            Kind::DirectoryNotEmpty => "directory_not_empty",
            Kind::ReadOnlyFilesystem => "read_only_filesystem",
            Kind::StorageFull => "storage_full",
            Kind::ResourceBusy => "resource_busy",
            Kind::WouldBlock => "would_block",
            Kind::InvalidInput => "invalid_input",
            Kind::InvalidData => "invalid_data",
            Kind::TimedOut => "timed_out",
            Kind::Interrupted => "interrupted",
            Kind::Unsupported => "unsupported",
            Kind::BrokenPipe => "broken_pipe",
            Kind::UnexpectedEof => "unexpected_eof",
            Kind::ArgumentListTooLong => "argument_list_too_long",
            _ => "other",
        };
        ErrorValue {
            kind,
            code: error.raw_os_error(),
        }
    }

    pub fn git(error: &git2::Error) -> ErrorValue {
        use git2::ErrorCode as Code;
        let kind = match error.code() {
            Code::NotFound => "not_found",
            Code::Exists => "already_exists",
            Code::Locked => "locked",
            Code::Auth => "permission_denied",
            Code::Invalid | Code::InvalidSpec => "invalid_input",
            Code::Owner => "not_owner",
            _ => "other",
        };
        ErrorValue {
            kind,
            code: Some(error.raw_code()),
        }
    }

    pub fn notify(error: &notify::Error) -> ErrorValue {
        match &error.kind {
            notify::ErrorKind::Io(io) => ErrorValue::io(io),
            notify::ErrorKind::PathNotFound => ErrorValue {
                kind: "not_found",
                code: None,
            },
            notify::ErrorKind::MaxFilesWatch => ErrorValue {
                kind: "watch_limit",
                code: None,
            },
            _ => ErrorValue::OTHER,
        }
    }
}

/// A run ID Emend made, `run-<uuid>`. Any other text is not one and is logged as `null`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoggedRun(Uuid);

impl LoggedRun {
    pub fn of(run_id: &str) -> Option<LoggedRun> {
        Uuid::parse_str(run_id.strip_prefix("run-")?)
            .ok()
            .map(LoggedRun)
    }
}

impl Serialize for LoggedRun {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!("run-{}", self.0))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Claude,
}

/// The run queue's terminal phases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunOutcome {
    Completed,
    Recovered,
    Stopped,
    Failed,
}

/// Emend's own classification of a failed run, chosen by the code that writes its card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureCause {
    NotInstalled,
    ProjectFolderMissing,
    SpawnFailed,
    SignIn,
    Limit,
    Timeout,
    Connection,
    ProviderError,
    StreamFailed,
    ExitedWithError,
    DidNotClose,
    ExitUnknown,
    NoResult,
    ProjectAccess,
    CommentRecords,
    SessionRecord,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FailedRun {
    pub cause: FailureCause,
    pub error: Option<ErrorValue>,
    pub exit_code: Option<i32>,
    /// Whether the provider wrote any error output. The output itself is never logged.
    pub provider_output: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RunEnd {
    pub outcome: RunOutcome,
    pub delivered: bool,
    pub duration_ms: u64,
    pub failure: Option<FailedRun>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenRoute {
    Direct,
    Routed,
    InApp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenStage {
    Resolve,
    Open,
}

/// An event that goes to `logs/app/`.
#[derive(Debug, Clone, Copy)]
pub enum AppEvent {
    Started,
    Ended,
    /// The file and line in Emend's own source, from [`own_source`].
    Panicked(Option<SourceLine>),
    SettingsWatchFailed(ErrorValue),
    SettingsLoadFailed(ErrorValue),
    SettingsReloadFailed(ErrorValue),
    StartupArgumentsInvalid(&'static str),
    ProjectOpenFailed {
        route: OpenRoute,
        stage: OpenStage,
        error: ErrorValue,
    },
    WindowCloseFailed(ErrorValue),
    ExternalLinkOpenFailed(ErrorValue),
    RecentListReadFailed(ErrorValue),
    RecentListWriteFailed(ErrorValue),
    /// TD-28's record, with its own closed set of fields.
    RenderFailed {
        kind: &'static str,
        event_id: u64,
        phase: &'static str,
    },
}

/// An event that goes to the open project's log.
#[derive(Debug, Clone, Copy)]
pub enum ProjectEvent {
    Opened,
    Closed,
    RunQueued(Option<LoggedRun>),
    RunStarted {
        run: Option<LoggedRun>,
        provider: Provider,
        resumed: bool,
    },
    RunCancelled(Option<LoggedRun>),
    RunEnded(Option<LoggedRun>, RunEnd),
    ActivationListenerFailed(ErrorValue),
    PermissionNotificationFailed(ErrorValue),
    ProviderSessionIdIgnored,
    DeliveryLinkFailed {
        run: Option<LoggedRun>,
        error: ErrorValue,
    },
    WatchdogNotificationFailed(ErrorValue),
    WatchdogInspectionFailed {
        document: Option<Uuid>,
        error: ErrorValue,
    },
    ProjectFilesRefreshStopped,
    SidecarWatchFailed(ErrorValue),
    CheckpointRecoveryFailed(ErrorValue),
    CheckpointLinksRefused(ErrorValue),
    CheckpointFolderSkipped(ErrorValue),
    /// An automatic checkpoint, or the ignore-rule restore before it, ended in an error.
    CheckpointFailed(ErrorValue),
    IgnoreProbeRemovalFailed(ErrorValue),
    ChangeRecordsReadFailed(ErrorValue),
    ChangeRecordsWriteFailed(ErrorValue),
    /// One version 1 file that could not be imported.
    V1ImportFileFailed,
    V1ImportFailed(ErrorValue),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Level {
    Info,
    Warning,
    Error,
}

/// A line of a source file of Emend's own. The only text in it is a file name the compiler put in
/// this binary.
#[derive(Debug, Clone, Copy)]
pub struct SourceLine {
    file: [u8; 128],
    len: usize,
    line: u32,
}

/// The source line `file` names when it is one of Emend's own. The compiler names the workspace's
/// files relative to the workspace, and every other crate's by an absolute path.
pub fn own_source(file: &str, line: u32) -> Option<SourceLine> {
    let normalized = file.replace('\\', "/");
    let ours = normalized.starts_with("src/") || normalized.starts_with("crates/");
    if !ours || normalized.len() > 128 {
        return None;
    }
    let mut bytes = [0; 128];
    bytes[..normalized.len()].copy_from_slice(normalized.as_bytes());
    Some(SourceLine {
        file: bytes,
        len: normalized.len(),
        line,
    })
}

impl AppEvent {
    fn parts(&self) -> (&'static str, Level, Value) {
        use Level::{Error, Info, Warning};
        match *self {
            AppEvent::Started => (
                "app.started",
                Info,
                json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "os": std::env::consts::OS,
                    "arch": std::env::consts::ARCH,
                }),
            ),
            AppEvent::Ended => ("app.ended", Info, json!({})),
            AppEvent::Panicked(at) => {
                let location = at.map(|at| {
                    json!({
                        "file": String::from_utf8_lossy(&at.file[..at.len]),
                        "line": at.line,
                    })
                });
                ("app.panicked", Error, json!({ "location": location }))
            }
            AppEvent::SettingsWatchFailed(error) => {
                ("settings.watch_failed", Warning, of_error(error))
            }
            AppEvent::SettingsLoadFailed(error) => {
                ("settings.load_failed", Warning, of_error(error))
            }
            AppEvent::SettingsReloadFailed(error) => {
                ("settings.reload_failed", Warning, of_error(error))
            }
            AppEvent::StartupArgumentsInvalid(reason) => (
                "startup.arguments_invalid",
                Warning,
                json!({ "reason": reason }),
            ),
            AppEvent::ProjectOpenFailed {
                route,
                stage,
                error,
            } => (
                "project.open_failed",
                Error,
                json!({ "route": route, "stage": stage, "error": error }),
            ),
            AppEvent::WindowCloseFailed(error) => ("window.close_failed", Error, of_error(error)),
            AppEvent::ExternalLinkOpenFailed(error) => {
                ("external_link.open_failed", Warning, of_error(error))
            }
            AppEvent::RecentListReadFailed(error) => {
                ("recent_list.read_failed", Warning, of_error(error))
            }
            AppEvent::RecentListWriteFailed(error) => {
                ("recent_list.write_failed", Warning, of_error(error))
            }
            AppEvent::RenderFailed {
                kind,
                event_id,
                phase,
            } => (
                "render.failed",
                Error,
                json!({ "kind": kind, "event_id": event_id, "phase": phase }),
            ),
        }
    }
}

impl ProjectEvent {
    fn parts(&self) -> (&'static str, Level, Value) {
        use Level::{Error, Info, Warning};
        match *self {
            ProjectEvent::Opened => ("project.opened", Info, json!({})),
            ProjectEvent::Closed => ("project.closed", Info, json!({})),
            ProjectEvent::RunQueued(run) => ("run.queued", Info, json!({ "run_id": run })),
            ProjectEvent::RunStarted {
                run,
                provider,
                resumed,
            } => (
                "run.started",
                Info,
                json!({ "run_id": run, "provider": provider, "resumed": resumed }),
            ),
            ProjectEvent::RunCancelled(run) => ("run.cancelled", Info, json!({ "run_id": run })),
            ProjectEvent::RunEnded(run, end) => (
                "run.ended",
                if end.outcome == RunOutcome::Failed {
                    Error
                } else {
                    Info
                },
                json!({
                    "run_id": run,
                    "outcome": end.outcome,
                    "delivered": end.delivered,
                    "duration_ms": end.duration_ms,
                    "failure": end.failure,
                }),
            ),
            ProjectEvent::ActivationListenerFailed(error) => {
                ("activation.listener_failed", Warning, of_error(error))
            }
            ProjectEvent::PermissionNotificationFailed(error) => {
                ("permission.notification_failed", Warning, of_error(error))
            }
            ProjectEvent::ProviderSessionIdIgnored => {
                ("provider_session.id_ignored", Warning, json!({}))
            }
            ProjectEvent::DeliveryLinkFailed { run, error } => (
                "delivery.link_failed",
                Error,
                json!({ "run_id": run, "error": error }),
            ),
            ProjectEvent::WatchdogNotificationFailed(error) => {
                ("watchdog.notification_failed", Warning, of_error(error))
            }
            ProjectEvent::WatchdogInspectionFailed { document, error } => (
                "watchdog.inspection_failed",
                Error,
                json!({ "document": document, "error": error }),
            ),
            ProjectEvent::ProjectFilesRefreshStopped => {
                ("project_files.refresh_stopped", Error, json!({}))
            }
            ProjectEvent::SidecarWatchFailed(error) => {
                ("sidecar.watch_failed", Warning, of_error(error))
            }
            ProjectEvent::CheckpointRecoveryFailed(error) => {
                ("checkpoint.recovery_failed", Error, of_error(error))
            }
            ProjectEvent::CheckpointLinksRefused(error) => {
                ("checkpoint.links_refused", Warning, of_error(error))
            }
            ProjectEvent::CheckpointFolderSkipped(error) => {
                ("checkpoint.folder_skipped", Warning, of_error(error))
            }
            ProjectEvent::CheckpointFailed(error) => ("checkpoint.failed", Error, of_error(error)),
            ProjectEvent::IgnoreProbeRemovalFailed(error) => {
                ("ignore_probe.removal_failed", Warning, of_error(error))
            }
            ProjectEvent::ChangeRecordsReadFailed(error) => {
                ("change_records.read_failed", Warning, of_error(error))
            }
            ProjectEvent::ChangeRecordsWriteFailed(error) => {
                ("change_records.write_failed", Warning, of_error(error))
            }
            ProjectEvent::V1ImportFileFailed => ("v1_import.file_failed", Warning, json!({})),
            ProjectEvent::V1ImportFailed(error) => ("v1_import.failed", Error, of_error(error)),
        }
    }
}

fn of_error(error: ErrorValue) -> Value {
    json!({ "error": error })
}

#[derive(Serialize)]
struct Record<'a> {
    schema_version: u32,
    timestamp: String,
    process: Uuid,
    sequence: u64,
    level: Level,
    project: Option<&'a str>,
    event: &'static str,
    fields: Value,
}

/// What a test replaces: the clock, the size limit and where a write failure is reported.
pub struct LogOptions {
    pub clock: Arc<dyn Fn() -> SystemTime + Send + Sync>,
    pub size_limit: u64,
    pub report: Arc<dyn Fn(ErrorValue) + Send + Sync>,
}

impl Default for LogOptions {
    fn default() -> LogOptions {
        LogOptions {
            clock: Arc::new(SystemTime::now),
            size_limit: SIZE_LIMIT,
            // The one line a log that cannot be written adds to the error output. No path.
            report: Arc::new(|error| {
                eprintln!(
                    "Emend could not write its log: {} {:?}",
                    error.kind, error.code
                );
            }),
        }
    }
}

struct Pending {
    folder: PathBuf,
    line: String,
}

#[derive(Default)]
struct State {
    queue: VecDeque<Pending>,
    /// Events raised so far, for each log.
    sequences: HashMap<PathBuf, u64>,
    writing: bool,
    closed: bool,
}

struct Shared {
    app_local_data_dir: PathBuf,
    process: Uuid,
    options: LogOptions,
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn raise(
        &self,
        folder: &Path,
        project: Option<&str>,
        (event, level, fields): (&'static str, Level, Value),
    ) {
        let timestamp = DateTime::<Utc>::from((self.options.clock)())
            .to_rfc3339_opts(SecondsFormat::Millis, true);
        let mut state = self.state();
        let sequence = state.sequences.entry(folder.to_path_buf()).or_insert(0);
        *sequence += 1;
        let record = Record {
            schema_version: 1,
            timestamp,
            process: self.process,
            sequence: *sequence,
            level,
            project,
            event,
            fields,
        };
        // A dropped event leaves a gap in `sequence`.
        if state.queue.len() >= QUEUE_LIMIT {
            return;
        }
        let Ok(line) = serde_json::to_string(&record) else {
            return;
        };
        state.queue.push_back(Pending {
            folder: folder.to_path_buf(),
            line,
        });
        self.changed.notify_all();
    }

    fn write_until_closed(&self) {
        let mut failing = false;
        loop {
            let next = {
                let mut state = self.state();
                loop {
                    if let Some(next) = state.queue.pop_front() {
                        state.writing = true;
                        break next;
                    }
                    if state.closed {
                        return;
                    }
                    state = self
                        .changed
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            };
            match append(&next.folder, &next.line, self.options.size_limit) {
                Ok(()) => failing = false,
                Err(error) => {
                    if !failing {
                        (self.options.report)(ErrorValue::io(&error));
                    }
                    failing = true;
                }
            }
            self.state().writing = false;
            self.changed.notify_all();
        }
    }
}

/// Ends the writer thread once the last handle is gone.
struct Handle(Arc<Shared>);

impl Drop for Handle {
    fn drop(&mut self) {
        self.0.state().closed = true;
        self.0.changed.notify_all();
    }
}

/// The app's handle on the logger, for every event that is not about an open project.
#[derive(Clone, Default)]
pub struct AppLog(Option<Arc<Handle>>);

impl AppLog {
    /// Starts the logger that keeps its logs under `app_local_data_dir`.
    pub fn open(app_local_data_dir: &Path) -> AppLog {
        AppLog::open_with(app_local_data_dir, LogOptions::default())
    }

    pub fn open_with(app_local_data_dir: &Path, options: LogOptions) -> AppLog {
        let shared = Arc::new(Shared {
            app_local_data_dir: app_local_data_dir.to_path_buf(),
            process: Uuid::new_v4(),
            options,
            state: Mutex::default(),
            changed: Condvar::new(),
        });
        let writer = Arc::clone(&shared);
        let started = std::thread::Builder::new()
            .name(WRITER_THREAD.to_string())
            .spawn(move || writer.write_until_closed());
        match started {
            Ok(_) => AppLog(Some(Arc::new(Handle(shared)))),
            Err(error) => {
                (shared.options.report)(ErrorValue::io(&error));
                AppLog::default()
            }
        }
    }

    /// The UUID every record of this process carries, which TD-20 also identifies it by.
    pub fn process_id(&self) -> Option<String> {
        self.0.as_ref().map(|handle| handle.0.process.to_string())
    }

    pub fn record(&self, event: AppEvent) {
        if let Some(handle) = &self.0 {
            let folder = handle.0.app_local_data_dir.join(LOGS).join(APP_LOG);
            handle.0.raise(&folder, None, event.parts());
        }
    }

    /// The handle for the log of the project at `root`.
    pub fn project(&self, root: &Path) -> ProjectLog {
        ProjectLog(self.0.as_ref().map(|handle| {
            let folder = project_identity::project_dir(&handle.0.app_local_data_dir, LOGS, root);
            (Arc::clone(handle), folder)
        }))
    }

    /// Waits at most `timeout` for every record raised so far to be written.
    pub fn flush(&self, timeout: Duration) {
        let Some(handle) = &self.0 else { return };
        let deadline = Instant::now() + timeout;
        let shared = &handle.0;
        let mut state = shared.state();
        while state.writing || !state.queue.is_empty() {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return;
            };
            state = shared
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Records a panic on any thread but the writer's, after the hook already installed.
    pub fn record_panics(&self) {
        let log = self.clone();
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            previous(info);
            if std::thread::current().name() != Some(WRITER_THREAD) {
                let at = info
                    .location()
                    .and_then(|at| own_source(at.file(), at.line()));
                log.record(AppEvent::Panicked(at));
                log.flush(EXIT_WAIT);
            }
        }));
    }
}

/// The handle on one project's log.
#[derive(Clone, Default)]
pub struct ProjectLog(Option<(Arc<Handle>, PathBuf)>);

impl ProjectLog {
    pub fn record(&self, event: ProjectEvent) {
        if let Some((handle, folder)) = &self.0 {
            let key = folder.file_name().and_then(|name| name.to_str());
            handle.0.raise(folder, key, event.parts());
        }
    }
}

/// The one folder that holds every log, under `app_local_data_dir`.
pub fn log_folder(app_local_data_dir: &Path) -> PathBuf {
    app_local_data_dir.join(LOGS)
}

/// Whether any log in `logs` has a current or a rotated file. A folder that could not be looked
/// in is an error only where no other folder holds one.
pub fn holds_log_files(logs: &Path) -> io::Result<bool> {
    let entries = match fs::read_dir(logs) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let mut unreadable = None;
    for entry in entries {
        match entry.and_then(|entry| folder_holds_log_file(&entry)) {
            Ok(true) => return Ok(true),
            Ok(false) => {}
            Err(error) => unreadable = Some(error),
        }
    }
    unreadable.map_or(Ok(false), Err)
}

fn folder_holds_log_file(folder: &fs::DirEntry) -> io::Result<bool> {
    if !folder.file_type()?.is_dir() {
        return Ok(false);
    }
    for entry in fs::read_dir(folder.path())? {
        let entry = entry?;
        let name = entry.file_name();
        let named_as_one =
            name == CURRENT || (1..=KEPT_FILES).any(|number| name == rotated_name(number).as_str());
        if named_as_one && entry.file_type()?.is_file() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The name of a log's rotated file `number`, from 1, the newest.
fn rotated_name(number: u32) -> String {
    format!("emend.{number}.jsonl")
}

/// Appends one record to the log in `folder`, rotating first if it would pass `limit`.
fn append(folder: &Path, line: &str, limit: u64) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    // Held until it drops, so two processes never mix lines or rotate at once.
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(folder.join(LOCK))?;
    lock_within(&lock, LOCK_WAIT)?;

    let current = folder.join(CURRENT);
    let (size, torn) = inspect(&current)?;
    // A crash can leave a line without its newline.
    let mut bytes = if torn { "\n" } else { "" }.to_string();
    bytes.push_str(line);
    bytes.push('\n');
    if size > 0 && size + bytes.len() as u64 > limit {
        rotate(folder)?;
        bytes = format!("{line}\n");
    }
    if bytes.len() as u64 > limit {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(&current)?
        .write_all(bytes.as_bytes())
}

fn lock_within(file: &File, wait: Duration) -> io::Result<()> {
    let deadline = Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(TryLockError::Error(error)) => return Err(error),
            Err(TryLockError::WouldBlock) if Instant::now() >= deadline => {
                return Err(io::Error::from(io::ErrorKind::TimedOut))
            }
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

/// The current file's size, and whether it ends part way through a line.
fn inspect(path: &Path) -> io::Result<(u64, bool)> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((0, false)),
        Err(error) => return Err(error),
    };
    let size = file.metadata()?.len();
    if size == 0 {
        return Ok((0, false));
    }
    let mut last = [0];
    file.seek(SeekFrom::End(-1))?;
    file.read_exact(&mut last)?;
    Ok((size, last[0] != b'\n'))
}

/// Moves the current file to `emend.1.jsonl` and each rotated file up to the first free number,
/// deleting the oldest only when none is free. So a failed attempt never deletes more on retry.
fn rotate(folder: &Path) -> io::Result<()> {
    let rotated = |number: u32| folder.join(rotated_name(number));
    let mut free = None;
    for number in 1..=KEPT_FILES {
        if !rotated(number).try_exists()? {
            free = Some(number);
            break;
        }
    }
    let free = match free {
        Some(free) => free,
        None => {
            fs::remove_file(rotated(KEPT_FILES))?;
            KEPT_FILES
        }
    };
    for number in (1..free).rev() {
        fs::rename(rotated(number), rotated(number + 1))?;
    }
    fs::rename(folder.join(CURRENT), rotated(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use tempfile::TempDir;

    const WAIT: Duration = Duration::from_secs(10);

    fn log_with(dir: &Path, size_limit: u64) -> (AppLog, Arc<AtomicU64>) {
        let reports = Arc::new(AtomicU64::new(0));
        let counted = Arc::clone(&reports);
        let log = AppLog::open_with(
            dir,
            LogOptions {
                clock: Arc::new(|| SystemTime::UNIX_EPOCH + Duration::from_millis(1_500)),
                size_limit,
                report: Arc::new(move |_| {
                    counted.fetch_add(1, Ordering::SeqCst);
                }),
            },
        );
        (log, reports)
    }

    fn records(file: &Path) -> Vec<Value> {
        fs::read_to_string(file)
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn app_folder(dir: &Path) -> PathBuf {
        dir.join("logs").join("app")
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name != LOCK)
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_record_has_exactly_the_eight_fields() {
        let dir = TempDir::new().unwrap();
        let (log, _) = log_with(dir.path(), SIZE_LIMIT);
        log.record(AppEvent::Ended);
        log.record(AppEvent::WindowCloseFailed(ErrorValue::io(
            &io::Error::from_raw_os_error(2),
        )));
        log.flush(WAIT);

        let written = records(&app_folder(dir.path()).join(CURRENT));
        assert_eq!(
            written[0],
            json!({
                "schema_version": 1,
                "timestamp": "1970-01-01T00:00:01.500Z",
                "process": log.process_id().unwrap(),
                "sequence": 1,
                "level": "info",
                "project": null,
                "event": "app.ended",
                "fields": {},
            })
        );
        assert_eq!(written[1]["sequence"], 2);
        assert_eq!(written[1]["level"], "error");
        assert_eq!(written[1]["fields"]["error"]["code"], 2);
        assert_eq!(written[1]["fields"]["error"]["kind"], "not_found");
    }

    #[test]
    fn two_projects_have_their_own_log_and_sequence() {
        let dir = TempDir::new().unwrap();
        let (first, second) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let (log, _) = log_with(dir.path(), SIZE_LIMIT);
        log.project(first.path()).record(ProjectEvent::Opened);
        log.project(second.path()).record(ProjectEvent::Closed);
        log.project(first.path()).record(ProjectEvent::Closed);
        log.flush(WAIT);

        let events = |root: &Path| {
            let folder = project_identity::project_dir(dir.path(), LOGS, root);
            let key = folder.file_name().unwrap().to_str().unwrap().to_string();
            records(&folder.join(CURRENT))
                .into_iter()
                .map(|record| {
                    assert_eq!(record["project"], key.as_str());
                    (
                        record["event"].as_str().unwrap().to_string(),
                        record["sequence"].as_u64().unwrap(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            events(first.path()),
            [("project.opened".into(), 1), ("project.closed".into(), 2)]
        );
        assert_eq!(events(second.path()), [("project.closed".into(), 1)]);
        assert!(!app_folder(dir.path()).exists());
    }

    #[test]
    fn a_full_file_rotates_and_only_four_rotated_files_are_kept() {
        let dir = TempDir::new().unwrap();
        // Room for one record in each file.
        let (log, reports) = log_with(dir.path(), 250);
        for _ in 0..9 {
            log.record(AppEvent::Ended);
        }
        log.flush(WAIT);

        let folder = app_folder(dir.path());
        assert_eq!(
            names(&folder),
            [
                "emend.1.jsonl",
                "emend.2.jsonl",
                "emend.3.jsonl",
                "emend.4.jsonl",
                "emend.jsonl"
            ]
        );
        let sequence = |name: &str| records(&folder.join(name))[0]["sequence"].as_u64();
        assert_eq!(sequence("emend.jsonl"), Some(9));
        assert_eq!(sequence("emend.1.jsonl"), Some(8));
        assert_eq!(sequence("emend.4.jsonl"), Some(5));
        for name in names(&folder) {
            assert!(fs::metadata(folder.join(name)).unwrap().len() <= 250);
        }
        assert_eq!(reports.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_rotation_that_left_a_number_free_deletes_nothing_when_retried() {
        let dir = TempDir::new().unwrap();
        for name in [
            "emend.jsonl",
            "emend.1.jsonl",
            "emend.3.jsonl",
            "emend.4.jsonl",
        ] {
            fs::write(dir.path().join(name), name).unwrap();
        }

        rotate(dir.path()).unwrap();

        assert_eq!(
            names(dir.path()),
            [
                "emend.1.jsonl",
                "emend.2.jsonl",
                "emend.3.jsonl",
                "emend.4.jsonl"
            ]
        );
        let read = |name: &str| fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(read("emend.2.jsonl"), "emend.1.jsonl");
        assert_eq!(read("emend.4.jsonl"), "emend.4.jsonl");
    }

    #[test]
    fn a_line_a_crash_left_unfinished_is_ended_before_the_next_record() {
        let dir = TempDir::new().unwrap();
        let folder = app_folder(dir.path());
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(CURRENT), "{\"torn").unwrap();
        let (log, _) = log_with(dir.path(), SIZE_LIMIT);

        log.record(AppEvent::Ended);
        log.flush(WAIT);

        let text = fs::read_to_string(folder.join(CURRENT)).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "{\"torn");
        assert!(serde_json::from_str::<Value>(lines[1]).is_ok());
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_reported_once_until_a_write_succeeds() {
        let dir = TempDir::new().unwrap();
        // A file where the folder belongs.
        fs::write(dir.path().join(LOGS), "").unwrap();
        let (log, reports) = log_with(dir.path(), SIZE_LIMIT);

        log.record(AppEvent::Ended);
        log.record(AppEvent::Ended);
        log.flush(WAIT);
        assert_eq!(reports.load(Ordering::SeqCst), 1);

        fs::remove_file(dir.path().join(LOGS)).unwrap();
        log.record(AppEvent::Ended);
        log.flush(WAIT);
        assert_eq!(records(&app_folder(dir.path()).join(CURRENT)).len(), 1);

        fs::remove_dir_all(dir.path().join(LOGS)).unwrap();
        fs::write(dir.path().join(LOGS), "").unwrap();
        log.record(AppEvent::Ended);
        log.flush(WAIT);
        assert_eq!(reports.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn only_emends_own_source_files_are_named_in_a_panic() {
        assert!(own_source("src/lib.rs", 3).is_some());
        assert!(own_source("crates\\textops\\src\\lib.rs", 3).is_some());
        assert!(own_source("/home/someone/.cargo/registry/src/x/lib.rs", 3).is_none());
        assert!(own_source("C:\\Users\\someone\\lib.rs", 3).is_none());
    }

    /// TD-34's event tables: each event's name, level and own fields.
    #[test]
    fn each_listed_event_writes_its_name_level_and_fields() {
        let dir = TempDir::new().unwrap();
        let root = TempDir::new().unwrap();
        let (log, _) = log_with(dir.path(), SIZE_LIMIT);
        let error = ErrorValue::OTHER;
        let run = LoggedRun::of(&format!("run-{}", Uuid::new_v4()));
        let app = [
            AppEvent::Started,
            AppEvent::Ended,
            AppEvent::Panicked(own_source("src/lib.rs", 3)),
            AppEvent::SettingsWatchFailed(error),
            AppEvent::SettingsLoadFailed(error),
            AppEvent::SettingsReloadFailed(error),
            AppEvent::StartupArgumentsInvalid("duplicate --project"),
            AppEvent::ProjectOpenFailed {
                route: OpenRoute::InApp,
                stage: OpenStage::Resolve,
                error,
            },
            AppEvent::WindowCloseFailed(error),
            AppEvent::ExternalLinkOpenFailed(error),
            AppEvent::RecentListReadFailed(error),
            AppEvent::RecentListWriteFailed(error),
            AppEvent::RenderFailed {
                kind: "react-render-failure",
                event_id: 1,
                phase: "initial",
            },
        ];
        let project = [
            ProjectEvent::Opened,
            ProjectEvent::Closed,
            ProjectEvent::RunQueued(run),
            ProjectEvent::RunStarted {
                run,
                provider: Provider::Claude,
                resumed: false,
            },
            ProjectEvent::RunCancelled(run),
            ProjectEvent::RunEnded(
                run,
                RunEnd {
                    outcome: RunOutcome::Failed,
                    delivered: false,
                    duration_ms: 5,
                    failure: Some(FailedRun {
                        cause: FailureCause::SignIn,
                        error: None,
                        exit_code: Some(1),
                        provider_output: true,
                    }),
                },
            ),
            ProjectEvent::ActivationListenerFailed(error),
            ProjectEvent::PermissionNotificationFailed(error),
            ProjectEvent::ProviderSessionIdIgnored,
            ProjectEvent::DeliveryLinkFailed { run, error },
            ProjectEvent::WatchdogNotificationFailed(error),
            ProjectEvent::WatchdogInspectionFailed {
                document: None,
                error,
            },
            ProjectEvent::ProjectFilesRefreshStopped,
            ProjectEvent::SidecarWatchFailed(error),
            ProjectEvent::CheckpointRecoveryFailed(error),
            ProjectEvent::CheckpointLinksRefused(error),
            ProjectEvent::CheckpointFolderSkipped(error),
            ProjectEvent::CheckpointFailed(error),
            ProjectEvent::IgnoreProbeRemovalFailed(error),
            ProjectEvent::ChangeRecordsReadFailed(error),
            ProjectEvent::ChangeRecordsWriteFailed(error),
            ProjectEvent::V1ImportFileFailed,
            ProjectEvent::V1ImportFailed(error),
        ];

        app.into_iter().for_each(|event| log.record(event));
        let project_log = log.project(root.path());
        project
            .into_iter()
            .for_each(|event| project_log.record(event));
        log.flush(WAIT);

        let summary = |folder: &Path| -> Vec<String> {
            records(&folder.join(CURRENT))
                .iter()
                .map(|record| {
                    let fields: Vec<&str> = record["fields"]
                        .as_object()
                        .unwrap()
                        .keys()
                        .map(String::as_str)
                        .collect();
                    format!(
                        "{} {} {}",
                        record["event"].as_str().unwrap(),
                        record["level"].as_str().unwrap(),
                        fields.join(",")
                    )
                })
                .collect()
        };
        assert_eq!(
            summary(&app_folder(dir.path())),
            [
                "app.started info arch,os,version",
                "app.ended info ",
                "app.panicked error location",
                "settings.watch_failed warning error",
                "settings.load_failed warning error",
                "settings.reload_failed warning error",
                "startup.arguments_invalid warning reason",
                "project.open_failed error error,route,stage",
                "window.close_failed error error",
                "external_link.open_failed warning error",
                "recent_list.read_failed warning error",
                "recent_list.write_failed warning error",
                "render.failed error event_id,kind,phase",
            ]
        );
        assert_eq!(
            summary(&project_identity::project_dir(
                dir.path(),
                LOGS,
                root.path()
            )),
            [
                "project.opened info ",
                "project.closed info ",
                "run.queued info run_id",
                "run.started info provider,resumed,run_id",
                "run.cancelled info run_id",
                "run.ended error delivered,duration_ms,failure,outcome,run_id",
                "activation.listener_failed warning error",
                "permission.notification_failed warning error",
                "provider_session.id_ignored warning ",
                "delivery.link_failed error error,run_id",
                "watchdog.notification_failed warning error",
                "watchdog.inspection_failed error document,error",
                "project_files.refresh_stopped error ",
                "sidecar.watch_failed warning error",
                "checkpoint.recovery_failed error error",
                "checkpoint.links_refused warning error",
                "checkpoint.folder_skipped warning error",
                "checkpoint.failed error error",
                "ignore_probe.removal_failed warning error",
                "change_records.read_failed warning error",
                "change_records.write_failed warning error",
                "v1_import.file_failed warning ",
                "v1_import.failed error error",
            ]
        );
    }

    #[test]
    fn only_a_run_id_emend_made_is_logged() {
        let id = format!("run-{}", Uuid::new_v4());
        assert_eq!(json!(LoggedRun::of(&id)), json!(id));
        assert_eq!(LoggedRun::of("run-ghp_abc123"), None);
        assert_eq!(LoggedRun::of("anything"), None);
    }
}
