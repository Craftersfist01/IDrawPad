use std::{
    error::Error,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use image::{codecs::jpeg::JpegEncoder, ExtendedColorType};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO};
use windows_capture::{
    capture::{Context, GraphicsCaptureApiHandler},
    encoder::ImageFormat,
    frame::Frame,
    graphics_capture_api::InternalCaptureControl,
    graphics_capture_picker::GraphicsCapturePicker,
    monitor::Monitor,
    window::Window,
    settings::{
        ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
        MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
    },
};

static SNAPSHOT_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

struct ActiveCapture {
    stop: Arc<AtomicBool>,
    width: u32,
    height: u32,
    region: Option<CaptureRegion>,
    target: Option<crate::input::InputTarget>,
}

static ACTIVE_CAPTURE: Mutex<Option<ActiveCapture>> = Mutex::new(None);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureSnapshot {
    pub data_url: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct CaptureFrameEvent {
    data_url: String,
    width: u32,
    height: u32,
    frame_number: u64,
    fps: u32,
}

struct SnapshotCapture {
    output_path: String,
}

impl GraphicsCaptureApiHandler for SnapshotCapture {
    type Flags = String;
    type Error = Box<dyn Error + Send + Sync>;

    fn new(context: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self { output_path: context.flags })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame<'_>,
        capture_control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        frame.save_as_image(&self.output_path, ImageFormat::Png)?;
        capture_control.stop();
        Ok(())
    }
}

struct StreamFlags {
    app: AppHandle,
    stop: Arc<AtomicBool>,
}

struct StreamCapture {
    app: AppHandle,
    stop: Arc<AtomicBool>,
    last_frame: Instant,
    frame_number: u64,
}

impl GraphicsCaptureApiHandler for StreamCapture {
    type Flags = StreamFlags;
    type Error = Box<dyn Error + Send + Sync>;

    fn new(context: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self {
            app: context.flags.app,
            stop: context.flags.stop,
            last_frame: Instant::now() - Duration::from_secs(1),
            frame_number: 0,
        })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame<'_>,
        capture_control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        if self.stop.load(Ordering::Relaxed) {
            capture_control.stop();
            return Ok(());
        }

        // Cap the desktop preview to 30 FPS. The native capture API remains event-driven.
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_frame);
        if elapsed < Duration::from_millis(33) {
            return Ok(());
        }
        self.last_frame = now;

        let region = ACTIVE_CAPTURE
            .lock()
            .map_err(|_| "Capture state lock poisoned")?
            .as_ref()
            .and_then(|active| active.region);

        let mut pixels = if let Some(region) = region {
            let right = region.x.saturating_add(region.width);
            let bottom = region.y.saturating_add(region.height);
            if region.width == 0
                || region.height == 0
                || right > frame.width()
                || bottom > frame.height()
            {
                return Err("Der ausgewählte Ausschnitt liegt außerhalb des aktuellen Aufnahmebildes.".into());
            }
            frame.buffer_crop(region.x, region.y, right, bottom)?
        } else {
            frame.buffer()?
        };

        let width = pixels.width();
        let height = pixels.height();
        let mut unpadded = Vec::new();
        let rgba = pixels.as_nopadding_buffer(&mut unpadded);
        let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
        for pixel in rgba.chunks_exact(4) {
            rgb.extend_from_slice(&pixel[..3]);
        }

        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 76)
            .encode(&rgb, width, height, ExtendedColorType::Rgb8)?;

        self.frame_number += 1;
        let fps = if elapsed.as_millis() == 0 {
            30
        } else {
            (1_000.0 / elapsed.as_millis() as f64).round().clamp(1.0, 30.0) as u32
        };
        let event = CaptureFrameEvent {
            data_url: format!("data:image/jpeg;base64,{}", STANDARD.encode(jpeg)),
            width,
            height,
            frame_number: self.frame_number,
            fps,
        };
        self.app.emit("capture-frame", event)?;
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.app.emit("capture-closed", ());
        Ok(())
    }
}


fn normalized_name(value: &str) -> String {
    value.chars().filter(|character| character.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn size_score(actual_width: u32, actual_height: u32, expected_width: u32, expected_height: u32) -> f64 {
    if actual_width == 0 || actual_height == 0 || expected_width == 0 || expected_height == 0 {
        return f64::INFINITY;
    }
    ((actual_width as f64 - expected_width as f64).abs() / expected_width as f64)
        + ((actual_height as f64 - expected_height as f64).abs() / expected_height as f64)
}

fn monitor_bounds(monitor: &Monitor) -> Result<(i32, i32, u32, u32), String> {
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    let handle = HMONITOR(monitor.as_raw_hmonitor());
    if !unsafe { GetMonitorInfoW(handle, &mut info).as_bool() } {
        return Err("Windows konnte die Position des ausgewählten Monitors nicht ermitteln.".into());
    }
    let rect = info.rcMonitor;
    let width = (rect.right - rect.left).max(0) as u32;
    let height = (rect.bottom - rect.top).max(0) as u32;
    if width == 0 || height == 0 {
        return Err("Der ausgewählte Monitor hat keine gültigen Bildschirmgrenzen.".into());
    }
    Ok((rect.left, rect.top, width, height))
}

fn resolve_capture_target(
    item: &windows_capture::graphics_capture_picker::PickedGraphicsCaptureItem,
    capture_width: u32,
    capture_height: u32,
) -> Result<crate::input::InputTarget, String> {
    let display_name = item.item.DisplayName()
        .map_err(|error| format!("Name des Aufnahmeziels konnte nicht gelesen werden: {error}"))?
        .to_string();
    let display_key = normalized_name(&display_name);

    let mut monitor_matches: Vec<(f64, Monitor)> = Vec::new();
    let mut named_monitor_matches: Vec<(f64, Monitor)> = Vec::new();
    let monitors = Monitor::enumerate().map_err(|error| format!("Monitore konnten nicht aufgelistet werden: {error}"))?;
    for monitor in monitors {
        let width = monitor.width().unwrap_or(0);
        let height = monitor.height().unwrap_or(0);
        let score = size_score(width, height, capture_width, capture_height);
        if score > 0.08 { continue; }
        monitor_matches.push((score, monitor));

        let friendly = monitor.name().unwrap_or_default();
        let device = monitor.device_name().unwrap_or_default();
        let index = monitor.index().unwrap_or(0);
        let candidates = [
            normalized_name(&friendly),
            normalized_name(&device),
            if index > 0 { format!("display{index}") } else { String::new() },
            if index > 0 { format!("monitor{index}") } else { String::new() },
            if index > 0 { format!("screen{index}") } else { String::new() },
        ];
        if !display_key.is_empty() && candidates.iter().any(|candidate| {
            !candidate.is_empty() && (display_key.contains(candidate) || candidate.contains(&display_key))
        }) {
            named_monitor_matches.push((score, monitor));
        }
    }

    let selected_monitor = if named_monitor_matches.len() == 1 {
        Some(named_monitor_matches[0].1)
    } else if named_monitor_matches.len() > 1 {
        named_monitor_matches.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        if (named_monitor_matches[1].0 - named_monitor_matches[0].0).abs() < 0.01 {
            return Err(format!("Der Monitor „{display_name}“ ist nicht eindeutig zuordenbar."));
        }
        Some(named_monitor_matches[0].1)
    } else if monitor_matches.len() == 1
        && (display_key.starts_with("display") || display_key.starts_with("monitor") || display_key.starts_with("screen"))
    {
        Some(monitor_matches[0].1)
    } else {
        None
    };

    if let Some(monitor) = selected_monitor {
        let (left, top, width, height) = monitor_bounds(&monitor)?;
        return Ok(crate::input::InputTarget {
            left, top, width, height,
            window_handle: None,
            window_process_id: None,
            monitor_handle: Some(monitor.as_raw_hmonitor() as usize),
        });
    }

    let mut exact_windows: Vec<(f64, Window)> = Vec::new();
    let mut partial_windows: Vec<(f64, Window)> = Vec::new();
    for window in Window::enumerate().map_err(|error| format!("Fenster konnten nicht aufgelistet werden: {error}"))? {
        let title = window.title().unwrap_or_default();
        if title.is_empty() { continue; }
        let rect = match window.rect() { Ok(rect) => rect, Err(_) => continue };
        let width = (rect.right - rect.left).max(1) as u32;
        let height = (rect.bottom - rect.top).max(1) as u32;
        let score = size_score(width, height, capture_width, capture_height);
        if score > 0.75 { continue; }
        if title.eq_ignore_ascii_case(&display_name) {
            exact_windows.push((score, window));
        } else {
            let title_key = normalized_name(&title);
            if !display_key.is_empty() && (title_key.contains(&display_key) || display_key.contains(&title_key)) {
                partial_windows.push((score, window));
            }
        }
    }

    let candidates = if exact_windows.is_empty() { &mut partial_windows } else { &mut exact_windows };
    if candidates.is_empty() {
        return Err(format!(
            "Das Aufnahmeziel „{display_name}“ konnte keinem Monitor und keinem Fenster eindeutig zugeordnet werden. Die Stifteingabe bleibt aus Sicherheitsgründen deaktiviert."
        ));
    }
    candidates.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    if candidates.len() > 1 && (candidates[1].0 - candidates[0].0).abs() < 0.01 {
        return Err(format!("Das Fenster „{display_name}“ ist mehrfach vorhanden und nicht eindeutig zuordenbar."));
    }
    let window = candidates[0].1;
    let rect = window.rect().map_err(|error| format!("Fenstergrenzen konnten nicht gelesen werden: {error}"))?;
    let width = (rect.right - rect.left).max(1) as u32;
    let height = (rect.bottom - rect.top).max(1) as u32;
    let process_id = window.process_id()
        .map_err(|error| format!("Prozess des ausgewählten Fensters konnte nicht gelesen werden: {error}"))?;
    Ok(crate::input::InputTarget {
        left: rect.left,
        top: rect.top,
        width,
        height,
        window_handle: Some(window.as_raw_hwnd() as usize),
        window_process_id: Some(process_id),
        monitor_handle: None,
    })
}

#[tauri::command]
pub fn capture_snapshot() -> Result<CaptureSnapshot, String> {
    capture_snapshot_inner().map_err(|error| error.to_string())
}

fn capture_snapshot_inner() -> Result<CaptureSnapshot, Box<dyn Error + Send + Sync>> {
    let item = GraphicsCapturePicker::pick_item()?
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::Interrupted, "Auswahl abgebrochen"))?;

    let size = item.size()?;
    let width = size.0.max(0) as u32;
    let height = size.1.max(0) as u32;
    if width == 0 || height == 0 {
        return Err("Das ausgewählte Aufnahmeziel hat keine gültige Größe.".into());
    }

    let id = SNAPSHOT_ID.fetch_add(1, Ordering::Relaxed);
    let output_path = std::env::temp_dir().join(format!("idrawpad-capture-{id}.png"));
    let output_string = output_path.to_string_lossy().into_owned();

    let settings = Settings::new(
        item,
        CursorCaptureSettings::Default,
        DrawBorderSettings::Default,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Default,
        DirtyRegionSettings::Default,
        ColorFormat::Rgba8,
        output_string,
    );

    SnapshotCapture::start(settings)
        .map_err(|error| std::io::Error::other(format!("Windows Graphics Capture konnte nicht gestartet werden: {error}")))?;

    let bytes = std::fs::read(&output_path)?;
    let _ = std::fs::remove_file(&output_path);

    Ok(CaptureSnapshot {
        data_url: format!("data:image/png;base64,{}", STANDARD.encode(bytes)),
        width,
        height,
    })
}

fn run_live_capture_worker(app: AppHandle, stop: Arc<AtomicBool>) -> Result<(), String> {
    // The picker owns a thread-affine WinRT apartment/window guard. Keep the
    // picked item and its guard on this worker thread for the entire session.
    let item = GraphicsCapturePicker::pick_item()
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "Auswahl abgebrochen".to_string())?;

    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }

    let size = item.size().map_err(|error| error.to_string())?;
    let width = size.0.max(0) as u32;
    let height = size.1.max(0) as u32;
    if width == 0 || height == 0 {
        return Err("Das ausgewählte Aufnahmeziel hat keine gültige Größe.".into());
    }
    let target = resolve_capture_target(&item, width, height)?;
    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    crate::input::set_target(target)?;
    {
        let mut active = ACTIVE_CAPTURE.lock().map_err(|_| "Capture state lock poisoned")?;
        let session = active.as_mut()
            .filter(|session| Arc::ptr_eq(&session.stop, &stop))
            .ok_or_else(|| "Die Bildschirmaufnahme wurde vorzeitig beendet.".to_string())?;
        session.target = Some(target);
    }
    if stop.load(Ordering::Relaxed) {
        crate::input::clear_target();
        return Ok(());
    }

    {
        let mut active = ACTIVE_CAPTURE.lock().map_err(|_| "Capture state lock poisoned")?;
        let session = active.as_mut()
            .filter(|session| Arc::ptr_eq(&session.stop, &stop))
            .ok_or_else(|| "Die Bildschirmaufnahme wurde vorzeitig beendet.".to_string())?;
        session.width = width;
        session.height = height;
    }

    let flags = StreamFlags {
        app,
        stop: stop.clone(),
    };
    let settings = Settings::new(
        item,
        CursorCaptureSettings::Default,
        DrawBorderSettings::Default,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Default,
        DirtyRegionSettings::Default,
        ColorFormat::Rgba8,
        flags,
    );

    StreamCapture::start(settings).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn start_live_capture(app: AppHandle) -> Result<(), String> {
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut active = ACTIVE_CAPTURE.lock().map_err(|_| "Capture state lock poisoned")?;
        if active.is_some() {
            return Err("Eine Bildschirmaufnahme oder Windows-Auswahl ist noch aktiv.".into());
        }
        *active = Some(ActiveCapture {
            stop: stop.clone(),
            width: 0,
            height: 0,
            region: None,
            target: None,
        });
    }

    let worker_stop = stop.clone();
    let worker_app = app.clone();
    if let Err(error) = thread::Builder::new()
        .name("idrawpad-screen-capture".into())
        .spawn(move || {
            if let Err(error) = run_live_capture_worker(worker_app.clone(), worker_stop.clone()) {
                let _ = worker_app.emit("capture-error", error);
            }
            worker_stop.store(true, Ordering::Relaxed);
            let owns_session = if let Ok(mut active) = ACTIVE_CAPTURE.lock() {
                if active
                    .as_ref()
                    .is_some_and(|session| Arc::ptr_eq(&session.stop, &worker_stop))
                {
                    *active = None;
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if owns_session {
                crate::input::clear_target();
            }
            let _ = worker_app.emit("capture-stopped", ());
        })
    {
        if let Ok(mut active) = ACTIVE_CAPTURE.lock() {
            if active.as_ref().is_some_and(|session| Arc::ptr_eq(&session.stop, &stop)) {
                *active = None;
            }
        }
        return Err(format!("Aufnahme-Thread konnte nicht gestartet werden: {error}"));
    }

    Ok(())
}

#[tauri::command]
pub fn stop_live_capture() -> Result<(), String> {
    let active = ACTIVE_CAPTURE.lock().map_err(|_| "Capture state lock poisoned")?;
    if let Some(session) = active.as_ref() {
        session.stop.store(true, Ordering::Relaxed);
    }
    crate::input::clear_target();
    Ok(())
}

#[tauri::command]
pub fn set_capture_region(region: Option<CaptureRegion>) -> Result<(), String> {
    let mut active = ACTIVE_CAPTURE.lock().map_err(|_| "Capture state lock poisoned")?;
    let session = active
        .as_mut()
        .ok_or_else(|| "Es läuft keine Bildschirmaufnahme.".to_string())?;

    if let Some(region) = region {
        let right = region.x.saturating_add(region.width);
        let bottom = region.y.saturating_add(region.height);
        if region.width < 8
            || region.height < 8
            || right > session.width
            || bottom > session.height
        {
            return Err("Der ausgewählte Ausschnitt ist ungültig oder liegt außerhalb des Aufnahmebereichs.".into());
        }
        session.region = Some(region);
    } else {
        session.region = None;
    }
    Ok(())
}

#[tauri::command]
pub fn select_capture_region() -> Result<Option<CaptureRegion>, String> {
    let (target, capture_width, capture_height) = {
        let active = ACTIVE_CAPTURE.lock().map_err(|_| "Capture state lock poisoned")?;
        let session = active
            .as_ref()
            .ok_or_else(|| "Starte zuerst die Bildschirmaufnahme, bevor du einen Bereich auswählst.".to_string())?;
        let target = session
            .target
            .ok_or_else(|| "Das Aufnahmeziel wird noch initialisiert. Bitte versuche es gleich erneut.".to_string())?;
        (target, session.width, session.height)
    };

    let selection = crate::region_selector::select_region(crate::region_selector::ScreenBounds {
        left: target.left,
        top: target.top,
        width: target.width,
        height: target.height,
    })?;
    let Some(selection) = selection else {
        return Ok(None);
    };

    let relative_left = (selection.left - target.left) as f64 / target.width as f64;
    let relative_top = (selection.top - target.top) as f64 / target.height as f64;
    let relative_right = (selection.left.saturating_add(selection.width as i32) - target.left) as f64
        / target.width as f64;
    let relative_bottom = (selection.top.saturating_add(selection.height as i32) - target.top) as f64
        / target.height as f64;
    let x = (relative_left * capture_width as f64).round() as u32;
    let y = (relative_top * capture_height as f64).round() as u32;
    let right = (relative_right * capture_width as f64).round() as u32;
    let bottom = (relative_bottom * capture_height as f64).round() as u32;
    let region = CaptureRegion {
        x,
        y,
        width: right.saturating_sub(x),
        height: bottom.saturating_sub(y),
    };
    set_capture_region(Some(region))?;
    Ok(Some(region))
}
