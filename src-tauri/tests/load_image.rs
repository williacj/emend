// ABOUTME: Drives `load_image` through Tauri's IPC, as the web page would: the open project names
// ABOUTME: the folder, and nothing the page sends can name another.

use std::fs;

use emend_lib::agent::project::ProjectObservers;
use emend_lib::commands::project::{new_session, open_project_on};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, INVOKE_KEY};
use tauri::webview::InvokeRequest;

#[test]
fn load_image_serves_from_the_open_project_and_from_no_folder_the_page_names() {
    let project = tempfile::tempdir().unwrap();
    fs::write(project.path().join("a.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    fs::write(elsewhere.path().join("b.png"), b"\x89PNG\r\n\x1a\n").unwrap();

    let session = new_session();
    let app = mock_builder()
        .manage(session.clone())
        .invoke_handler(tauri::generate_handler![
            emend_lib::commands::document::load_image
        ])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    // The address the app's own page has on each platform.
    let page = if cfg!(windows) {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    };
    let load = |address: &str| {
        get_ipc_response(
            &webview,
            InvokeRequest {
                cmd: "load_image".into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: page.parse().unwrap(),
                body: InvokeBody::Json(serde_json::json!({
                    "documentPath": "doc.md",
                    "address": address,
                    "root": elsewhere.path().to_str().unwrap(),
                })),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|body| body.deserialize::<serde_json::Value>().unwrap())
    };
    let missing = serde_json::json!({ "outcome": "missing" });

    assert_eq!(load("a.png"), Ok(missing.clone()), "no project is open");

    open_project_on(
        &session,
        project.path().to_str().unwrap().to_string(),
        ProjectObservers::default(),
    )
    .unwrap();

    assert_eq!(
        load("a.png"),
        Ok(serde_json::json!({
            "outcome": "served",
            "dataUrl": "data:image/png;base64,iVBORw0KGgo=",
        }))
    );
    assert_eq!(load("b.png"), Ok(missing));
}
