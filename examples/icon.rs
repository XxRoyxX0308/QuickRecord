//! Draws assets/icon.ico again. Run this after changing `theme::icon`:
//!
//!     cargo run --example icon

fn main() -> std::io::Result<()> {
    const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
    // An icon file is a list of sizes and places, followed by the pictures.
    let mut list = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut pictures = Vec::new();
    for size in SIZES {
        let place = 6 + 16 * SIZES.len() + pictures.len();
        let picture = bitmap(size);
        // 0 stands for 256.
        list.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        list.extend((picture.len() as u32).to_le_bytes());
        list.extend((place as u32).to_le_bytes());
        pictures.extend(picture);
    }
    list.extend(pictures);
    std::fs::write("assets/icon.ico", list)
}

/// A picture as Windows keeps it in icons: the last row first, and then a mask that nobody uses
/// anymore, as the colors know how solid they are.
fn bitmap(size: u32) -> Vec<u8> {
    let rgba = quickrecord::theme::icon(size).rgba;
    let mut bytes = Vec::new();
    for value in [40, size, size * 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        bytes.extend(value.to_le_bytes());
    }
    for row in rgba.chunks_exact(size as usize * 4).rev() {
        bytes.extend(
            row.as_chunks()
                .0
                .iter()
                .flat_map(|[r, g, b, a]| [*b, *g, *r, *a]),
        );
    }
    let mask_row = size.div_ceil(32) * 4;
    bytes.resize(bytes.len() + (mask_row * size) as usize, 0);
    bytes
}
