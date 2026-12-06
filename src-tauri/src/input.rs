use serde::Deserialize;
use std::{
    ffi::c_void,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering},
        Mutex,
    },
};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO};
use windows_capture::window::Window;
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEINPUT, MOUSEEVENTF_ABSOLUTE,
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK,
    },
    WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    },
};

static LEFT_BUTTON_DOWN: AtomicBool = AtomicBool::new(false);
static ACTIVE_BACKEND: AtomicU8 = AtomicU8::new(0);
static PEN_FRAME: AtomicU32 = AtomicU32::new(1);
static PEN_DEVICE: Mutex<Option<usize>> = Mutex::new(None);
static LAST_POINT: Mutex<(i32, i32)> = Mutex::new((0, 0));
static ACTIVE_TARGET: Mutex<Option<InputTarget>> = Mutex::new(None);

#[derive(Clone, Copy, Debug)]
pub struct InputTarget {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub window_handle: Option<usize>,
    pub window_process_id: Option<u32>,
    pub monitor_handle: Option<usize>,
}

pub fn set_target(target: InputTarget) -> Result<(), String> {
    if target.width == 0 || target.height == 0 {
        return Err("Das Aufnahmeziel hat keine gültige Größe.".into());
    }
    *ACTIVE_TARGET.lock().map_err(|_| "Input target lock poisoned")? = Some(target);
    Ok(())
}

pub fn clear_target() {
    if let Ok(mut target) = ACTIVE_TARGET.lock() {
        *target = None;
    }
    release();
}

fn current_target_bounds() -> Result<(i32, i32, u32, u32), String> {
    let target = ACTIVE_TARGET
        .lock()
        .map_err(|_| "Input target lock poisoned")?
        .ok_or_else(|| "Kein eindeutig zugeordnetes Bildschirmziel. Stifteingabe wurde gesperrt.".to_string())?;

    if let Some(raw) = target.window_handle {
        let window = Window::from_raw_hwnd(raw as *mut c_void);
        if !window.is_valid() || Some(window.process_id().map_err(|error| format!("Fensterprozess konnte nicht geprüft werden: {error}"))?) != target.window_process_id {
            return Err("Das ausgewählte Fenster wurde geschlossen oder durch ein anderes Fenster ersetzt.".into());
        }
        let rect = window.rect().map_err(|error| format!("Fensterposition konnte nicht gelesen werden: {error}"))?;
        let width = (rect.right - rect.left).max(1) as u32;
        let height = (rect.bottom - rect.top).max(1) as u32;
        return Ok((rect.left, rect.top, width, height));
    }

    if let Some(raw) = target.monitor_handle {
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let ok = unsafe { GetMonitorInfoW(HMONITOR(raw as *mut c_void), &mut info).as_bool() };
        if !ok {
            return Err("Position des ausgewählten Monitors konnte nicht gelesen werden.".into());
        }
        let rect = info.rcMonitor;
        return Ok((rect.left, rect.top, (rect.right - rect.left).max(1) as u32, (rect.bottom - rect.top).max(1) as u32));
    }

    Ok((target.left, target.top, target.width, target.height))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PointerInput {
    pub phase: String,
    pub x: f64,
    pub y: f64,
    pub pressure: f64,
    #[serde(default)]
    pub tilt_x: f64,
    #[serde(default)]
    pub tilt_y: f64,
    #[serde(default)]
    pub rotation: u32,
    #[serde(default)]
    pub eraser: bool,
    #[serde(default)]
    pub barrel: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point { x: i32, y: i32 }

#[repr(C)]
#[derive(Clone, Copy)]
struct PointerInfo {
    pointer_type: u32,
    pointer_id: u32,
    frame_id: u32,
    pointer_flags: u32,
    source_device: *mut c_void,
    hwnd_target: *mut c_void,
    pixel_location: Point,
    himetric_location: Point,
    pixel_location_raw: Point,
    himetric_location_raw: Point,
    time: u32,
    history_count: u32,
    input_data: i32,
    key_states: u32,
    performance_count: u64,
    button_change_type: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PointerPenInfo {
    pointer_info: PointerInfo,
    pen_flags: u32,
    pen_mask: u32,
    pressure: u32,
    rotation: u32,
    tilt_x: i32,
    tilt_y: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
union PointerTypeUnion { pen_info: PointerPenInfo, padding: [u64; 18] }

#[repr(C)]
#[derive(Clone, Copy)]
struct PointerTypeInfo {
    pointer_type: u32,
    data: PointerTypeUnion,
}

#[link(name = "user32")]
extern "system" {
    fn CreateSyntheticPointerDevice(pointer_type: u32, max_count: u32, feedback_mode: u32) -> *mut c_void;
    fn InjectSyntheticPointerInput(device: *mut c_void, info: *const PointerTypeInfo, count: u32) -> i32;
}

fn ensure_pen_device() -> Option<usize> {
    let mut slot = PEN_DEVICE.lock().ok()?;
    if let Some(device) = *slot { return Some(device); }
    // PT_PEN = 3, POINTER_FEEDBACK_NONE = 3.
    let device = unsafe { CreateSyntheticPointerDevice(3, 1, 3) };
    if device.is_null() { return None; }
    let handle = device as usize;
    *slot = Some(handle);
    Some(handle)
}

fn inject_pen(phase: &str, x: i32, y: i32, input: &PointerInput) -> bool {
    let Some(device) = ensure_pen_device() else { return false; };
    let flags = match phase {
        "down" => 0x0000_0001 | 0x0000_0002 | 0x0000_0004 | 0x0000_2000 | 0x0001_0000,
        "move" => 0x0000_0002 | 0x0000_0004 | 0x0000_2000 | 0x0002_0000,
        "up" => 0x0000_0002 | 0x0000_2000 | 0x0004_0000,
        "cancel" => 0x0008_0000 | 0x0004_0000,
        _ => return false,
    };
    let info = PointerTypeInfo {
        pointer_type: 3, // PT_PEN
        data: PointerTypeUnion {
            pen_info: PointerPenInfo {
                pointer_info: PointerInfo {
                    pointer_type: 3,
                    pointer_id: 1,
                    frame_id: PEN_FRAME.fetch_add(1, Ordering::Relaxed),
                    pointer_flags: flags,
                    source_device: std::ptr::null_mut(),
                    hwnd_target: std::ptr::null_mut(),
                    pixel_location: Point { x, y },
                    himetric_location: Point::default(),
                    pixel_location_raw: Point { x, y },
                    himetric_location_raw: Point::default(),
                    time: 0,
                    history_count: 0,
                    input_data: 0,
                    key_states: 0,
                    performance_count: 0,
                    button_change_type: 0,
                },
                pen_flags: (if input.barrel { 0x0000_0001 } else { 0 })
                    | (if input.eraser { 0x0000_0004 } else { 0 }),
                // Pressure, rotation, tilt X and tilt Y are supplied by the tablet.
                pen_mask: 0x0000_000F,
                pressure: (input.pressure.clamp(0.0, 1.0) * 1024.0).round() as u32,
                rotation: input.rotation.min(359),
                tilt_x: input.tilt_x.clamp(-90.0, 90.0).round() as i32,
                tilt_y: input.tilt_y.clamp(-90.0, 90.0).round() as i32,
            },
        },
    };
    let ok = unsafe { InjectSyntheticPointerInput(device as *mut c_void, &info, 1) != 0 };
    if ok {
        if let Ok(mut point) = LAST_POINT.lock() { *point = (x, y); }
        match phase {
            _ => {}
        }
    }
    ok
}

fn send_mouse(dx: i32, dy: i32, flags: u32) -> Result<(), String> {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let sent = unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) };
    if sent != 1 {
        return Err("Windows hat die simulierte Mausbewegung blockiert.".into());
    }
    Ok(())
}

fn map_normalized_point(x: f64, y: f64, left: i32, top: i32, width: u32, height: u32) -> (i32, i32) {
    let x = x.clamp(0.0, 1.0);
    let y = y.clamp(0.0, 1.0);
    (
        left.saturating_add((x * width.saturating_sub(1) as f64).round() as i32),
        top.saturating_add((y * height.saturating_sub(1) as f64).round() as i32),
    )
}

pub fn inject(input: PointerInput) -> Result<(), String> {
    if !input.x.is_finite() || !input.y.is_finite() || !input.pressure.is_finite() || !input.tilt_x.is_finite() || !input.tilt_y.is_finite() {
        return Err("Ungültige Stiftkoordinaten empfangen.".into());
    }
    let (left, top, width, height) = match current_target_bounds() {
        Ok(bounds) => bounds,
        Err(error) if input.phase == "up" || input.phase == "cancel" => {
            // Always release contact even if the selected window/monitor vanished mid-stroke.
            release();
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    let (px, py) = map_normalized_point(input.x, input.y, left, top, width, height);
    let virtual_left = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let virtual_top = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let virtual_width = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) }.max(1);
    let virtual_height = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) }.max(1);
    let dx = (((px - virtual_left) as f64 / (virtual_width - 1).max(1) as f64) * 65_535.0).round().clamp(0.0, 65_535.0) as i32;
    let dy = (((py - virtual_top) as f64 / (virtual_height - 1).max(1) as f64) * 65_535.0).round().clamp(0.0, 65_535.0) as i32;
    let base = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;

    match input.phase.as_str() {
        "down" => {
            release();
            if inject_pen("down", px, py, &input) {
                ACTIVE_BACKEND.store(2, Ordering::SeqCst);
            } else {
                ACTIVE_BACKEND.store(1, Ordering::SeqCst);
                LEFT_BUTTON_DOWN.store(true, Ordering::SeqCst);
                send_mouse(dx, dy, base | MOUSEEVENTF_LEFTDOWN)?;
            }
        }
        "move" => match ACTIVE_BACKEND.load(Ordering::SeqCst) {
            2 => { if !inject_pen("move", px, py, &input) { return Err("Windows hat die synthetische Stifteingabe abgelehnt.".into()); } }
            _ => send_mouse(dx, dy, base)?,
        },
        "up" | "cancel" => {
            match ACTIVE_BACKEND.swap(0, Ordering::SeqCst) {
                2 => { let _ = inject_pen(input.phase.as_str(), px, py, &input); }
                1 => {
                    if LEFT_BUTTON_DOWN.swap(false, Ordering::SeqCst) {
                        send_mouse(dx, dy, base | MOUSEEVENTF_LEFTUP)?;
                    }
                }
                _ => {}
            }
        }
        _ => return Err("Unbekanntes Eingabeereignis.".into()),
    }
    Ok(())
}

pub fn release() {
    match ACTIVE_BACKEND.swap(0, Ordering::SeqCst) {
        2 => {
            let (x, y) = LAST_POINT.lock().map(|point| *point).unwrap_or((0, 0));
            let _ = inject_pen("up", x, y, &PointerInput::default());
        }
        1 => {
            if LEFT_BUTTON_DOWN.swap(false, Ordering::SeqCst) {
                let _ = send_mouse(0, 0, MOUSEEVENTF_LEFTUP);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod coordinate_tests {
    use super::map_normalized_point;

    #[test]
    fn maps_negative_monitor_origin() {
        assert_eq!(map_normalized_point(0.0, 0.0, -1920, 0, 1920, 1080), (-1920, 0));
        assert_eq!(map_normalized_point(1.0, 1.0, -1920, 0, 1920, 1080), (-1, 1079));
    }

    #[test]
    fn maps_secondary_monitor_right_of_primary() {
        assert_eq!(map_normalized_point(0.0, 0.0, 1920, 0, 2560, 1440), (1920, 0));
        assert_eq!(map_normalized_point(1.0, 1.0, 1920, 0, 2560, 1440), (4479, 1439));
    }

    #[test]
    fn clamps_out_of_range_input() {
        assert_eq!(map_normalized_point(-2.0, 4.0, 100, 200, 400, 300), (100, 499));
    }
}
