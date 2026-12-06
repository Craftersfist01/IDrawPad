fn main() {
    // Keep Windows builds self-contained until the final branded icon is added.
    // Tauri's Windows resource compiler requires a valid ICO file at build time.
    let icon_dir = std::path::Path::new("icons");
    std::fs::create_dir_all(icon_dir).expect("create icon directory");
    let icon_path = icon_dir.join("icon.ico");
    if !icon_path.exists() {
        let mut ico = Vec::with_capacity(4286);
        ico.extend_from_slice(&[0, 0, 1, 0, 1, 0]); // ICONDIR
        ico.extend_from_slice(&[32, 32, 0, 0, 1, 0, 32, 0]); // ICONDIRENTRY
        ico.extend_from_slice(&(4264u32).to_le_bytes());
        ico.extend_from_slice(&(22u32).to_le_bytes());
        ico.extend_from_slice(&(40u32).to_le_bytes()); // BITMAPINFOHEADER
        ico.extend_from_slice(&(32i32).to_le_bytes());
        ico.extend_from_slice(&(64i32).to_le_bytes()); // XOR + AND masks
        ico.extend_from_slice(&(1u16).to_le_bytes());
        ico.extend_from_slice(&(32u16).to_le_bytes());
        ico.extend_from_slice(&(0u32).to_le_bytes());
        ico.extend_from_slice(&(4096u32).to_le_bytes());
        ico.extend_from_slice(&(0i32).to_le_bytes());
        ico.extend_from_slice(&(0i32).to_le_bytes());
        ico.extend_from_slice(&(0u32).to_le_bytes());
        ico.extend_from_slice(&(0u32).to_le_bytes());
        for _ in 0..(32 * 32) {
            ico.extend_from_slice(&[125, 231, 169, 255]); // BGRA
        }
        ico.resize(4286, 0); // 1-bit transparency mask, row-aligned
        std::fs::write(&icon_path, ico).expect("write fallback Windows icon");
    }
    tauri_build::build()
}
