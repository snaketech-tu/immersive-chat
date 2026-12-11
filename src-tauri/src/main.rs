// No console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Before anything else: it sets an environment variable, which must happen before other threads start.
    immersive_chat_lib::app::prefer_x11();
    immersive_chat_lib::run();
}
