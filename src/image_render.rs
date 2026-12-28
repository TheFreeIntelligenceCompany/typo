//! Image pixel decoding, 24-bit truecolor Unicode half-block (`▀`) terminal
//! rendering, and side-by-side contact-sheet grid compositing.
//!
//! Used by [`crate::image_card`] to render crisp inline thumbnails on every
//! terminal — including VS Code, Windows Terminal, tmux, Alacritty, and SSH
//! sessions that support 24-bit color without a Kitty/iTerm2 graphics protocol —
//! and to composite multi-image rows into a single contact-sheet PNG for
//! Kitty/iTerm2 (which allow only one graphics placement per terminal row).

use image_codec::{Rgba, RgbaImage};

const MAX_DECODE_DIM: u32 = 4096;

/// Decode PNG, JPEG, WebP, GIF, or BMP bytes into an EXIF-oriented RGBA image.
/// Returns `None` if decoding fails or the image exceeds 4096×4096.
pub fn decode_rgba(bytes: &[u8]) -> Option<RgbaImage> {
    let decoded = image_codec::load_from_memory(bytes).ok()?;
    if decoded.width() == 0
        || decoded.height() == 0
        || decoded.width() > MAX_DECODE_DIM
        || decoded.height() > MAX_DECODE_DIM
    {
        return None;
    }
    let orientation = crate::image::exif_orientation(bytes).unwrap_or(1);
    Some(crate::image::orient(decoded.into_rgba8(), orientation))
}

/// Downsample an RGBA image and render it as 24-bit ANSI truecolor half-block
/// (`▀`) lines. Each terminal row encodes 2 vertical pixel rows (top pixel as
/// foreground, bottom pixel as background), alpha-composited over `bg_rgb`.
pub fn render_half_block(
    img: &RgbaImage,
    max_cols: usize,
    max_rows: usize,
    bg_rgb: [u8; 3],
) -> Vec<String> {
    let img_w = img.width() as usize;
    let img_h = img.height() as usize;
    if img_w == 0 || img_h == 0 {
        return Vec::new();
    }

    let cols_limit = max_cols.max(2);
    let rows_limit = max_rows.max(1);
    let aspect = img_w as f64 / img_h.max(1) as f64;

    let mut target_w = cols_limit;
    let mut target_h = ((target_w as f64 / aspect).round() as usize).max(2);
    if target_h > rows_limit * 2 {
        target_h = rows_limit * 2;
        target_w = ((target_h as f64 * aspect).round() as usize).clamp(2, cols_limit);
    }
    if target_h % 2 != 0 {
        target_h += 1;
    }

    let sample = |px: usize, py: usize| -> [u8; 3] {
        let x0 = (px * img_w) / target_w;
        let x1 = (((px + 1) * img_w) / target_w).max(x0 + 1).min(img_w);
        let y0 = (py * img_h) / target_h;
        let y1 = (((py + 1) * img_h) / target_h).max(y0 + 1).min(img_h);
        let mut r = 0.0_f64;
        let mut g = 0.0_f64;
        let mut b = 0.0_f64;
        let mut n = 0_usize;
        for y in y0..y1 {
            for x in x0..x1 {
                let Rgba([pr, pg, pb, pa]) = *img.get_pixel(x as u32, y as u32);
                let a = f64::from(pa) / 255.0;
                let inv = 1.0 - a;
                r += f64::from(pr) * a + f64::from(bg_rgb[0]) * inv;
                g += f64::from(pg) * a + f64::from(bg_rgb[1]) * inv;
                b += f64::from(pb) * a + f64::from(bg_rgb[2]) * inv;
                n += 1;
            }
        }
        if n == 0 {
            return bg_rgb;
        }
        let nf = n as f64;
        [
            (r / nf).round().clamp(0.0, 255.0) as u8,
            (g / nf).round().clamp(0.0, 255.0) as u8,
            (b / nf).round().clamp(0.0, 255.0) as u8,
        ]
    };

    let mut lines = Vec::with_capacity(target_h / 2);
    for py in (0..target_h).step_by(2) {
        let mut line = String::with_capacity(target_w * 28 + 4);
        for px in 0..target_w {
            let [tr, tg, tb] = sample(px, py);
            let [br, bg, bb] = sample(px, py + 1);
            use std::fmt::Write;
            let _ = write!(
                line,
                "\x1b[38;2;{tr};{tg};{tb};48;2;{br};{bg};{bb}m\u{2580}"
            );
        }
        line.push_str("\x1b[0m");
        lines.push(line);
    }
    lines
}

/// Layout options for [`compose_image_grid`].
#[derive(Clone, Copy, Debug)]
pub struct GridOptions {
    pub columns: Option<usize>,
    pub cell_width: u32,
    pub cell_height: u32,
    pub gap: u32,
    pub bg: [u8; 4],
    pub border: [u8; 4],
}

impl Default for GridOptions {
    fn default() -> Self {
        Self {
            columns: None,
            cell_width: 240,
            cell_height: 180,
            gap: 8,
            bg: [24, 24, 27, 255],
            border: [63, 63, 70, 255],
        }
    }
}

/// A composited side-by-side contact-sheet image and its encoded PNG bytes.
pub struct ComposedGrid {
    pub image: RgbaImage,
    pub png: Vec<u8>,
    pub columns: usize,
    pub rows: usize,
}

/// Composite 1..N RGBA images into a single side-by-side contact-sheet PNG with
/// aspect-preserving contain scaling and subtle dark framing between panels.
pub fn compose_image_grid(items: &[RgbaImage], opts: GridOptions) -> Option<ComposedGrid> {
    if items.is_empty() {
        return None;
    }
    let columns = opts
        .columns
        .unwrap_or_else(|| items.len().min(4))
        .clamp(1, items.len());
    let rows = items.len().div_ceil(columns);
    let cell_w = opts.cell_width.max(32);
    let cell_h = opts.cell_height.max(32);
    let gap = opts.gap;
    let bg = opts.bg;
    let border = opts.border;

    let out_w = (columns as u32) * cell_w + (columns as u32 + 1) * gap;
    let out_h = (rows as u32) * cell_h + (rows as u32 + 1) * gap;
    let mut out = RgbaImage::from_pixel(out_w, out_h, Rgba(bg));

    for (idx, item) in items.iter().enumerate() {
        let col = (idx % columns) as u32;
        let row = (idx / columns) as u32;
        let ox = gap + col * (cell_w + gap);
        let oy = gap + row * (cell_h + gap);

        // 1px panel border
        for x in ox..ox + cell_w {
            out.put_pixel(x, oy, Rgba(border));
            out.put_pixel(x, oy + cell_h - 1, Rgba(border));
        }
        for y in oy..oy + cell_h {
            out.put_pixel(ox, y, Rgba(border));
            out.put_pixel(ox + cell_w - 1, y, Rgba(border));
        }

        let inner_w = cell_w.saturating_sub(2).max(1);
        let inner_h = cell_h.saturating_sub(2).max(1);
        let src_w = item.width().max(1);
        let src_h = item.height().max(1);
        let scale = (f64::from(inner_w) / f64::from(src_w))
            .min(f64::from(inner_h) / f64::from(src_h));
        let draw_w = ((f64::from(src_w) * scale).round() as u32).clamp(1, inner_w);
        let draw_h = ((f64::from(src_h) * scale).round() as u32).clamp(1, inner_h);
        let dx0 = ox + 1 + (inner_w - draw_w) / 2;
        let dy0 = oy + 1 + (inner_h - draw_h) / 2;

        for y in 0..draw_h {
            let sy = ((u64::from(y) * u64::from(src_h)) / u64::from(draw_h))
                .min(u64::from(src_h - 1)) as u32;
            for x in 0..draw_w {
                let sx = ((u64::from(x) * u64::from(src_w)) / u64::from(draw_w))
                    .min(u64::from(src_w - 1)) as u32;
                let Rgba([sr, sg, sb, sa]) = *item.get_pixel(sx, sy);
                let a = f64::from(sa) / 255.0;
                let inv = 1.0 - a;
                let dr = (f64::from(sr) * a + f64::from(bg[0]) * inv).round() as u8;
                let dg = (f64::from(sg) * a + f64::from(bg[1]) * inv).round() as u8;
                let db = (f64::from(sb) * a + f64::from(bg[2]) * inv).round() as u8;
                out.put_pixel(dx0 + x, dy0 + y, Rgba([dr, dg, db, 255]));
            }
        }
    }

    let png = crate::image::encode_png(&out)?;
    Some(ComposedGrid {
        image: out,
        png,
        columns,
        rows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_block_renders_two_vertical_pixels_per_row() {
        let mut img = RgbaImage::new(4, 4);
        for y in 0..2 {
            for x in 0..4 {
                img.put_pixel(x, y, Rgba([255, 0, 0, 255]));
            }
        }
        for y in 2..4 {
            for x in 0..4 {
                img.put_pixel(x, y, Rgba([0, 0, 255, 255]));
            }
        }
        let lines = render_half_block(&img, 4, 4, [0, 0, 0]);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("\x1b[38;2;255;0;0;48;2;255;0;0m\u{2580}"));
        assert!(lines[1].contains("\x1b[38;2;0;0;255;48;2;0;0;255m\u{2580}"));
        assert!(lines[0].ends_with("\x1b[0m"));
    }

    #[test]
    fn compose_grid_creates_valid_png_with_expected_dimensions() {
        let a = RgbaImage::from_pixel(40, 20, Rgba([220, 60, 60, 255]));
        let b = RgbaImage::from_pixel(20, 40, Rgba([60, 180, 220, 255]));
        let grid = compose_image_grid(
            &[a, b],
            GridOptions {
                cell_width: 64,
                cell_height: 48,
                gap: 4,
                ..GridOptions::default()
            },
        )
        .expect("grid");
        assert_eq!(grid.columns, 2);
        assert_eq!(grid.rows, 1);
        assert_eq!(grid.image.width(), 2 * 64 + 3 * 4);
        assert_eq!(grid.image.height(), 48 + 2 * 4);
        assert!(grid.png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let decoded = decode_rgba(&grid.png).expect("decode composed png");
        assert_eq!(decoded.width(), grid.image.width());
    }
}
