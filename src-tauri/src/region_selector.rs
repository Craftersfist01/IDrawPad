use std::{
    ffi::c_void,
    mem::zeroed,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Mutex,
    },
    thread::JoinHandle,
};

use tauri::{AppHandle, Emitter};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{
        BeginPaint, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect, FrameRect,
        InvalidateRect, SetBkMode, SetTextColor, UpdateWindow, DT_CENTER, DT_SINGLELINE,
        DT_VCENTER, PAINTSTRUCT, TRANSPARENT,
    },
    System::Threading::GetCurrentThreadId,
    UI::{
        HiDpi::SetThreadDpiAwarenessContext,
        Input::KeyboardAndMouse::{
            RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, UnregisterHotKey, MOD_NOREPEAT,
            VK_ESCAPE, VK_F6,
        },
        WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
            GetMessageW, GetSystemMetrics, LoadCursorW, PeekMessageW, PostThreadMessageW,
            RegisterClassW, SetCursor, SetForegroundWindow, SetLayeredWindowAttributes,
            SetWindowDisplayAffinity, ShowWindow, TranslateMessage, UnregisterClassW, CS_HREDRAW,
            CS_VREDRAW, GWLP_USERDATA, IDC_CROSS, LWA_ALPHA, LWA_COLORKEY, MSG, PM_NOREMOVE,
            SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOW,
            WDA_EXCLUDEFROMCAPTURE, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
            WM_MOUSEMOVE, WM_NCCREATE, WM_PAINT, WM_QUIT, WNDCLASSW, WS_EX_LAYERED,
            WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        },
    },
};

const HOTKEY_ID: i32 = 0x1D06;
const HOLE_COLOR: u32 = 0x00FF00FF;
const DIM_ALPHA: u8 = 166;
static HOTKEY_THREAD_ID: AtomicU32 = AtomicU32::new(0);
static HOTKEY_STOP: AtomicBool = AtomicBool::new(false);
static HOTKEY_THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

struct DpiAwarenessGuard(*mut c_void);

impl Drop for DpiAwarenessGuard {
    fn drop(&mut self) {
        unsafe {
            SetThreadDpiAwarenessContext(self.0);
        }
    }
}

#[derive(Clone, Copy)]
pub struct ScreenBounds {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy)]
pub struct ScreenRect {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

struct SelectorState {
    desktop_left: i32,
    desktop_top: i32,
    target: ScreenBounds,
    start: Option<(i32, i32)>,
    current: (i32, i32),
    selected: Option<ScreenRect>,
    too_small: bool,
    message_loop_active: bool,
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn state_from_window(hwnd: HWND) -> Option<&'static mut SelectorState> {
    let pointer =
        windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_USERDATA)
            as *mut SelectorState;
    pointer.as_mut()
}

unsafe extern "system" fn overlay_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_NCCREATE => {
            let create =
                &*(lparam as *const windows_sys::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
            windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                create.lpCreateParams as isize,
            );
            1
        }
        WM_LBUTTONDOWN => {
            if let Some(state) = state_from_window(hwnd) {
                let mut point: POINT = zeroed();
                GetCursorPos(&mut point);
                let x = point.x;
                let y = point.y;
                let right = state.target.left.saturating_add(state.target.width as i32);
                let bottom = state.target.top.saturating_add(state.target.height as i32);
                if x >= state.target.left && x < right && y >= state.target.top && y < bottom {
                    state.start = Some((x, y));
                    state.current = (x, y);
                    state.selected = None;
                    SetCapture(hwnd);
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
            0
        }
        WM_MOUSEMOVE => {
            if let Some(state) = state_from_window(hwnd) {
                if state.start.is_some() {
                    let mut point: POINT = zeroed();
                    GetCursorPos(&mut point);
                    state.current = (
                        point.x.clamp(
                            state.target.left,
                            state.target.left.saturating_add(state.target.width as i32),
                        ),
                        point.y.clamp(
                            state.target.top,
                            state.target.top.saturating_add(state.target.height as i32),
                        ),
                    );
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
            0
        }
        WM_LBUTTONUP => {
            if let Some(state) = state_from_window(hwnd) {
                if let Some((start_x, start_y)) = state.start.take() {
                    let mut point: POINT = zeroed();
                    GetCursorPos(&mut point);
                    let x = point.x.clamp(
                        state.target.left,
                        state.target.left.saturating_add(state.target.width as i32),
                    );
                    let y = point.y.clamp(
                        state.target.top,
                        state.target.top.saturating_add(state.target.height as i32),
                    );
                    let left = start_x.min(x);
                    let top = start_y.min(y);
                    let width = start_x.abs_diff(x);
                    let height = start_y.abs_diff(y);
                    if width >= 8 && height >= 8 {
                        state.selected = Some(ScreenRect {
                            left,
                            top,
                            width,
                            height,
                        });
                    } else {
                        state.too_small = true;
                    }
                    ReleaseCapture();
                    DestroyWindow(hwnd);
                }
            }
            0
        }
        WM_KEYDOWN if wparam as u16 == VK_ESCAPE => {
            DestroyWindow(hwnd);
            0
        }
        WM_PAINT => {
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            if !dc.is_null() {
                if let Some(state) = state_from_window(hwnd) {
                    let desktop_width = GetSystemMetrics(SM_CXVIRTUALSCREEN);
                    let desktop_height = GetSystemMetrics(SM_CYVIRTUALSCREEN);
                    let full = RECT {
                        left: 0,
                        top: 0,
                        right: desktop_width,
                        bottom: desktop_height,
                    };
                    let dim = CreateSolidBrush(0x00000000);
                    FillRect(dc, &full, dim);
                    DeleteObject(dim);

                    let instructions =
                        wide("Bereich auswählen · Ziehen mit linker Maustaste · ESC abbrechen");
                    let mut instruction_rect = RECT {
                        left: 0,
                        top: 18,
                        right: desktop_width,
                        bottom: 52,
                    };
                    SetBkMode(dc, TRANSPARENT as i32);
                    SetTextColor(dc, 0x00FFFFFF);
                    DrawTextW(
                        dc,
                        instructions.as_ptr(),
                        instructions.len() as i32 - 1,
                        &mut instruction_rect,
                        DT_CENTER | DT_SINGLELINE | DT_VCENTER,
                    );

                    if let Some((start_x, start_y)) = state.start {
                        let left = start_x.min(state.current.0) - state.desktop_left;
                        let top = start_y.min(state.current.1) - state.desktop_top;
                        let right = start_x.max(state.current.0) - state.desktop_left;
                        let bottom = start_y.max(state.current.1) - state.desktop_top;
                        let selection = RECT {
                            left,
                            top,
                            right,
                            bottom,
                        };
                        let hole = CreateSolidBrush(HOLE_COLOR);
                        FillRect(dc, &selection, hole);
                        DeleteObject(hole);
                        let border = CreateSolidBrush(0x00B1F27B);
                        FrameRect(dc, &selection, border);
                        DeleteObject(border);

                        let label = wide(&format!(
                            "{} × {} px",
                            selection.right - selection.left,
                            selection.bottom - selection.top
                        ));
                        let label_width = 144;
                        let label_left = ((selection.left + selection.right) / 2 - label_width / 2)
                            .clamp(4, (desktop_width - label_width - 4).max(4));
                        let label_top = if selection.bottom + 38 <= desktop_height {
                            selection.bottom + 8
                        } else {
                            (selection.top - 34).max(4)
                        };
                        let mut label_rect = RECT {
                            left: label_left,
                            top: label_top,
                            right: label_left + label_width,
                            bottom: label_top + 26,
                        };
                        let label_background = CreateSolidBrush(0x00151515);
                        FillRect(dc, &label_rect, label_background);
                        DeleteObject(label_background);
                        SetTextColor(dc, 0x00B1F27B);
                        DrawTextW(
                            dc,
                            label.as_ptr(),
                            label.len() as i32 - 1,
                            &mut label_rect,
                            DT_CENTER | DT_SINGLELINE | DT_VCENTER,
                        );
                    }
                }
                EndPaint(hwnd, &paint);
            }
            0
        }
        WM_DESTROY => {
            if state_from_window(hwnd).is_some_and(|state| state.message_loop_active) {
                windows_sys::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
            }
            0
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

pub fn select_region(target: ScreenBounds) -> Result<Option<ScreenRect>, String> {
    if target.width < 8 || target.height < 8 {
        return Err("Das Aufnahmeziel hat keine gültige Größe.".into());
    }
    unsafe {
        let previous_dpi_context = SetThreadDpiAwarenessContext(-4isize as _);
        if previous_dpi_context.is_null() {
            return Err(
                "Windows konnte die DPI-bewusste Bildschirmkoordinate nicht aktivieren.".into(),
            );
        }
        let _dpi_guard = DpiAwarenessGuard(previous_dpi_context);
        let desktop_left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let desktop_top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let desktop_width = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let desktop_height = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if desktop_width <= 0 || desktop_height <= 0 {
            return Err("Die Bildschirmgrenzen konnten nicht ermittelt werden.".into());
        }

        let mut state = SelectorState {
            desktop_left,
            desktop_top,
            target,
            start: None,
            current: (0, 0),
            selected: None,
            too_small: false,
            message_loop_active: false,
        };
        let class_name = wide("IDrawPadRegionSelector");
        let mut class: WNDCLASSW = zeroed();
        class.lpfnWndProc = Some(overlay_proc);
        class.hInstance =
            windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
        class.lpszClassName = class_name.as_ptr();
        class.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_CROSS);
        class.style = CS_HREDRAW | CS_VREDRAW;
        if RegisterClassW(&class) == 0 {
            return Err("Das Auswahl-Overlay konnte nicht registriert werden.".into());
        }

        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            wide("IDrawPad – Bereich auswählen").as_ptr(),
            WS_POPUP,
            desktop_left,
            desktop_top,
            desktop_width,
            desktop_height,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            class.hInstance,
            (&mut state as *mut SelectorState).cast::<c_void>(),
        );
        if hwnd.is_null() {
            UnregisterClassW(class_name.as_ptr(), class.hInstance);
            return Err("Das Auswahl-Overlay konnte nicht erstellt werden.".into());
        }
        if SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) == 0 {
            DestroyWindow(hwnd);
            UnregisterClassW(class_name.as_ptr(), class.hInstance);
            return Err(
                "Windows kann das Auswahl-Overlay nicht von der Bildschirmaufnahme ausschließen."
                    .into(),
            );
        }
        if SetLayeredWindowAttributes(hwnd, HOLE_COLOR, DIM_ALPHA, LWA_ALPHA | LWA_COLORKEY) == 0 {
            DestroyWindow(hwnd);
            UnregisterClassW(class_name.as_ptr(), class.hInstance);
            return Err(
                "Die Abdunklung für das Auswahl-Overlay konnte nicht eingerichtet werden.".into(),
            );
        }
        state.message_loop_active = true;
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_CROSS));
        UpdateWindow(hwnd);

        let mut message: MSG = zeroed();
        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        DestroyWindow(hwnd);
        UnregisterClassW(class_name.as_ptr(), class.hInstance);
        if state.too_small {
            return Err(
                "Der ausgewählte Bereich ist zu klein. Wähle mindestens 8 × 8 Pixel.".into(),
            );
        }
        Ok(state.selected)
    }
}

pub fn start_hotkey(app: AppHandle) -> Result<(), String> {
    HOTKEY_STOP.store(false, Ordering::SeqCst);
    let thread = std::thread::Builder::new()
        .name("idrawpad-region-hotkey".into())
        .spawn(move || unsafe {
            let mut message: MSG = zeroed();
            PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
            HOTKEY_THREAD_ID.store(GetCurrentThreadId(), Ordering::SeqCst);
            if HOTKEY_STOP.load(Ordering::SeqCst) {
                HOTKEY_THREAD_ID.store(0, Ordering::SeqCst);
                return;
            }
            if RegisterHotKey(std::ptr::null_mut(), HOTKEY_ID, MOD_NOREPEAT, VK_F6 as u32) == 0 {
                let _ = app.emit(
                    "region-hotkey-error",
                    "F6 konnte nicht registriert werden. Prüfe, ob eine andere Anwendung den Hotkey belegt.",
                );
                HOTKEY_THREAD_ID.store(0, Ordering::SeqCst);
                return;
            }
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                if message.message == WM_QUIT {
                    break;
                }
                if message.message == windows_sys::Win32::UI::WindowsAndMessaging::WM_HOTKEY
                    && message.wParam as i32 == HOTKEY_ID
                {
                    let _ = app.emit("region-hotkey", ());
                }
            }
            UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
            HOTKEY_THREAD_ID.store(0, Ordering::SeqCst);
        })
        .map_err(|error| format!("F6-Hotkey konnte nicht gestartet werden: {error}"))?;
    *HOTKEY_THREAD
        .lock()
        .map_err(|_| "F6-Hotkey-Status ist nicht verfügbar.".to_string())? = Some(thread);
    Ok(())
}

pub fn stop_hotkey() -> Result<(), String> {
    HOTKEY_STOP.store(true, Ordering::SeqCst);
    let thread_id = HOTKEY_THREAD_ID.swap(0, Ordering::SeqCst);
    if thread_id != 0 {
        if unsafe { PostThreadMessageW(thread_id, WM_QUIT, 0, 0) } == 0 {
            return Err("F6-Hotkey-Thread konnte beim Beenden nicht gestoppt werden.".into());
        }
    }
    if let Some(thread) = HOTKEY_THREAD
        .lock()
        .map_err(|_| "F6-Hotkey-Status ist nicht verfügbar.".to_string())?
        .take()
    {
        thread
            .join()
            .map_err(|_| "F6-Hotkey-Thread wurde unerwartet beendet.".to_string())?;
    }
    Ok(())
}
