// ABOUTME: Thin IPC command (§3.1) that shows Emend's log folder (TD-34) in the computer's file
// ABOUTME: manager. It takes nothing from the webview, so no other folder or file can be named.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use tauri::State;

use super::system_opener::open_with_system;
use crate::store::log::{holds_log_files, log_folder};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LogFolderOutcome {
    Shown,
    NoLogFiles,
}

/// The log folder could not be shown. `path` lets the user open it themselves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogFolderError {
    pub path: String,
    /// The failure's own text, empty where it has none.
    pub message: String,
}

type Opener = dyn Fn(&Path) -> io::Result<()> + Send + Sync;

/// The one folder this route can show, fixed at startup, and what shows it.
#[derive(Clone)]
pub struct LogFolder {
    path: PathBuf,
    open: Arc<Opener>,
}

impl LogFolder {
    pub fn new(app_local_data_dir: &Path) -> LogFolder {
        // The trailing separator names a folder: without it, Windows may run a program that sits
        // beside the folder under the same name.
        LogFolder::with_opener(app_local_data_dir, |folder| {
            open_with_system(folder.join("").as_os_str())
        })
    }

    pub fn with_opener(
        app_local_data_dir: &Path,
        open: impl Fn(&Path) -> io::Result<()> + Send + Sync + 'static,
    ) -> LogFolder {
        LogFolder {
            path: log_folder(app_local_data_dir),
            open: Arc::new(open),
        }
    }

    /// Asks the file manager to show the log folder, where there is a log file to show.
    pub fn show(&self) -> Result<LogFolderOutcome, LogFolderError> {
        let failed = |error: io::Error| self.cannot_show(error.to_string());
        if !holds_log_files(&self.path).map_err(failed)? {
            return Ok(LogFolderOutcome::NoLogFiles);
        }
        (self.open)(&self.path).map_err(failed)?;
        Ok(LogFolderOutcome::Shown)
    }

    fn cannot_show(&self, message: String) -> LogFolderError {
        LogFolderError {
            path: self.path.to_string_lossy().into_owned(),
            message,
        }
    }
}

/// `async` + `spawn_blocking` because reading folders and the operating system's handler may be
/// slow, and a sync command would hold the Tauri main thread while they are.
#[tauri::command]
pub async fn show_log_folder(
    folder: State<'_, LogFolder>,
) -> Result<LogFolderOutcome, LogFolderError> {
    let folder = folder.inner().clone();
    let joined = folder.clone();
    tauri::async_runtime::spawn_blocking(move || folder.show())
        .await
        .unwrap_or_else(|error| Err(joined.cannot_show(error.to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Mutex;

    const PROJECT: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0";

    /// A `LogFolder` over `data` whose file manager records each request and accepts or refuses it.
    fn folder(data: &Path, accept: bool) -> (LogFolder, Arc<Mutex<Vec<PathBuf>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let recorder = Arc::clone(&asked);
        let folder = LogFolder::with_opener(data, move |path| {
            recorder.lock().unwrap().push(path.to_path_buf());
            if accept {
                Ok(())
            } else {
                Err(io::Error::other("the file manager said no"))
            }
        });
        (folder, asked)
    }

    fn write(data: &Path, relative: &str) {
        let path = data.join("logs").join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "{}\n").unwrap();
    }

    fn error(data: &Path, message: &str) -> LogFolderError {
        LogFolderError {
            path: data.join("logs").to_string_lossy().into_owned(),
            message: message.to_string(),
        }
    }

    #[test]
    fn a_log_file_in_any_log_shows_the_log_folder_and_never_a_folder_in_it() {
        for file in [
            "app/emend.jsonl".to_string(),
            format!("{PROJECT}/emend.jsonl"),
            "app/emend.1.jsonl".to_string(),
            format!("{PROJECT}/emend.4.jsonl"),
        ] {
            let data = tempfile::tempdir().unwrap();
            write(data.path(), &file);
            let (folder, asked) = folder(data.path(), true);

            assert_eq!(folder.show(), Ok(LogFolderOutcome::Shown), "{file}");
            assert_eq!(*asked.lock().unwrap(), [data.path().join("logs")], "{file}");
        }
    }

    #[test]
    fn a_log_folder_with_no_log_file_is_not_shown() {
        type Setup = fn(&Path);
        let cases: [(&str, Setup); 5] = [
            ("missing", |_| {}),
            ("empty", |data| fs::create_dir(data.join("logs")).unwrap()),
            ("empty folders", |data| {
                fs::create_dir_all(data.join("logs/app")).unwrap();
            }),
            ("only lock files", |data| {
                write(data, "app/lock");
                write(
                    data,
                    "0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0/lock",
                );
            }),
            ("only files that are not logs", |data| {
                write(data, "emend.jsonl");
                write(data, "app/notes.txt");
                write(data, "app/emend.0.jsonl");
                write(data, "app/emend.5.jsonl");
                fs::create_dir_all(data.join("logs/app/emend.jsonl")).unwrap();
            }),
        ];
        for (case, setup) in cases {
            let data = tempfile::tempdir().unwrap();
            setup(data.path());
            let (folder, asked) = folder(data.path(), true);

            assert_eq!(folder.show(), Ok(LogFolderOutcome::NoLogFiles), "{case}");
            assert!(asked.lock().unwrap().is_empty(), "{case}");
        }
    }

    #[test]
    fn a_file_manager_that_refuses_reports_the_full_path_and_its_own_text() {
        let data = tempfile::tempdir().unwrap();
        write(data.path(), "app/emend.jsonl");
        let (folder, asked) = folder(data.path(), false);

        assert_eq!(
            folder.show(),
            Err(error(data.path(), "the file manager said no"))
        );
        assert_eq!(asked.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_log_folder_that_cannot_be_looked_in_is_reported_and_not_called_empty() {
        // A file where the folder belongs: neither platform can list it.
        let data = tempfile::tempdir().unwrap();
        fs::write(data.path().join("logs"), "").unwrap();
        let (folder, asked) = folder(data.path(), true);

        let failure = folder.show().unwrap_err();

        assert_eq!(failure, error(data.path(), &failure.message));
        assert!(!failure.message.is_empty());
        assert!(asked.lock().unwrap().is_empty());
    }

    /// Runs `body` while `path` cannot be listed. The superuser can list anything, so a run as the
    /// superuser cannot make the case and fails here.
    #[cfg(unix)]
    fn while_unreadable(path: &Path, body: impl FnOnce()) {
        use std::os::unix::fs::PermissionsExt;

        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
        let listed = fs::read_dir(path).is_ok();
        if !listed {
            body();
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(!listed, "this user can list a folder with no permissions");
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_folder_is_reported_only_where_no_other_folder_holds_a_log_file() {
        for unreadable in ["logs", "logs/app"] {
            let data = tempfile::tempdir().unwrap();
            fs::create_dir_all(data.path().join("logs/app")).unwrap();
            let (folder, asked) = folder(data.path(), true);

            while_unreadable(&data.path().join(unreadable), || {
                let failure = folder.show().unwrap_err();
                assert_eq!(
                    failure,
                    error(data.path(), &failure.message),
                    "{unreadable}"
                );
                assert!(!failure.message.is_empty(), "{unreadable}");
                assert!(asked.lock().unwrap().is_empty(), "{unreadable}");
            });
        }

        let data = tempfile::tempdir().unwrap();
        fs::create_dir_all(data.path().join("logs/app")).unwrap();
        write(data.path(), &format!("{PROJECT}/emend.jsonl"));
        let (folder, asked) = folder(data.path(), true);

        while_unreadable(&data.path().join("logs/app"), || {
            assert_eq!(folder.show(), Ok(LogFolderOutcome::Shown));
            assert_eq!(*asked.lock().unwrap(), [data.path().join("logs")]);
        });
    }

    #[test]
    fn the_web_page_cannot_pass_the_log_folder_route_a_path() {
        use tauri::ipc::{CallbackFn, InvokeBody};
        use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, INVOKE_KEY};
        use tauri::webview::InvokeRequest;

        let data = tempfile::tempdir().unwrap();
        write(data.path(), "app/emend.jsonl");
        let elsewhere = tempfile::tempdir().unwrap();
        let (folder, asked) = folder(data.path(), true);
        let app = mock_builder()
            .manage(folder)
            .invoke_handler(tauri::generate_handler![show_log_folder])
            .build(mock_context(noop_assets()))
            .unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let named = elsewhere.path().to_str().unwrap();

        let response = get_ipc_response(
            &webview,
            InvokeRequest {
                cmd: "show_log_folder".into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: "tauri://localhost".parse().unwrap(),
                body: InvokeBody::Json(serde_json::json!({
                    "path": named,
                    "folder": { "path": named },
                    "url": named,
                    "appLocalDataDir": named,
                })),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        );

        let response = response.map(|body| body.deserialize::<serde_json::Value>().unwrap());
        assert_eq!(response, Ok(serde_json::json!({ "kind": "shown" })));
        assert_eq!(*asked.lock().unwrap(), [data.path().join("logs")]);
    }
}
