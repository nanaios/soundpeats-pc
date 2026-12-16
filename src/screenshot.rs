//! Debug aid: `SOUNDPEATS_SCREENSHOT=<file.png>` makes the GUI save one picture of its window
//! once the earbuds' state has been read, then quit. Lets the layout be checked without
//! looking at the screen. The PNG is written uncompressed (no extra crate needed).

use std::io::{self, Write};
use std::path::Path;

use eframe::egui::ColorImage;

pub fn save_png(path: &Path, image: &ColorImage) -> io::Result<()> {
    let [w, h] = image.resolution();
    // Raw scanlines: filter byte 0, then RGBA.
    let mut raw = Vec::with_capacity(h * (1 + w * 4));
    for row in image.pixels().chunks(w) {
        raw.push(0);
        for p in row {
            raw.extend_from_slice(&p.to_array());
        }
    }
    // zlib stream with stored (uncompressed) deflate blocks.
    let mut z = vec![0x78, 0x01];
    let mut blocks = raw.chunks(65535).peekable();
    while let Some(b) = blocks.next() {
        z.push(u8::from(blocks.peek().is_none()));
        z.extend_from_slice(&(b.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(b.len() as u16)).to_le_bytes());
        z.extend_from_slice(b);
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8 bit, RGBA

    let mut out = std::fs::File::create(path)?;
    out.write_all(b"\x89PNG\r\n\x1a\n")?;
    for (kind, data) in [(b"IHDR", &ihdr), (b"IDAT", &z), (b"IEND", &Vec::new())] {
        out.write_all(&(data.len() as u32).to_be_bytes())?;
        let mut c = kind.to_vec();
        c.extend_from_slice(data);
        out.write_all(&c)?;
        out.write_all(&crc32(&c).to_be_bytes())?;
    }
    Ok(())
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &x in data {
        crc ^= x as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}
