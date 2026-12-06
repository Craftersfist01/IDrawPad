#[cfg(target_os = "windows")]
mod capture;
#[cfg(target_os = "windows")]
mod input;
#[cfg(target_os = "windows")]
mod region_selector;
mod connection;

#[cfg(target_os = "windows")]
use capture::{
    capture_snapshot, select_capture_region, set_capture_region, start_live_capture,
    stop_live_capture,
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

#[cfg(not(target_os = "windows"))]
#[tauri::command]
fn select_capture_region() -> Result<Option<serde_json::Value>, String> {
    Err("Die Bildschirmbereichsauswahl ist derzeit nur unter Windows verfügbar.".into())
}

#[tauri::command]
fn start_connection_server(server: tauri::State<'_, connection::ConnectionServer>) -> Result<connection::ServerInfo, String> {
    connection::start(&server)
}

#[tauri::command]
fn stop_connection_server(server: tauri::State<'_, connection::ConnectionServer>) -> Result<(), String> {
    connection::stop(&server)
}

#[tauri::command]
fn get_pending_pairings(server: tauri::State<'_, connection::ConnectionServer>) -> Result<Vec<connection::PendingPairing>, String> {
    connection::pending(&server)
}

#[tauri::command]
fn approve_pairing(server: tauri::State<'_, connection::ConnectionServer>, id: String) -> Result<String, String> {
    connection::approve(&server, id)
}

#[tauri::command]
fn reject_pairing(server: tauri::State<'_, connection::ConnectionServer>, id: String) -> Result<(), String> {
    connection::reject(&server, id)
}

#[tauri::command]
fn get_connected_tablet_count(server: tauri::State<'_, connection::ConnectionServer>) -> Result<usize, String> {
    connection::connected_count(&server)
}


#[tauri::command]
fn inject_pointer(input: serde_json::Value) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let parsed: input::PointerInput = serde_json::from_value(input)
            .map_err(|error| format!("Ungültige Stifteingabe: {error}"))?;
        input::inject(parsed)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = input;
        Err("Native Eingabe ist derzeit nur unter Windows verfügbar.".into())
    }
}

#[tauri::command]
fn release_pointer() {
    #[cfg(target_os = "windows")]
    input::release();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .manage(connection::ConnectionServer::default())
        .invoke_handler(tauri::generate_handler![
            capture_snapshot,
            select_capture_region,
            start_live_capture,
            stop_live_capture,
            set_capture_region,
            start_connection_server,
            stop_connection_server,
            get_pending_pairings,
            approve_pairing,
            reject_pairing,
            get_connected_tablet_count,
            inject_pointer,
            release_pointer
        ])
        .setup(|app| {
            #[cfg(target_os = "windows")]
            region_selector::start_hotkey(app.handle().clone())
                .map_err(std::io::Error::other)?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building IDrawPad");
    app.run(|_, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            #[cfg(target_os = "windows")]
            if let Err(error) = region_selector::stop_hotkey() {
                eprintln!("{error}");
            }
        }
    });
}
