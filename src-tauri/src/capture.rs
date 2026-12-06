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
use windows_capture::{
    capture::{Context, GraphicsCaptureApiHandler},
    encoder::ImageFormat,
    frame::Frame,
    graphics_capture_api::InternalCaptureControl,
    graphics_capture_picker::GraphicsCapturePicker,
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

#[tauri::command]
pub fn capture_snapshot() -> Result<CaptureSnapshot, String> {
    capture_snapshot_inner().map_err(|error| error.to_string())
}

fn capture_snapshot_inner() -> Result<CaptureSnapshot, Box<dyn Error + Send + Sync>> {
    let item = GraphicsCapturePicker::pick_item()?
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::Interrupted, "Auswahl abgebrochen"))?;

    let size = item.size()?;
    let width = size.Width.max(0.0) as u32;
    let height = size.Height.max(0.0) as u32;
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

#[tauri::command]
pub fn start_live_capture(app: AppHandle) -> Result<(), String> {
    let item = GraphicsCapturePicker::pick_item()
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "Auswahl abgebrochen".to_string())?;

    let size = item.size().map_err(|error| error.to_string())?;
    let width = size.Width.max(0.0) as u32;
    let height = size.Height.max(0.0) as u32;
    if width == 0 || height == 0 {
        return Err("Das ausgewählte Aufnahmeziel hat keine gültige Größe.".into());
    }

    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut active = ACTIVE_CAPTURE.lock().map_err(|_| "Capture state lock poisoned")?;
        if active.as_ref().is_some_and(|session| !session.stop.load(Ordering::Relaxed)) {
            return Err("Es läuft bereits eine Bildschirmaufnahme.".into());
        }
        *active = Some(ActiveCapture {
            stop: stop.clone(),
            width,
            height,
            region: None,
        });
    }

    let flags = StreamFlags {
        app: app.clone(),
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

    thread::Builder::new()
        .name("idrawpad-screen-capture".into())
        .spawn(move || {
            let result = StreamCapture::start(settings);
            if let Err(error) = result {
                let _ = app.emit("capture-error", error.to_string());
            }
            stop.store(true, Ordering::Relaxed);
            if let Ok(mut active) = ACTIVE_CAPTURE.lock() {
                if active
                    .as_ref()
                    .is_some_and(|session| Arc::ptr_eq(&session.stop, &stop))
                {
                    *active = None;
                }
            }
            let _ = app.emit("capture-stopped", ());
        })
        .map_err(|error| {
            if let Ok(mut active) = ACTIVE_CAPTURE.lock() {
                *active = None;
            }
            format!("Aufnahme-Thread konnte nicht gestartet werden: {error}")
        })?;

    Ok(())
}

#[tauri::command]
pub fn stop_live_capture() -> Result<(), String> {
    let active = ACTIVE_CAPTURE.lock().map_err(|_| "Capture state lock poisoned")?;
    if let Some(session) = active.as_ref() {
        session.stop.store(true, Ordering::Relaxed);
    }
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
