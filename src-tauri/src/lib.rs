#[cfg(target_os = "windows")]
mod capture;

#[cfg(target_os = "windows")]
use capture::capture_snapshot;

#[cfg(not(target_os = "windows"))]
#[tauri::command]
fn capture_snapshot() -> Result<(), String> {
    Err("Die Bildschirmaufnahme ist derzeit nur unter Windows verfügbar.".into())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![capture_snapshot])
        .run(tauri::generate_context!())
        .expect("error while running IDrawPad");
}
