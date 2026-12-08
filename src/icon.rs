//! Draws the app icon from `packaging/icon.svg`: the Mac picture with its
//! padding and shadow, and a Windows `.ico` and window icon cut to the poster.
//! `cargo test -- --ignored app_icon`

use resvg::{tiny_skia, usvg};

const SOURCE: &str = "packaging/icon.svg";
/// The Windows icon is cut just outside the poster border, so the map
/// fills the square, as Windows icons do.
const WINDOWS_CROP: (f32, f32) = (160.0, 704.0);
/// Sizes Windows picks from, for lists, the taskbar and large tiles.
const ICO_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

/// Renders the canvas region starting at `origin` and `extent` units wide
/// into a square of `size` pixels.
fn draw(tree: &usvg::Tree, origin: f32, extent: f32, size: u32) -> tiny_skia::Pixmap {
    let mut pixmap = tiny_skia::Pixmap::new(size, size).unwrap();
    let scale = size as f32 / extent;
    let transform =
        tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, -origin * scale, -origin * scale);
    resvg::render(tree, transform, &mut pixmap.as_mut());
    pixmap
}

/// An `.ico` holding one PNG per size, which Windows Vista and later read.
fn ico(pngs: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(pngs.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * pngs.len() as u32;
    for (size, png) in pngs {
        let side = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes()); // colour planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for (_, png) in pngs {
        out.extend_from_slice(png);
    }
    out
}

#[test]
fn the_ico_directory_points_at_each_picture() {
    let data = ico(&[(16, vec![1, 2, 3]), (256, vec![4, 5])]);
    assert_eq!(&data[..6], &[0, 0, 1, 0, 2, 0]);
    // The second entry: 256 is written as 0, two bytes long, after the
    // header, both entries and the first picture.
    assert_eq!(data[22], 0);
    assert_eq!(u32::from_le_bytes(data[30..34].try_into().unwrap()), 2);
    assert_eq!(u32::from_le_bytes(data[34..38].try_into().unwrap()), 38 + 3);
    assert_eq!(&data[41..], &[4, 5]);
}

#[test]
#[ignore = "writes the icon pictures in packaging/"]
fn app_icon() {
    let svg = std::fs::read(SOURCE).unwrap();
    let tree = usvg::Tree::from_data(&svg, &usvg::Options::default()).unwrap();

    draw(&tree, 0.0, 1024.0, 1024)
        .save_png("packaging/macos/icon.png")
        .unwrap();

    let (origin, extent) = WINDOWS_CROP;
    let pngs: Vec<(u32, Vec<u8>)> = ICO_SIZES
        .iter()
        .map(|&size| {
            (
                size,
                draw(&tree, origin, extent, size).encode_png().unwrap(),
            )
        })
        .collect();
    std::fs::create_dir_all("packaging/windows").unwrap();
    std::fs::write("packaging/windows/artmapper.ico", ico(&pngs)).unwrap();
    let (_, png256) = pngs.last().unwrap();
    std::fs::write("packaging/windows/icon-256.png", png256).unwrap();
}
