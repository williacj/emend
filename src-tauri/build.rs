// ABOUTME: Build-time script for Tauri — runs tauri-build to generate platform bindings, and gives
// ABOUTME: Windows integration tests the common-controls manifest the app binary already has.
fn main() {
    // Tauri's window and menu code imports common-controls v6 entry points, and a test binary
    // without this manifest fails to load (STATUS_ENTRYPOINT_NOT_FOUND).
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-tests=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-tests=/MANIFESTDEPENDENCY:type='win32' \
             name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' \
             publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
    tauri_build::build()
}
