#[expect(clippy::expect_used, reason = "a broken build should stop the build")]
fn main() {
    // The Twitch client ID release builds ship with (see settings::BUILT_IN_CLIENT_ID).
    println!("cargo:rerun-if-env-changed=IMMERSIVE_CHAT_TWITCH_CLIENT_ID");
    // Declaring the app's own command makes Tauri check every call to it against the
    // capability file: only the app's own pages listed there may use it, never a web page
    // that happens to be shown in one of the app's windows.
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&["ipc"]))).expect("tauri build");
}
