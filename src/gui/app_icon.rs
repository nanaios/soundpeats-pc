//! Window and taskbar icon, drawn at start-up so no image file is needed: two stem earbuds
//! on a rounded square in Windows blue. Shapes are signed distance fields, so edges are
//! anti-aliased.

use eframe::egui::IconData;

const SIZE: usize = 64;
const BACKGROUND: [f32; 3] = [0.0, 103.0, 192.0]; // #0067C0

pub fn icon() -> IconData {
    let mut rgba = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let square = coverage(rounded_rect(px, py, 32.0, 32.0, 30.0, 30.0, 14.0));
            // Head with the nozzle cut out (towards the middle), and a stem on the outer side.
            let bud = |cx: f32, side: f32| {
                let head = circle(px, py, cx, 25.0, 9.5).max(-circle(px, py, cx - side * 3.0, 25.0, 3.2));
                let stem = rounded_rect(px, py, cx + side * 5.0, 39.0, 3.6, 13.0, 3.6);
                head.min(stem)
            };
            let buds = coverage(bud(22.0, -1.0).min(bud(42.0, 1.0)));
            for c in BACKGROUND {
                rgba.push((c + (255.0 - c) * buds).round() as u8);
            }
            rgba.push((square * 255.0).round() as u8);
        }
    }
    IconData { rgba, width: SIZE as u32, height: SIZE as u32 }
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

/// Pixel coverage of a shape from its signed distance at the pixel center.
fn coverage(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}
