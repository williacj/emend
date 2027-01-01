// ABOUTME: Builds the real application menu on Tauri's mock runtime and checks that File > Exit is
// ABOUTME: Emend's own item: the predefined Quit ends the app without the close safeguards (FR-X-11).
//
// Not on macOS, where a menu can only be built on the process's main thread and a test does not run
// there.
#![cfg(not(target_os = "macos"))]

// The menu source itself, so that the test reads the menu the app installs without the library
// having to export its builder.
#[allow(dead_code)]
#[path = "../src/menu.rs"]
mod menu;

// The log the menu source records in, at the path it names it by.
mod store {
    pub use emend_lib::store::log;
}

use tauri::menu::MenuItemKind;

#[test]
fn file_exit_is_an_emend_menu_item_and_not_the_native_quit() {
    let app = tauri::test::mock_app();
    let menu = menu::build(app.handle()).expect("application menu");

    let file = menu.get("file").expect("File menu");
    let items = file
        .as_submenu()
        .expect("File is a submenu")
        .items()
        .expect("File menu items");
    let last = items.last().expect("File menu has items");

    let MenuItemKind::MenuItem(exit) = last else {
        let native = last
            .as_predefined_menuitem()
            .and_then(|item| item.text().ok());
        panic!("File > Exit is not Emend's own item; the native item there is {native:?}");
    };
    assert_eq!(exit.id().as_ref(), "quit");
    assert_eq!(exit.text().expect("item text"), "E&xit");
}
