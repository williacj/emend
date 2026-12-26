// ABOUTME: Covers the backend's side of quitting: the Quit/Exit menu item raises the window's close
// ABOUTME: request (FR-X-11), and the IPC ending the quit is granted by Tauri's runtime (#2327).

use std::sync::{Arc, Mutex};
use tauri::ipc::Origin;
use tauri::menu::{MenuEvent, MenuId};
use tauri::{Manager, RunEvent, WebviewWindowBuilder, WindowEvent};

/// Fires the Quit/Exit item at a mock app and vetoes the close request, the way the frontend's
/// close sequence does while it has a reason or a question to show.
#[test]
fn quit_asks_the_main_window_to_close_and_a_veto_keeps_it_open() {
    let app = tauri::test::mock_app();
    WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("mock window");
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);

    app.run(move |handle, event| match event {
        RunEvent::Ready => emend_lib::handle_menu_event(
            handle,
            &MenuEvent {
                id: MenuId::new("quit"),
            },
        ),
        RunEvent::WindowEvent {
            label,
            event: WindowEvent::CloseRequested { api, .. },
            ..
        } => {
            api.prevent_close();
            let window = handle
                .get_webview_window(&label)
                .expect("a vetoed close leaves the window open");
            seen.lock().unwrap().push(label);
            window.destroy().expect("end the mock event loop");
        }
        // Ends the loop, and so fails the assertion, when Quit raised no close request.
        RunEvent::MainEventsCleared => {
            if let Some(window) = handle.get_webview_window("main") {
                window.destroy().expect("end the mock event loop");
            }
        }
        _ => {}
    });

    assert_eq!(*requests.lock().unwrap(), ["main"]);
}

/// `closeWindow` (`src/stores/appLifecycle.ts`) ends every quit with `getCurrentWindow().destroy()`.
/// That command is deliberately absent from `core:window:default`, so `capabilities/default.json`
/// has to grant it by name; without the grant the ACL refuses the IPC and the window can never be
/// closed from inside the app. Every frontend test mocks `destroy`, so the grant is exercised
/// nowhere else.
#[test]
fn the_main_window_may_destroy_itself() {
    let mut context: tauri::Context<tauri::Wry> = tauri::generate_context!();
    let authority = context.runtime_authority_mut();

    assert!(
        authority
            .resolve_access("plugin:window|destroy", "main", "main", &Origin::Local)
            .is_some(),
        "the main window may not destroy itself — quitting Emend is impossible without this grant"
    );
    // The same resolver denies a command no capability grants, so the assertion above is a real
    // question about `destroy` and not a lookup that answers `Some` for anything.
    assert!(
        authority
            .resolve_access(
                "plugin:window|not_a_real_command",
                "main",
                "main",
                &Origin::Local
            )
            .is_none(),
        "the ACL resolver allowed a command no capability grants"
    );
}
