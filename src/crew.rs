//! The Freepi crew: small bots and full-colour cards drawn with half-block cells.
//!
//! Drawn only with the `freepi` themes. Bots stay out of the conversation.

use crate::{Error, terminal::{Mode, Terminal}};
use std::sync::atomic::{AtomicUsize, Ordering};

type Rgb = [u8; 3];
const INK: Rgb = [5, 5, 5];
const WHITE: Rgb = [255, 255, 255];
const BLUE: Rgb = [0x3b, 0x82, 0xf6];
const ORANGE: Rgb = [0xf5, 0xa0, 0x3c];
const TEAL: Rgb = [0x3e, 0xc5, 0xa8];
const INDIGO: Rgb = [0x6a, 0x6b, 0xf5];
const PURPLE: Rgb = [0x9b, 0x5c, 0xf6];
const RED: Rgb = [0xf2, 0x62, 0x2a];
const PINK: Rgb = [0xd9, 0x50, 0x8a];
/// Neighbouring agents get colours that are easy to tell apart.
const COLORS: [Rgb; 7] = [BLUE, ORANGE, TEAL, PURPLE, PINK, RED, INDIGO];

/// Twelve 48x48 masks, one bit a pixel: ghost, squircle, star, heart, cloud, teardrop,
/// cat, mushroom, bell, flower, egg, blob.
static SHAPES: &[u8; 12 * 48 * 6] = include_bytes!("../assets/crew/shapes.bin");
/// `!` to `~`: a width byte, then 24 rows of 32 bits.
static LETTERS: &[u8; 94 * 97] = include_bytes!("../assets/crew/letters.bin");
const GHOST: usize = 0;
const SQUIRCLE: usize = 1;
const STAR: usize = 2;
const HEART: usize = 3;
const CLOUD: usize = 4;
const TEARDROP: usize = 5;

pub(crate) fn enabled() -> bool {
    crate::canvas::current().crew
}

/// How a bot looks: awake and moving, awake and still, or asleep.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mood {
    Working,
    Done,
    Asleep,
}

/// Steps about twice a second, from a 120 ms tick.
pub(crate) fn step(tick: usize) -> usize {
    tick / 4
}

pub(crate) fn now() -> usize {
    step((crate::bus::now_ms() / 120) as usize)
}

struct Pixels {
    w: usize,
    px: Vec<Option<Rgb>>,
}

struct Label<'a> {
    row: usize,
    col: usize,
    text: &'a str,
    fg: Rgb,
    bg: Rgb,
}

impl Pixels {
    fn new(w: usize, h: usize, fill: Option<Rgb>) -> Self {
        Self { w, px: vec![fill; w * h.next_multiple_of(2)] }
    }

    fn set(&mut self, x: usize, y: usize, color: Rgb) {
        if x < self.w && let Some(p) = self.px.get_mut(y * self.w + x) {
            *p = Some(color);
        }
    }

    /// `size` divides 48: 8, 12, 16 or 24.
    fn bot(&mut self, (x, y): (usize, usize), size: usize, shape: usize, color: Rgb, mood: Mood, step: usize) {
        let mask = &SHAPES[(shape % 12) * 288..][..288];
        let cell = 48 / size;
        let covered = |px: usize, py: usize| {
            let mut n = 0;
            for sy in py * cell..(py + 1) * cell {
                for sx in px * cell..(px + 1) * cell {
                    n += usize::from(mask[sy * 6 + sx / 8] >> (7 - sx % 8) & 1);
                }
            }
            n * 5 > cell * cell * 2
        };
        for py in 0..size {
            for px in 0..size {
                if covered(px, py) {
                    self.set(x + px, y + py, color);
                }
            }
        }
        let look = if mood == Mood::Working { [1, 1 + usize::from(size > 8), 1, 0][step % 4] } else { 1 };
        let (left, gap) = if size < 12 { (size / 2 - 2, 2) } else { (size / 2 - 3, size / 6 + 1) };
        let top = size / 2 - 1;
        let eye_h = match (mood, size) {
            (Mood::Asleep, _) => 1,
            (_, 0..=12) => 2,
            _ => size / 5,
        };
        for eye in [left + look, left + look + gap] {
            for ey in 0..eye_h {
                self.set(x + eye, y + top + ey + usize::from(mood == Mood::Asleep), INK);
            }
        }
    }

    fn word(&mut self, (x, y): (usize, usize), text: &str) {
        let mut at = x;
        for ch in text.chars() {
            if let Some(glyph) = glyph(ch) {
                for (gy, bits) in glyph[1..].chunks_exact(4).enumerate() {
                    let bits = u32::from_be_bytes([bits[0], bits[1], bits[2], bits[3]]);
                    for gx in (0..32).filter(|gx| bits >> (31 - gx) & 1 == 1) {
                        self.set(at + gx, y + gy, INK);
                    }
                }
            }
            at += advance(ch);
        }
    }

    fn rows(&self, labels: &[Label]) -> Vec<String> {
        let reset = crate::canvas::current().reset_to_base();
        let mut out = Vec::new();
        for (row, pair) in self.px.chunks_exact(self.w * 2).enumerate() {
            let mut line = String::new();
            let mut last = None;
            for x in 0..self.w {
                let label = labels.iter().find(|l| l.row == row && (l.col..l.col + l.text.chars().count()).contains(&x));
                let (ch, fg, bg) = match label {
                    Some(l) => (l.text.chars().nth(x - l.col).unwrap_or(' '), Some(l.fg), Some(l.bg)),
                    None => match (pair[x], pair[self.w + x]) {
                        (None, None) => (' ', None, None),
                        (Some(a), b) => ('▀', Some(a), b),
                        (None, b) => ('▄', b, None),
                    },
                };
                if last != Some((fg, bg)) {
                    line.push_str(&reset);
                    if let Some([r, g, b]) = fg {
                        line.push_str(&crate::canvas::fg_color([r, g, b]));
                    }
                    if let Some([r, g, b]) = bg {
                        line.push_str(&crate::canvas::bg_color([r, g, b]));
                    }
                    last = Some((fg, bg));
                }
                line.push(ch);
            }
            out.push(line + &reset);
        }
        out
    }
}

fn glyph(ch: char) -> Option<&'static [u8]> {
    let i = (ch as usize).checked_sub(33).filter(|i| *i < 94)?;
    Some(&LETTERS[i * 97..][..97])
}

fn advance(ch: char) -> usize {
    glyph(ch).map_or(6, |g| usize::from(g[0]))
}

/// The number in an agent's id picks its bot, so it keeps the same one everywhere.
fn identity(number: u64) -> (usize, Rgb) {
    let n = number.saturating_sub(1) as usize;
    (n % 12, COLORS[n % COLORS.len()])
}

/// A look to the left, one to the right, and a blink. None reaches the bottom of its cell: eyes that
/// did would run into those of the agent in the next row.
const EYES: [&str; 3] = ["▘▘", "▝▝", "╴╴"];

/// Each agent looks around in its own time: what it does at a step is drawn from both numbers.
fn glance(number: u64, step: usize) -> &'static str {
    let mut n = (number << 32 | step as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    n = (n ^ n >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    EYES[[0, 0, 0, 0, 1, 1, 1, 2][((n ^ n >> 27) >> 40) as usize % 8]]
}

/// A one-line bot, four columns wide. `restore` puts the row's own colours back.
pub(crate) fn mini(number: u64, mood: Mood, step: usize, restore: &str) -> String {
    let body = identity(number).1;
    let eyes = match mood {
        Mood::Asleep => "╴╴",
        Mood::Working => glance(number, step),
        Mood::Done => EYES[0],
    };
    let (paint, fill, ink) = (crate::canvas::fg_color(body), crate::canvas::bg_color(body), crate::canvas::fg_color(INK));
    format!("{paint}▐{fill}{ink}\x1b[1m{eyes}{restore}{paint}▌{restore}")
}

pub(crate) const PORTRAIT: (usize, usize) = (12, 7);

/// The selected agent's bot: 12 columns, 7 rows. It bounces while the agent works.
pub(crate) fn portrait(number: u64, mood: Mood, step: usize) -> Vec<String> {
    let (shape, color) = identity(number);
    let mut px = Pixels::new(PORTRAIT.0, PORTRAIT.1 * 2, None);
    let up = usize::from(mood == Mood::Working && step % 2 == 1);
    px.bot((0, 2 - up), 12, shape, color, mood, step);
    px.rows(&[])
}

static LOGO: &[u8] = include_bytes!("../assets/crew/logo.png");
pub(crate) const LOGO_WIDTH: usize = 12;
/// The Freepi logo from its image file: a real image where the terminal can show one,
/// blocks where it has full colour, and nothing otherwise (the header then uses `›π`).
/// Block rows are `LOGO_WIDTH` columns; an image is one row and then blank ones.
pub(crate) fn logo(fullscreen: bool) -> Vec<String> {
    use crate::terminal_image::{ImageProtocol, effective_capabilities, render_tool_image};
    let can = effective_capabilities(fullscreen);
    if fullscreen && can.images == Some(ImageProtocol::Kitty) {
        use base64::Engine;
        let data = base64::engine::general_purpose::STANDARD.encode(LOGO);
        return render_tool_image("freepi-logo", &data, "image/png", LOGO_WIDTH + 2, Some(LOGO_WIDTH as f64), ImageProtocol::Kitty);
    }
    if can.true_color { logo_blocks() } else { Vec::new() }
}

fn logo_blocks() -> Vec<String> {
    let reset = crate::canvas::current().reset_to_base();
    crate::image_render::decode_rgba(LOGO)
        .map(|image| crate::image_render::render_half_block(&image, LOGO_WIDTH, 5, crate::canvas::image_backdrop_rgb()))
        .unwrap_or_default()
        .into_iter()
        .map(|row| row + &reset)
        .collect()
}

struct Card {
    lines: [&'static str; 2],
    command: &'static str,
    color: Rgb,
}

/// The first card is this version's; it shows once. `/card` steps through them all.
const CARDS: [Card; 3] = [
    Card { lines: ["Plan", "first."], command: " /plan ", color: TEAL },
    Card { lines: ["Your", "crew."], command: " /tasks ", color: ORANGE },
    Card { lines: ["Share", "it."], command: " /share ", color: BLUE },
];

fn card_rows(card: &Card, w: usize, h: usize, step: usize) -> Option<Vec<String>> {
    let text_w = card.lines.iter().map(|l| l.chars().map(advance).sum::<usize>()).max()?;
    if w < text_w + 6 || h < 24 {
        return None;
    }
    let mut px = Pixels::new(w, h * 2, Some(card.color));
    // Two 20-pixel lines, then the command.
    let top = h - 24;
    let text = (w - text_w) / 2;
    let bots = [
        (4, 2, 12, GHOST, ORANGE),
        (w.saturating_sub(18), 4, 12, STAR, PURPLE),
        (w.saturating_sub(34), 1, 8, TEARDROP, INDIGO),
        (6, (h * 2).saturating_sub(18), 12, HEART, RED),
        (24, (h * 2).saturating_sub(11), 8, SQUIRCLE, PINK),
        (w.saturating_sub(20), (h * 2).saturating_sub(20), 16, CLOUD, BLUE),
    ];
    for (i, (x, y, size, shape, color)) in bots.into_iter().enumerate() {
        // Bots stay off the words, and off a card of their own colour.
        let clear = x + size + 2 <= text || x >= text + text_w + 2 || y + size + 2 <= top || y >= top + 48;
        let color = if color == card.color || (card.color == BLUE && color == INDIGO) { TEAL } else { color };
        if clear {
            px.bot((x, y - (step + i) % 2), size, shape, color, Mood::Working, step + i);
        }
    }
    for (i, line) in card.lines.iter().enumerate() {
        let line_w: usize = line.chars().map(advance).sum();
        px.word(((w - line_w) / 2, top + i * 20), line);
    }
    let hint = "Press any key";
    let mid = |text: &str| (w - text.len()) / 2;
    Some(px.rows(&[
        Label { row: top / 2 + 22, col: mid(card.command), text: card.command, fg: WHITE, bg: INK },
        Label { row: h - 1, col: mid(hint), text: hint, fg: INK, bg: card.color },
    ]))
}

/// Show a full-screen card until a key is pressed. False when it does not fit.
fn show(card: &Card) -> Result<bool, Error> {
    let mut term = Terminal::open(Mode::TreeSelector)?;
    let started = std::time::Instant::now();
    let mut drawn = Vec::new();
    loop {
        term.refresh_dimensions();
        let step = step((started.elapsed().as_millis() / 120) as usize);
        let Some(rows) = card_rows(card, term.width, term.height, step) else {
            return Ok(false);
        };
        if rows != drawn {
            use std::io::Write;
            let mut out = String::from("\x1b[?2026h\x1b[?25l");
            for (i, row) in rows.iter().enumerate() {
                out.push_str(&format!("\x1b[{};1H{row}", i + 1));
            }
            out.push_str("\x1b[?2026l");
            term.output.write_all(out.as_bytes())?;
            term.output.flush()?;
            drawn = rows;
        }
        if term.wait_key(std::time::Duration::from_millis(120))?.is_some() {
            return Ok(true);
        }
    }
}

/// The next card, for `/card`.
pub(crate) fn show_next() -> Result<bool, Error> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    show(&CARDS[NEXT.fetch_add(1, Ordering::Relaxed) % CARDS.len()])
}

/// This version's card, once.
pub(crate) fn show_release() -> Result<(), Error> {
    let marker = crate::resources::agent_dir()?.join(concat!(".card-", env!("CARGO_PKG_VERSION")));
    if enabled() && !marker.exists() && show(&CARDS[0])? {
        // At worst the card shows again next time.
        let _ = std::fs::write(marker, "1\n");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn working_agents_do_not_look_around_together() {
        for step in 0..200 {
            assert!((1..=8).any(|n| glance(n, step) != glance(1, step)), "all alike at step {step}");
        }
        for n in 1..=8 {
            assert!(EYES.iter().all(|eyes| (0..60).any(|step| glance(n, step) == *eyes)), "agent {n}");
        }
    }

    #[test]
    fn everything_fits_its_cells() {
        let width = |rows: &[String], w: usize| rows.iter().all(|r| crate::width::visible_width(r) == w);
        let rows = logo_blocks();
        assert!(rows.len() == 5 && width(&rows, LOGO_WIDTH));
        for n in 0..30 {
            assert_eq!(crate::width::visible_width(&mini(n, Mood::Working, 1, "\x1b[0m")), 4);
            let rows = portrait(n, Mood::Done, 0);
            assert!(rows.len() == PORTRAIT.1 && width(&rows, PORTRAIT.0));
        }
        for card in &CARDS {
            assert!(card_rows(card, 40, 30, 0).is_none() && card_rows(card, 200, 20, 0).is_none());
            for (w, h) in [(120, 24), (121, 31), (300, 90)] {
                let rows = card_rows(card, w, h, 1).expect("fits");
                assert!(rows.len() == h && width(&rows, w));
                assert!(rows.iter().any(|r| r.contains(card.command)));
            }
        }
    }
}
