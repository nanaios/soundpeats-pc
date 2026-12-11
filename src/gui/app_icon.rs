//! App icon, drawn in code: two stem earbuds on a rounded square in Windows blue. Shapes are
//! signed distance fields, so edges are anti-aliased at any size.
//!
//! The window icon is drawn at start-up. The exe icon (`assets/app.ico`, embedded by
//! `build.rs` and also used by the installer) is the same drawing at several sizes; the test
//! below keeps it in step: `SOUNDPEATS_WRITE_ICON=1 cargo test app_ico` writes it again.

use eframe::egui::IconData;

/// The shapes below are laid out on a square of this many units.
const UNITS: f32 = 64.0;
const BACKGROUND: [f32; 3] = [0.0, 103.0, 192.0]; // #0067C0
/// Sizes in `assets/app.ico` (Windows picks one by DPI and view).
#[cfg(test)]
const ICO_SIZES: &[usize] = &[16, 20, 24, 32, 40, 48, 64, 256];

pub fn icon() -> IconData {
    IconData { rgba: rgba(64), width: 64, height: 64 }
}

/// The icon at `size` × `size` pixels, RGBA, top row first.
pub fn rgba(size: usize) -> Vec<u8> {
    let scale = UNITS / size as f32; // units per pixel
    let cover = |d: f32| coverage(d / scale);
    let mut rgba = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let (px, py) = ((x as f32 + 0.5) * scale, (y as f32 + 0.5) * scale);
            let square = cover(rounded_rect(px, py, 32.0, 32.0, 30.0, 30.0, 14.0));
            // Head with the nozzle cut out (towards the middle), and a stem on the outer side.
            let bud = |cx: f32, side: f32| {
                let head = circle(px, py, cx, 25.0, 9.5).max(-circle(px, py, cx - side * 3.0, 25.0, 3.2));
                let stem = rounded_rect(px, py, cx + side * 5.0, 39.0, 3.6, 13.0, 3.6);
                head.min(stem)
            };
            let buds = cover(bud(22.0, -1.0).min(bud(42.0, 1.0)));
            for c in BACKGROUND {
                rgba.push((c + (255.0 - c) * buds).round() as u8);
            }
            rgba.push((square * 255.0).round() as u8);
        }
    }
    rgba
}

/// The icon as a Windows `.ico` file: one 32-bit bitmap per size in [`ICO_SIZES`].
#[cfg(test)]
pub fn ico() -> Vec<u8> {
    let images: Vec<Vec<u8>> = ICO_SIZES.iter().map(|&s| ico_bitmap(s)).collect();
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]); // reserved, type 1 = icon
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len();
    for (&size, image) in ICO_SIZES.iter().zip(&images) {
        let side = if size >= 256 { 0 } else { size as u8 }; // 0 means 256
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(image.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += image.len();
    }
    for image in images {
        out.extend_from_slice(&image);
    }
    out
}

/// One icon image: BITMAPINFOHEADER, BGRA rows bottom-up, then the 1-bit mask (set where the
/// pixel is fully transparent, for programs that ignore the alpha channel).
#[cfg(test)]
fn ico_bitmap(size: usize) -> Vec<u8> {
    let rgba = rgba(size);
    let mask_row = size.div_ceil(32) * 4;
    let mut out = Vec::with_capacity(40 + size * size * 4 + mask_row * size);
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&(2 * size as i32).to_le_bytes()); // color + mask
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]); // BI_RGB, image size, resolution, palette: all 0
    for row in rgba.chunks(size * 4).rev() {
        for p in row.chunks(4) {
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    for row in rgba.chunks(size * 4).rev() {
        let mut bits = vec![0u8; mask_row];
        for (x, p) in row.chunks(4).enumerate() {
            if p[3] == 0 {
                bits[x / 8] |= 0x80 >> (x % 8);
            }
        }
        out.extend_from_slice(&bits);
    }
    out
}

/// Signed distance to a circle.
fn circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r
}

/// Signed distance to a rectangle with rounded corners (`hw`/`hh`: half width/height).
fn rounded_rect(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hw - r);
    let qy = (py - cy).abs() - (hh - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

/// Pixel coverage of a shape from its signed distance (in pixels) at the pixel center.
fn coverage(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn app_ico_is_current() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join("app.ico");
        let ico = super::ico();
        if std::env::var_os("SOUNDPEATS_WRITE_ICON").is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &ico).unwrap();
        }
        let on_disk = std::fs::read(&path).expect("assets/app.ico is missing (SOUNDPEATS_WRITE_ICON=1 cargo test app_ico)");
        assert!(on_disk == ico, "assets/app.ico is out of date (SOUNDPEATS_WRITE_ICON=1 cargo test app_ico)");
    }
}
