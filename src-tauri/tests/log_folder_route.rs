// ABOUTME: Drives `show_log_folder` through Tauri's IPC, as the web page would, to show that nothing
// ABOUTME: it sends can name a folder. An integration test, so that Windows can load it (build.rs).

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use emend_lib::commands::log_folder::LogFolder;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, INVOKE_KEY};
use tauri::webview::InvokeRequest;

#[test]
fn the_web_page_cannot_pass_the_log_folder_route_a_path() {
    let data = tempfile::tempdir().unwrap();
    fs::create_dir_all(data.path().join("logs/app")).unwrap();
    fs::write(data.path().join("logs/app/emend.jsonl"), "{}\n").unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let asked = Arc::new(Mutex::new(Vec::<PathBuf>::new()));
    let recorder = Arc::clone(&asked);
    let folder = LogFolder::with_opener(data.path(), move |path| {
        recorder.lock().unwrap().push(path.to_path_buf());
        Ok(())
    });
    let app = mock_builder()
        .manage(folder)
        .invoke_handler(tauri::generate_handler![
            emend_lib::commands::log_folder::show_log_folder
        ])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let named = elsewhere.path().to_str().unwrap();
    // The address the app's own page has on each platform.
    let page = if cfg!(windows) {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    };

    let response = get_ipc_response(
        &webview,
        InvokeRequest {
            cmd: "show_log_folder".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: page.parse().unwrap(),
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
