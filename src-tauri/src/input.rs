use serde::Deserialize;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEINPUT, MOUSEEVENTF_ABSOLUTE,
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE,
        MOUSEEVENTF_VIRTUALDESK,
    },
    WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN},
};

static LEFT_BUTTON_DOWN: AtomicBool = AtomicBool::new(false);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PointerInput {
    pub phase: String,
    pub x: f64,
    pub y: f64,
    pub pressure: f64,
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
    let width = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1);
    let height = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(1);
    let dx = (x * 65_535.0).round() as i32;
    let dy = (y * 65_535.0).round() as i32;
    let base = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    match input.phase.as_str() {
        "down" => {
            if LEFT_BUTTON_DOWN.swap(true, Ordering::SeqCst) {
                let _ = send_mouse(dx, dy, base);
            } else {
                send_mouse(dx, dy, base | MOUSEEVENTF_LEFTDOWN)?;
            }
        }
        "move" => {
            let _ = (width, height); // Absolute virtual-desktop coordinates are normalized by Windows.
            send_mouse(dx, dy, base)?;
        }
        "up" | "cancel" => release(),
        _ => return Err("Unbekanntes Eingabeereignis.".into()),
    }
    Ok(())
}

pub fn release() {
    if LEFT_BUTTON_DOWN.swap(false, Ordering::SeqCst) {
        let _ = send_mouse(0, 0, MOUSEEVENTF_LEFTUP);
    }
}
