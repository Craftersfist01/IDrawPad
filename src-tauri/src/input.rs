use serde::Deserialize;
use std::{
    ffi::c_void,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering},
        Mutex,
    },
};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEINPUT, MOUSEEVENTF_ABSOLUTE,
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE,
        MOUSEEVENTF_VIRTUALDESK,
    },
    WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    },
};

static LEFT_BUTTON_DOWN: AtomicBool = AtomicBool::new(false);
static PEN_DOWN: AtomicBool = AtomicBool::new(false);
static ACTIVE_BACKEND: AtomicU8 = AtomicU8::new(0);
static PEN_FRAME: AtomicU32 = AtomicU32::new(1);
static PEN_DEVICE: Mutex<Option<usize>> = Mutex::new(None);
static LAST_POINT: Mutex<(i32, i32)> = Mutex::new((0, 0));

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PointerInput {
    pub phase: String,
    pub x: f64,
    pub y: f64,
    pub pressure: f64,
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
union PointerTypeUnion { pen_info: PointerPenInfo }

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

fn inject_pen(phase: &str, x: i32, y: i32, pressure: f64) -> bool {
    let Some(device) = ensure_pen_device() else { return false; };
    let flags = match phase {
        "down" => 0x0000_0001 | 0x0000_0002 | 0x0000_0004 | 0x0000_2000 | 0x0001_0000,
        "move" => 0x0000_0002 | 0x0000_0004 | 0x0000_2000 | 0x0002_0000,
        "up" => 0x0000_0002 | 0x0000_2000 | 0x0004_0000,
        "cancel" => 0x0000_8000 | 0x0004_0000,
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
                pen_flags: 0,
                pen_mask: 0x0000_0001, // PEN_MASK_PRESSURE
                pressure: (pressure.clamp(0.0, 1.0) * 1024.0).round() as u32,
                rotation: 0,
                tilt_x: 0,
                tilt_y: 0,
            },
        },
    };
    let ok = unsafe { InjectSyntheticPointerInput(device as *mut c_void, &info, 1) != 0 };
    if ok {
        if let Ok(mut point) = LAST_POINT.lock() { *point = (x, y); }
        match phase {
            "down" => PEN_DOWN.store(true, Ordering::SeqCst),
            "up" | "cancel" => PEN_DOWN.store(false, Ordering::SeqCst),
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

pub fn inject(input: PointerInput) -> Result<(), String> {
    if !input.x.is_finite() || !input.y.is_finite() || !input.pressure.is_finite() {
        return Err("Ungültige Stiftkoordinaten empfangen.".into());
    }
    let x = input.x.clamp(0.0, 1.0);
    let y = input.y.clamp(0.0, 1.0);
    let width = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) }.max(1);
    let height = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) }.max(1);
    let px = (x * (width - 1) as f64).round() as i32;
    let py = (y * (height - 1) as f64).round() as i32;
    let dx = (x * 65_535.0).round() as i32;
    let dy = (y * 65_535.0).round() as i32;
    let base = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;

    match input.phase.as_str() {
        "down" => {
            release();
            if inject_pen("down", px, py, input.pressure) {
                ACTIVE_BACKEND.store(2, Ordering::SeqCst);
            } else {
                ACTIVE_BACKEND.store(1, Ordering::SeqCst);
                LEFT_BUTTON_DOWN.store(true, Ordering::SeqCst);
                send_mouse(dx, dy, base | MOUSEEVENTF_LEFTDOWN)?;
            }
        }
        "move" => match ACTIVE_BACKEND.load(Ordering::SeqCst) {
            2 => { if !inject_pen("move", px, py, input.pressure) { return Err("Windows hat die synthetische Stifteingabe abgelehnt.".into()); } }
            _ => send_mouse(dx, dy, base)?,
        },
        "up" | "cancel" => {
            match ACTIVE_BACKEND.swap(0, Ordering::SeqCst) {
                2 => { let _ = inject_pen(input.phase.as_str(), px, py, input.pressure); }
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
            let _ = inject_pen("up", x, y, 0.0);
        }
        1 => {
            if LEFT_BUTTON_DOWN.swap(false, Ordering::SeqCst) {
                let _ = send_mouse(0, 0, MOUSEEVENTF_LEFTUP);
            }
        }
        _ => {}
    }
}
