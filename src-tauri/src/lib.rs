#[cfg(target_os = "windows")]
mod capture;

#[cfg(target_os = "windows")]
use capture::{
    capture_snapshot, set_capture_region, start_live_capture, stop_live_capture,
};

#[cfg(not(target_os = "windows"))]
#[tauri::command]
fn capture_snapshot() -> Result<(), String> {
    Err("Die Bildschirmaufnahme ist derzeit nur unter Windows verfügbar.".into())
}

#[cfg(not(target_os = "windows"))]
#[tauri::command]
fn start_live_capture() -> Result<(), String> {
    Err("Die kontinuierliche Bildschirmaufnahme ist derzeit nur unter Windows verfügbar.".into())
}

#[cfg(not(target_os = "windows"))]
#[tauri::command]
fn stop_live_capture() -> Result<(), String> {
    Err("Die Bildschirmaufnahme ist derzeit nur unter Windows verfügbar.".into())
}

#[cfg(not(target_os = "windows"))]
#[tauri::command]
fn set_capture_region() -> Result<(), String> {
    Err("Die Bildschirmaufnahme ist derzeit nur unter Windows verfügbar.".into())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            capture_snapshot,
            start_live_capture,
            stop_live_capture,
            set_capture_region
        ])
        .run(tauri::generate_context!())
        .expect("error while running IDrawPad");
}
