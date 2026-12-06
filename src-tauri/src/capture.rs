use std::{
    error::Error,
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Serialize;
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureSnapshot {
    pub data_url: String,
    pub width: u32,
    pub height: u32,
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

#[tauri::command]
pub fn capture_snapshot() -> Result<CaptureSnapshot, String> {
    capture_snapshot_inner().map_err(|error| error.to_string())
}

fn capture_snapshot_inner() -> Result<CaptureSnapshot, Box<dyn Error + Send + Sync>> {
    // The Windows picker asks the user to explicitly choose a display or window.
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

    // Capture::start returns after the first frame because the handler stops itself.
    SnapshotCapture::start(settings)
        .map_err(|error| std::io::Error::other(format!("Windows Graphics Capture konnte nicht gestartet werden: {error}")))?;

    let bytes = fs::read(&output_path)?;
    let _ = fs::remove_file(&output_path);

    Ok(CaptureSnapshot {
        data_url: format!("data:image/png;base64,{}", STANDARD.encode(bytes)),
        width,
        height,
    })
}
