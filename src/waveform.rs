//! Pure-pixel renderer for the Freepi audio capsule: a dark rounded pill with a
//! white play/stop button, symmetric waveform bars (mint played fill + muted
//! grey unplayed), and a right-aligned pixel-font timestamp. Mechanical port of
//! `renderAudioCapsulePng` and its 5x7 numeric font from the reference Freepi
//! CLI (`packages/cli/src/audio-card.ts`), including the `drawRoundedBorder`
//! pass it applies (`packages/cli/src/image-pixels.ts`).

use image_codec::RgbaImage;

// Capsule geometry uses the reference defaults (`widthPx = 560`, `heightPx = 76`).
const W: i32 = 560;
const H: i32 = 76;
const CORNER_RADIUS: i32 = 14;

const BG: [u8; 3] = [20, 20, 27]; // #14141b
const MINT: [u8; 3] = [92, 225, 184]; // #5ce1b8
const BAR_IDLE: [u8; 3] = [74, 74, 92]; // #4a4a5c
const BTN_WHITE: [u8; 3] = [244, 244, 248]; // #f4f4f8
const LABEL_GREY: [u8; 3] = [154, 154, 176]; // #9a9ab0
const BORDER: [u8; 3] = [46, 46, 62];

const SUBSAMPLES: [f32; 4] = [0.125, 0.375, 0.625, 0.875];

/// Renders the audio capsule for `envelope` (per-bar amplitudes 0..=1) at
/// `elapsed`/`duration` seconds. `playing` draws the stop square; otherwise a
/// play triangle. Returns the RGBA pixels; PNG encoding is the caller's job.
pub(crate) fn capsule(envelope: &[f32], elapsed: f32, duration: f32, playing: bool) -> RgbaImage {
    let progress = elapsed / duration;
    let progress = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };

    let label = format!("{} / {}", fmt_duration(elapsed), fmt_duration(duration));
    let label: String = label
        .chars()
        .filter(|c| matches!(c, '0'..='9' | ':' | '/' | ' '))
        .take(14)
        .collect();

    let mut img = RgbaImage::from_pixel(
        W as u32,
        H as u32,
        image_codec::Rgba([BG[0], BG[1], BG[2], 255]),
    );

    // 1. Crisp anti-aliased white play/stop circle on the left
    let cy = H as f32 / 2.0;
    let btn_r = (H as f32 * 0.29).floor().clamp(14.0, 22.0);
    let btn_cx = 18.0 + btn_r;
    for py in (cy - btn_r - 1.0).floor() as i32..=(cy + btn_r + 1.0).ceil() as i32 {
        for px in (btn_cx - btn_r - 1.0).floor() as i32..=(btn_cx + btn_r + 1.0).ceil() as i32 {
            let mut inside = 0u32;
            for sy in SUBSAMPLES {
                let dy = py as f32 + sy - cy;
                for sx in SUBSAMPLES {
                    let dx = px as f32 + sx - btn_cx;
                    if dx * dx + dy * dy <= btn_r * btn_r {
                        inside += 1;
                    }
                }
            }
            if inside > 0 {
                blend_px(&mut img, px, py, BTN_WHITE, inside as f32 / 16.0);
            }
        }
    }

    // Play triangle or stop square inside the white button
    if playing {
        let half = (btn_r * 0.34).round().max(4.0);
        for py in (cy - half).round() as i32..=(cy + half).round() as i32 {
            for px in (btn_cx - half).round() as i32..=(btn_cx + half).round() as i32 {
                blend_px(&mut img, px, py, BG, 1.0);
            }
        }
    } else {
        let tri_h = (btn_r * 0.44).round().max(6.0);
        let tri_w = (btn_r * 0.56).round().max(8.0);
        let left_x = btn_cx - (tri_w * 0.36).round();
        for py in (cy - tri_h).floor() as i32..=(cy + tri_h).ceil() as i32 {
            let frac = 1.0 - (py as f32 - cy).abs() / tri_h.max(1.0);
            let x_end = left_x + tri_w * frac;
            for px in left_x.floor() as i32..=x_end.ceil() as i32 {
                let cov = if px as f32 <= x_end - 0.5 {
                    1.0
                } else {
                    (x_end - px as f32 + 0.5).max(0.0)
                };
                blend_px(&mut img, px, py, BG, cov);
            }
        }
    }

    // 2. Right-aligned crisp bitmap timestamp ("0:01 / 0:14")
    let scale: i32 = if H >= 72 { 2 } else { 1 };
    let char_step = 6 * scale;
    let label_w = label.chars().count() as i32 * char_step;
    let label_start_x = W - 18 - label_w;
    if !label.is_empty() {
        let top_y = (cy - (7 * scale) as f32 / 2.0).round() as i32;
        for (ci, ch) in label.chars().enumerate() {
            let glyph = glyph_5x7(ch);
            let gx = label_start_x + ci as i32 * char_step;
            for (row, bits) in glyph.iter().enumerate() {
                for (col, bit) in bits.bytes().enumerate() {
                    if bit != b'1' {
                        continue;
                    }
                    for sy in 0..scale {
                        for sx in 0..scale {
                            blend_px(
                                &mut img,
                                gx + col as i32 * scale + sx,
                                top_y + row as i32 * scale + sy,
                                LABEL_GREY,
                                1.0,
                            );
                        }
                    }
                }
            }
        }
    }

    // 3. Symmetric rounded vertical waveform bars (mint played + muted grey unplayed)
    let wave_left = btn_cx as i32 + btn_r as i32 + 18;
    let wave_right = if label.is_empty() {
        W - 20
    } else {
        label_start_x - 18
    };
    let wave_w = (wave_right - wave_left).max(24);
    let bar_w = 4;
    let gap = 3;
    let step = bar_w + gap;
    let bar_count = (wave_w / step).max(6);
    let max_half_h = ((H as f32 * 0.34).floor() as i32).max(8);
    let min_half_h = 2;
    let played_bars = (progress * bar_count as f32).round() as i32;

    for i in 0..bar_count {
        let idx = if envelope.is_empty() {
            0
        } else {
            ((i as usize * envelope.len()) / bar_count as usize).min(envelope.len() - 1)
        };
        let raw = envelope.get(idx).copied().unwrap_or(0.0);
        // JS `Math.round(NaN)` propagates NaN into the bar bounds and the loop
        // draws nothing, so a NaN amplitude skips the bar outright.
        if raw.is_nan() {
            continue;
        }
        let amp = raw.clamp(0.0, 1.0);
        let half_h = (min_half_h as f32 + amp * (max_half_h - min_half_h) as f32)
            .round()
            .max(min_half_h as f32) as i32;
        let x0 = wave_left + i * step;
        let y0 = (cy - half_h as f32).round() as i32;
        let y1 = (cy + half_h as f32).round() as i32;
        let rgb = if i < played_bars { MINT } else { BAR_IDLE };
        let cap_r = bar_w as f32 / 2.0;
        for py in y0..=y1 {
            for px in x0..x0 + bar_w {
                let mut cov = 1.0;
                // Soft rounded top/bottom bar caps
                if py == y0 || py == y1 {
                    let dx = px as f32 + 0.5 - (x0 as f32 + cap_r);
                    if dx.abs() > cap_r * 0.6 {
                        cov = 0.45;
                    }
                }
                blend_px(&mut img, px, py, rgb, cov);
            }
        }
    }

    draw_rounded_border(&mut img, CORNER_RADIUS);
    img
}

fn fmt_duration(sec: f32) -> String {
    let total = sec.round().max(0.0) as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

fn blend_px(img: &mut RgbaImage, px: i32, py: i32, rgb: [u8; 3], alpha: f32) {
    if px < 0 || px >= W || py < 0 || py >= H || alpha <= 0.0 {
        return;
    }
    let a = alpha.min(1.0);
    let buf = img.get_pixel_mut(px as u32, py as u32);
    for c in 0..3 {
        buf[c] = (rgb[c] as f32 * a + buf[c] as f32 * (1.0 - a)).round() as u8;
    }
}

/// Subtle 1px anti-aliased rounded-rectangle border plus an alpha mask outside
/// the rounded corners, drawn in place. Ported from `drawRoundedBorder`.
fn draw_rounded_border(img: &mut RgbaImage, radius: i32) {
    let r = radius.clamp(1, W.min(H) / 2);

    // Straight edges
    for x in r..W - r {
        border_blend(img, x, 0, 1.0);
        border_blend(img, x, H - 1, 1.0);
    }
    for y in r..H - r {
        border_blend(img, 0, y, 1.0);
        border_blend(img, W - 1, y, 1.0);
    }

    // Anti-aliased corner arcs (ring between r-1.15 and r)
    let r_outer2 = (r * r) as f32;
    let r_inner2 = (r as f32 - 1.15) * (r as f32 - 1.15);
    for y in 0..r {
        for x in 0..r {
            border_arc_corner(img, x, y, r, r, r_outer2, r_inner2);
            border_arc_corner(img, W - 1 - x, y, W - r, r, r_outer2, r_inner2);
            border_arc_corner(img, x, H - 1 - y, r, H - r, r_outer2, r_inner2);
            border_arc_corner(img, W - 1 - x, H - 1 - y, W - r, H - r, r_outer2, r_inner2);
        }
    }
}

fn border_blend(img: &mut RgbaImage, px: i32, py: i32, cov: f32) {
    let buf = img.get_pixel_mut(px as u32, py as u32);
    for c in 0..3 {
        buf[c] = (BORDER[c] as f32 * cov + buf[c] as f32 * (1.0 - cov)).round() as u8;
    }
    let a = buf[3] as f32;
    buf[3] = (a + (255.0 - a) * cov).round().min(255.0) as u8;
}

fn border_arc_corner(
    img: &mut RgbaImage,
    px: i32,
    py: i32,
    cx: i32,
    cy: i32,
    r_outer2: f32,
    r_inner2: f32,
) {
    let mut inside = 0u32;
    let mut on_ring = 0u32;
    for sy in SUBSAMPLES {
        let dy = py as f32 + sy - cy as f32;
        for sx in SUBSAMPLES {
            let dx = px as f32 + sx - cx as f32;
            let d2 = dx * dx + dy * dy;
            if d2 <= r_outer2 {
                inside += 1;
                if d2 >= r_inner2 {
                    on_ring += 1;
                }
            }
        }
    }
    if on_ring > 0 {
        border_blend(img, px, py, on_ring as f32 / 16.0);
    }
    let a = &mut img.get_pixel_mut(px as u32, py as u32)[3];
    *a = (*a as f32 * (inside as f32 / 16.0)).round() as u8;
}

// Compact 5x7 pixel font for crisp timestamps ("0:01 / 0:14") inside the audio capsule.
fn glyph_5x7(c: char) -> [&'static str; 7] {
    match c {
        '0' => [
            "01110", "10001", "10011", "10101", "11001", "10001", "01110",
        ],
        '1' => [
            "00100", "01100", "00100", "00100", "00100", "00100", "01110",
        ],
        '2' => [
            "01110", "10001", "00001", "00110", "01000", "10000", "11111",
        ],
        '3' => [
            "01110", "10001", "00001", "00110", "00001", "10001", "01110",
        ],
        '4' => [
            "00010", "00110", "01010", "10010", "11111", "00010", "00010",
        ],
        '5' => [
            "11111", "10000", "11110", "00001", "00001", "10001", "01110",
        ],
        '6' => [
            "00110", "01000", "10000", "11110", "10001", "10001", "01110",
        ],
        '7' => [
            "11111", "00001", "00010", "00100", "01000", "01000", "01000",
        ],
        '8' => [
            "01110", "10001", "10001", "01110", "10001", "10001", "01110",
        ],
        '9' => [
            "01110", "10001", "10001", "01111", "00001", "00010", "01100",
        ],
        ':' => [
            "00000", "00100", "00100", "00000", "00100", "00100", "00000",
        ],
        '/' => [
            "00001", "00010", "00010", "00100", "01000", "01000", "10000",
        ],
        _ => ["00000"; 7],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp_envelope(len: usize) -> Vec<f32> {
        (0..len).map(|i| i as f32 / len as f32).collect()
    }

    #[test]
    fn renders_the_default_capsule_dimensions() {
        let img = capsule(&ramp_envelope(64), 1.0, 14.0, false);
        assert_eq!((img.width(), img.height()), (560, 76));
        // Rounded corners mask pixels outside the 14px radius to transparent,
        // and the pixel-font timestamp draws grey label pixels.
        assert_eq!(img.get_pixel(0, 0)[3], 0);
        assert_eq!(img.get_pixel(559, 75)[3], 0);
        assert!(img.pixels().any(|p| p.0[..3] == LABEL_GREY));
    }

    #[test]
    fn elapsed_progress_fills_bars_with_mint() {
        let env = vec![1.0f32; 48];
        let start = capsule(&env, 0.0, 30.0, true);
        let end = capsule(&env, 30.0, 30.0, true);
        // First waveform bar's center row is solid mint at full progress.
        assert_eq!(start.get_pixel(81, 38).0[..3], BAR_IDLE);
        assert_eq!(end.get_pixel(81, 38).0[..3], MINT);
        let mint = |img: &RgbaImage| img.pixels().filter(|p| p.0[..3] == MINT).count();
        assert!(mint(&end) > mint(&start));
    }

    #[test]
    fn empty_envelope_still_renders_min_height_bars() {
        let img = capsule(&[], 0.0, 12.0, false);
        assert_eq!((img.width(), img.height()), (560, 76));
        // With no envelope data every bar draws at the minimum half-height.
        assert_eq!(img.get_pixel(81, 38).0[..3], BAR_IDLE);
        // A NaN amplitude draws no bar, matching the JS NaN bounds behavior.
        let nan = capsule(&[f32::NAN; 8], 0.0, 12.0, false);
        assert_eq!(nan.get_pixel(81, 38).0[..3], BG);
    }

    #[test]
    fn playing_flag_swaps_play_triangle_for_stop_square() {
        let env = ramp_envelope(32);
        let paused = capsule(&env, 5.0, 20.0, false);
        let playing = capsule(&env, 5.0, 20.0, true);
        // (35,33) sits inside the stop square but left of the play triangle.
        assert_eq!(paused.get_pixel(35, 33).0[..3], BTN_WHITE);
        assert_eq!(playing.get_pixel(35, 33).0[..3], BG);
    }
}
