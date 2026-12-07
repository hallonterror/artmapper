//! PNG export, rendered a band at a time so even a 600 DPI poster needs
//! only a few megabytes of pixels in memory.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use png::{PixelDimensions, Unit};

use super::px_per_mm;
use crate::render::{Painter, pixel_size};
use crate::scene::Scene;
use crate::style::Style;

/// Rows rendered at a time.
const STRIP_ROWS: u32 = 256;

pub fn write(scene: &Scene, style: &Style, dpi: u32, path: &Path) -> Result<(), String> {
    let scale = px_per_mm(dpi);
    let (width, height) = pixel_size(scene, scale);
    let painter = Painter::new(scene, style);

    let file = File::create(path).map_err(|e| e.to_string())?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    // Record the resolution so print software shows the right size.
    let per_metre = (f64::from(dpi) / 0.0254).round() as u32;
    encoder.set_pixel_dims(Some(PixelDimensions {
        xppu: per_metre,
        yppu: per_metre,
        unit: Unit::Meter,
    }));
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    let mut stream = writer.stream_writer().map_err(|e| e.to_string())?;

    let mut rgb = Vec::with_capacity((width * STRIP_ROWS * 3) as usize);
    for top in (0..height).step_by(STRIP_ROWS as usize) {
        let rows = STRIP_ROWS.min(height - top);
        let strip = painter
            .render_rows(scale, top, width, rows)
            .ok_or("The poster is too large to render")?;
        rgb.clear();
        for pixel in strip.pixels() {
            let c = pixel.demultiply();
            rgb.extend_from_slice(&[c.red(), c.green(), c.blue()]);
        }
        std::io::Write::write_all(&mut stream, &rgb).map_err(|e| e.to_string())?;
    }
    stream.finish().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::tests::sample_scene;

    #[test]
    fn writes_a_png_with_its_resolution() {
        let path = std::env::temp_dir().join(format!("artmapper-{}.png", std::process::id()));
        write(&sample_scene(), &Style::classic(), 300, &path).unwrap();
        let decoder = png::Decoder::new(std::io::BufReader::new(File::open(&path).unwrap()));
        let reader = decoder.read_info().unwrap();
        let info = reader.info();
        // 50 × 70 mm at 300 DPI.
        assert_eq!((info.width, info.height), (591, 827));
        assert_eq!(info.pixel_dims.unwrap().xppu, 11811);
        drop(reader);
        let _ = std::fs::remove_file(path);
    }
}
