//! The app icon and the earbud shown in the app, drawn in code from the same shape: a stem
//! earbud with its ear tip. Shapes are signed distance fields, so edges are anti-aliased at
//! any size; below about 32 px a plainer, upright version is drawn.
//!
//! `assets/app.ico` holds the icon at several sizes. `build.rs` embeds it in the exe, where
//! Explorer, the shortcuts and the window (see [`set_window_icon`]) take it from, and the
//! installer uses it too. The test below keeps it in step with the drawing:
//! `SOUNDPEATS_WRITE_ICON=1 cargo test app_ico` writes it again.

use eframe::egui;
#[cfg(windows)]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// The shapes below are laid out on a square of this many units.
const UNITS: f32 = 64.0;
/// Sizes in `assets/app.ico` (Windows picks one by DPI and view).
#[cfg(test)]
const ICO_SIZES: &[usize] = &[16, 20, 24, 32, 40, 48, 64, 256];

type Point = (f32, f32);
type Rgb = [f32; 3];

const BLUE: [Rgb; 2] = [[56.0, 163.0, 255.0], [27.0, 72.0, 214.0]];
const BODY: [Rgb; 2] = [[255.0, 255.0, 255.0], [223.0, 234.0, 255.0]];
const TIP: Rgb = [169.0, 208.0, 255.0];
const SLOT: Rgb = [37.0, 99.0, 230.0];

/// The app icon at `size` × `size` pixels, RGBA, top row first.
pub fn rgba(size: usize) -> Vec<u8> {
    draw(size, |p, small, px| {
        let plate = rounded_rect(p, (32.0, 32.0), 30.0, 14.0);
        let background = mix(BLUE, (p.0 + p.1 - 4.0) / 120.0);
        let bud = if small { Earbud::at(p, (32.0, 22.5), 1.35, 0.0) } else { Earbud::at(p, (33.5, 23.0), 1.36, 12.0) };
        px.fill(plate, background);
        px.fill(bud.tip, TIP);
        if !small {
            px.fill(bud.body - 1.5, background);
        }
        px.fill(bud.body, mix(BODY, (p.1 - 2.0) / 60.0));
        if !small {
            px.fill(bud.slot, SLOT);
        }
    })
}

/// The earbud alone, white on transparent (to be tinted), with a fainter ear tip. The right
/// earbud points its tip to the left, as in the icon; the left one is its mirror image.
pub fn earbud_rgba(size: usize, left: bool) -> Vec<u8> {
    const WHITE: Rgb = [255.0; 3];
    draw(size, |p, small, px| {
        let p = if left { (UNITS - p.0, p.1) } else { p };
        let bud = if small { Earbud::at(p, (36.0, 19.0), 1.6, 0.0) } else { Earbud::at(p, (38.0, 21.5), 1.5, 12.0) };
        px.fill(bud.tip, WHITE);
        px.alpha *= 0.55;
        px.cut(bud.body - 2.0);
        px.fill(bud.body, WHITE);
        if !small {
            px.cut(bud.slot);
        }
    })
}

/// The texture for `rgba` drawn exactly `size` points large, made once per size.
pub fn texture(ctx: &egui::Context, name: &str, size: f32, rgba: impl Fn(usize) -> Vec<u8>) -> egui::TextureHandle {
    let pixels = (size * ctx.pixels_per_point()).round().max(1.0) as usize;
    let id = egui::Id::unique(("drawing", name, pixels));
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([pixels, pixels], &rgba(pixels));
    let t = ctx.load_texture(format!("{name}-{pixels}"), image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// Gives the window the exe's icon in the two sizes Windows asks for. eframe would scale one
/// picture down instead, which blurs the small one in the title bar.
#[cfg(windows)]
pub fn set_window_icon(window: &impl HasWindowHandle) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows::Win32::UI::WindowsAndMessaging::{
        ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, SM_CXICON, SM_CXSMICON, SendMessageW, WM_SETICON,
    };
    use windows::core::PCWSTR;

    let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|h| h.as_raw()) else { return };
    let hwnd = HWND(handle.hwnd.get() as *mut _);
    // SAFETY: plain Win32 calls on our own window. The icons stay loaded until the app ends,
    // as WM_SETICON requires.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let dpi = GetDpiForWindow(hwnd);
        for (kind, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
            let size = GetSystemMetricsForDpi(metric, dpi);
            // 1: the icon's number in build.rs.
            if let Ok(icon) = LoadImageW(Some(module.into()), PCWSTR(1 as _), IMAGE_ICON, size, size, LR_DEFAULTCOLOR) {
                SendMessageW(hwnd, WM_SETICON, Some(WPARAM(kind as usize)), Some(LPARAM(icon.0 as isize)));
            }
        }
    }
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
/// pixel is fully transparent, for programs that ignore the alpha channel). Also what
/// `CreateIconFromResourceEx` takes, for an icon of any size drawn on the spot (`tray.rs`).
pub fn ico_bitmap(size: usize) -> Vec<u8> {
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

/// Color and opacity of one pixel while shapes are painted over each other.
struct Pixel {
    color: Rgb,
    alpha: f32,
    /// Units per pixel.
    scale: f32,
}

impl Pixel {
    /// Pixel coverage of a shape from its signed distance (in units) at the pixel center.
    fn coverage(&self, d: f32) -> f32 {
        (0.5 - d / self.scale).clamp(0.0, 1.0)
    }

    fn fill(&mut self, d: f32, color: Rgb) {
        let k = self.coverage(d);
        let alpha = k + self.alpha * (1.0 - k);
        if alpha > 0.0 {
            for (c, new) in self.color.iter_mut().zip(color) {
                *c = (new * k + *c * self.alpha * (1.0 - k)) / alpha;
            }
        }
        self.alpha = alpha;
    }

    /// Makes the shape transparent.
    fn cut(&mut self, d: f32) {
        self.alpha *= 1.0 - self.coverage(d);
    }
}

/// Runs `paint(point in units, small, pixel)` for every pixel.
fn draw(size: usize, paint: impl Fn(Point, bool, &mut Pixel)) -> Vec<u8> {
    let scale = UNITS / size as f32;
    let small = size <= 33;
    let mut rgba = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let mut px = Pixel { color: [0.0; 3], alpha: 0.0, scale };
            paint(((x as f32 + 0.5) * scale, (y as f32 + 0.5) * scale), small, &mut px);
            rgba.extend(px.color.map(|c| c.round() as u8));
            rgba.push((px.alpha * 255.0).round() as u8);
        }
    }
    rgba
}

/// Signed distances to the parts of a stem earbud seen from the side.
struct Earbud {
    /// Head and stem.
    body: f32,
    tip: f32,
    /// Microphone slot on the stem.
    slot: f32,
}

impl Earbud {
    /// `center` of the head, `scale` (1 = head radius of 10 units) and clockwise tilt.
    fn at(p: Point, center: Point, scale: f32, degrees: f32) -> Earbud {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (x, y) = ((p.0 - center.0) / scale, (p.1 - center.1) / scale);
        let q = (x * cos + y * sin, y * cos - x * sin);
        let head = (q.0.powi(2) + (q.1 * 1.04).powi(2)).sqrt() - 10.0;
        let stem = capsule(q, (4.8, -1.0), (5.6, 21.5), 5.0, 4.4);
        // A dome across the nozzle, which points up and away from the stem.
        let tip = capsule(q, (-11.83, -0.94), (-9.38, -7.27), 4.6, 4.6);
        let slot = capsule(q, (5.4, 6.0), (5.6, 12.5), 1.2, 1.2);
        Earbud { body: smooth_min(head, stem, 3.5) * scale, tip: tip * scale, slot: slot * scale }
    }
}

/// Signed distance to a square with rounded corners (`half`: half its side).
fn rounded_rect(p: Point, center: Point, half: f32, radius: f32) -> f32 {
    let x = (p.0 - center.0).abs() - half + radius;
    let y = (p.1 - center.1).abs() - half + radius;
    (x.max(0.0).powi(2) + y.max(0.0).powi(2)).sqrt() + x.max(y).min(0.0) - radius
}

/// Signed distance to a thick line whose radius goes from `ra` at `a` to `rb` at `b`.
fn capsule(p: Point, a: Point, b: Point, ra: f32, rb: f32) -> f32 {
    let (d, q) = ((b.0 - a.0, b.1 - a.1), (p.0 - a.0, p.1 - a.1));
    let t = ((q.0 * d.0 + q.1 * d.1) / (d.0 * d.0 + d.1 * d.1)).clamp(0.0, 1.0);
    ((q.0 - d.0 * t).powi(2) + (q.1 - d.1 * t).powi(2)).sqrt() - (ra + (rb - ra) * t)
}

/// Union of two shapes with the corner between them rounded off.
fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}

fn mix([a, b]: [Rgb; 2], t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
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
