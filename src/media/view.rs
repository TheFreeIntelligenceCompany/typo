use super::{Body, Media, check_paths, open_local, request_paths, safe_text};
use crate::{
    Error, audio_card, canvas,
    interactive::transcript::Images,
    media_file,
    session_picker::clipped_ellipsis,
    terminal_image::{self, ImageProtocol},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use image_codec::RgbaImage;
use json::JsonValue as Value;
use std::{collections::VecDeque, io::IsTerminal, path::Path, sync::Mutex};

const HELP: &str = "Preview a project image, video, audio file or 3D model\n  /preview FILE [IMAGE ...]   Compare up to four images\n  /preview --open FILE        Open an image, video, SVG or HTML file\n  /preview --play FILE        Play or stop local audio\n  /preview --stop             Stop audio\n  /preview --left|--right|--up|--down FILE   Rotate an OBJ or STL";
const MAX_CARDS: usize = 8;

fn cards_store() -> &'static Mutex<VecDeque<Card>> {
    // Unit tests run side by side in one process and must not clear each other's cards.
    #[cfg(test)]
    {
        thread_local!(static CARDS: &'static Mutex<VecDeque<Card>> = Box::leak(Box::default()));
        CARDS.with(|cards| *cards)
    }
    #[cfg(not(test))]
    {
        static CARDS: Mutex<VecDeque<Card>> = Mutex::new(VecDeque::new());
        &CARDS
    }
}

/// A mouse action is bound to the actual output of a local renderer. Never
/// interpret a path or a terminal escape from model text as a command.
struct Card {
    id: String,
    media: Media,
    images: Images,
    width: usize,
    max_rows: usize,
    fullscreen: bool,
    yaw: f32,
    pitch: f32,
    text: String,
    // Hit area inside the transcript, excluding the one-column margin.
    cols: usize,
    rows: usize,
}
pub(crate) struct Change {
    pub old: String,
    pub new: String,
}
pub(crate) struct Drag {
    id: String,
    x: usize,
    y: usize,
}

fn clock(seconds: f32) -> String {
    let secs = seconds.max(0.) as u64;
    format!("{}:{:02}", secs / 60, secs % 60)
}

fn truecolor() -> bool {
    std::env::var_os("NO_COLOR").is_none() && terminal_image::get_capabilities().true_color
}

fn output_images(tty: bool) -> Images {
    Images {
        show: tty,
        width_cells: 60,
        protocol: tty
            .then(|| terminal_image::get_capabilities().images)
            .flatten(),
    }
}

// Keep the input and card metadata visible on short terminals. On taller
// screens give images the full FreePi preview height.
fn row_budget(rows: usize, video: bool) -> usize {
    (rows.saturating_mul(2) / 3).clamp(3, if video { 18 } else { 24 })
}

fn action_hint(fullscreen: bool, width: usize, mouse: &str, keyboard: &str) -> String {
    let combined = format!("{mouse} · {keyboard}");
    if fullscreen && crate::width::visible_width(&combined) <= width {
        combined
    } else {
        keyboard.to_owned()
    }
}

fn pixels(
    id: &str,
    img: &RgbaImage,
    cols: usize,
    protocol: Option<ImageProtocol>,
    max_rows: usize,
) -> (usize, Vec<String>) {
    if let Some(protocol) = protocol
        && let Some(png) = crate::image::encode_png(img)
    {
        let cell = terminal_image::get_cell_dimensions();
        let row_limit = (max_rows as f64 * cell.height_px / cell.width_px.max(1.)
            * img.width() as f64
            / img.height().max(1) as f64)
            .floor() as usize;
        let width = cols.min(row_limit.max(1));
        let mut rows = terminal_image::render_tool_image(
            id,
            &STANDARD.encode(png),
            "image/png",
            width,
            Some(width as f64),
            protocol,
        );
        if protocol == ImageProtocol::Iterm2 && rows.len() > 1 {
            rows.push(String::new());
        }
        return (width, rows);
    }
    if truecolor() {
        let rows = crate::image_render::render_half_block(
            img,
            cols,
            max_rows,
            canvas::image_backdrop_rgb(),
        );
        return (
            rows.first().map_or(0, |r| crate::width::visible_width(r)),
            rows,
        );
    }
    (0, vec![])
}

impl Card {
    fn draw(&mut self) {
        let width = self.width.saturating_sub(3).clamp(4, 120);
        let max_cols = width.min(self.images.width_cells.max(4));
        let protocol = self
            .images
            .protocol
            .filter(|p| p.available_in(self.fullscreen));
        let show = self.images.show && max_cols >= 12 && (protocol.is_some() || truecolor());
        let local = !media_file::remote();
        let mut summary = self.media.summary.clone();
        let mut hint = String::new();
        let mut rows = Vec::new();
        let mut cols = 0;
        match &self.media.body {
            Body::Mesh(mesh) => {
                if show {
                    let (w, h) = if protocol.is_some() {
                        (440, 260)
                    } else {
                        // Supersample each terminal pixel while keeping fine edges visible.
                        let w = max_cols.min(55) as u32 * 3;
                        (w, 96)
                    };
                    (cols, rows) = pixels(
                        &self.id,
                        &mesh.render(self.yaw, self.pitch, w, h),
                        max_cols,
                        protocol,
                        self.max_rows,
                    );
                    hint = action_hint(
                        self.fullscreen,
                        width,
                        "Drag to rotate",
                        "/preview --left FILE",
                    );
                } else {
                    let fmt = |v: [f32; 3]| format!("({:.2}, {:.2}, {:.2})", v[0], v[1], v[2]);
                    rows.push(clipped_ellipsis(
                        &format!("Bounds {} to {}", fmt(mesh.min), fmt(mesh.max)),
                        width,
                    ));
                }
            }
            Body::Audio(audio) => {
                let pos = audio_card::progress(&audio.path);
                let elapsed = pos.unwrap_or(0.);
                let playing = pos.is_some();
                if let Some(wave) = &audio.wave {
                    let duration = wave.duration_sec as f32;
                    let timer = format!("{} / {}", clock(elapsed), clock(duration));
                    if show && protocol.is_some() {
                        let img =
                            crate::waveform::capsule(&wave.envelope, elapsed, duration, playing);
                        (cols, rows) = pixels(&self.id, &img, max_cols, protocol, self.max_rows);
                    } else if self.images.show && max_cols >= timer.len() + 8 {
                        let bars = max_cols.saturating_sub(timer.len() + 4).max(4);
                        let wave = audio_card::render_waveform_row(
                            &wave.envelope,
                            bars,
                            elapsed / duration.max(0.001),
                            playing,
                        );
                        let icon = if !local {
                            "♫"
                        } else if playing {
                            "■"
                        } else {
                            "▶"
                        };
                        rows.push(format!("{icon} {wave}  {timer}"));
                        cols = max_cols;
                    } else {
                        summary = format!("{timer} · {summary}")
                    }
                }
                if local {
                    hint = if playing {
                        action_hint(self.fullscreen, width, "Click to stop", "/preview --stop")
                    } else {
                        action_hint(
                            self.fullscreen,
                            width,
                            "Click to play",
                            "/preview --play FILE",
                        )
                    };
                } else {
                    hint = "Playback unavailable over SSH".into();
                }
            }
            Body::Image(_) | Body::Video(_) | Body::Document => {
                let img = match &self.media.body {
                    Body::Image(img) | Body::Video(Some(img)) => Some(img),
                    _ => None,
                };
                if show && let Some(img) = img {
                    (cols, rows) = pixels(&self.id, img, max_cols, protocol, self.max_rows)
                }
                if local {
                    hint = action_hint(
                        self.fullscreen,
                        width,
                        "Click to open",
                        "/preview --open FILE",
                    );
                } else if matches!(self.media.body, Body::Video(_)) {
                    hint = "Local player unavailable over SSH".into();
                }
            }
        }
        self.cols = cols;
        self.rows = rows.len();
        let title = clipped_ellipsis(&self.media.title, width.saturating_sub(2));
        let styled = self.images.show && std::env::var_os("NO_COLOR").is_none();
        let mut lines = vec![format!(
            " {} {title}",
            if styled {
                canvas::accent("●")
            } else {
                "●".into()
            }
        )];
        lines.extend(rows.into_iter().map(|line| {
            if line.is_empty() {
                line
            } else {
                format!(" {line}")
            }
        }));
        let summary = clipped_ellipsis(&summary, width);
        lines.push(format!(
            " {}",
            if styled {
                canvas::muted(&summary)
            } else {
                summary
            }
        ));
        if !hint.is_empty() && self.images.show {
            let hint = clipped_ellipsis(&hint, width);
            lines.push(format!(
                " {}",
                if styled { canvas::accent(&hint) } else { hint }
            ));
        }
        self.text = lines.join("\n");
    }
    fn update(&mut self) -> Option<Change> {
        let old = std::mem::take(&mut self.text);
        self.draw();
        (self.text != old).then(|| Change {
            old,
            new: self.text.clone(),
        })
    }
}

fn render(
    cwd: &Path,
    paths: Vec<String>,
    id: &str,
    images: Images,
    fullscreen: bool,
    width: usize,
    action: &str,
    document: bool,
) -> Result<String, Error> {
    let want_pixels = images.show && (images.protocol.is_some() || truecolor());
    let mut cards = cards_store().lock().map_err(|_| "Preview unavailable.")?;
    let existing = cards.iter().rposition(|c| {
        c.media.cwd == cwd
            && c.media.paths == paths
            && ((!id.is_empty() && c.id == id)
                || !action.is_empty() && matches!(c.media.body, Body::Mesh(_)))
    });
    let (mut card, cached) = if let Some(index) = existing {
        (cards.remove(index).unwrap(), true)
    } else {
        drop(cards);
        let media = Media::load(cwd, paths.clone(), want_pixels, document)?;
        cards = cards_store().lock().map_err(|_| "Preview unavailable.")?;
        (
            Card {
                id: if id.is_empty() {
                    crate::freepi::new_uuid()
                } else {
                    id.to_string()
                },
                media,
                images,
                width,
                fullscreen,
                max_rows: 0,
                yaw: 0.65,
                pitch: -0.42,
                text: String::new(),
                cols: 0,
                rows: 0,
            },
            false,
        )
    };
    if cached && !action.is_empty() && matches!(card.media.body, Body::Mesh(_)) {
        // Keyboard rotation is a new request against the current file contents.
        // Re-open through Media::load's bounded path checks before rendering so
        // replacing a model cannot leave stale geometry in the card cache.
        drop(cards);
        card.media = Media::load(cwd, paths.clone(), want_pixels, document)?;
        cards = cards_store().lock().map_err(|_| "Preview unavailable.")?;
    }
    if !action.is_empty() {
        if !matches!(card.media.body, Body::Mesh(_)) {
            return Err("Rotate an OBJ or STL file.".into());
        }
        match action {
            "--left" => card.yaw -= 0.3,
            "--right" => card.yaw += 0.3,
            "--up" => card.pitch = (card.pitch - 0.2).max(-1.45),
            "--down" => card.pitch = (card.pitch + 0.2).min(1.45),
            _ => return Err(HELP.into()),
        }
    }
    card.width = width;
    card.max_rows = row_budget(
        crate::interactive::terminal_dimensions().1,
        matches!(card.media.body, Body::Video(_)),
    );
    card.images = images;
    card.fullscreen = fullscreen;
    card.draw();
    let text = card.text.clone();
    if cards.len() >= MAX_CARDS {
        cards.pop_front();
    }
    cards.push_back(card);
    Ok(text)
}

pub(crate) fn command(
    cwd: &Path,
    mut paths: Vec<String>,
    images: Images,
    fullscreen: bool,
    width: usize,
) -> Result<String, Error> {
    let mut action = String::new();
    if paths.first().is_some_and(|p| p.starts_with("--")) {
        action = paths.remove(0)
    }
    if action == "--stop" && paths.is_empty() {
        audio_card::stop_for_redraw();
        return Ok("Audio stopped.".into());
    }
    if paths.is_empty() && matches!(action.as_str(), "" | "--help") {
        return Ok(HELP.into());
    }
    if !matches!(
        action.as_str(),
        "" | "--" | "--open" | "--play" | "--left" | "--right" | "--up" | "--down"
    ) {
        return Err(HELP.into());
    }
    check_paths(&paths)?;
    if matches!(action.as_str(), "--open" | "--play") {
        if paths.len() != 1 {
            return Err("Select one file to open or play.".into());
        }
        if action == "--open" {
            open_local(cwd, &paths[0])?;
            return Ok(format!("Opening {}", safe_text(&paths[0])));
        }
        audio_card::toggle(cwd, &paths[0])?;
        action.clear();
    }
    if action == "--" {
        action.clear()
    }
    render(cwd, paths, "", images, fullscreen, width, &action, true)
}

/// The `/preview` help as `typo preview` takes it. `--stop` is left out: it stops only audio
/// that the same process started.
fn shell_help(text: String) -> String {
    if text != HELP {
        return text;
    }
    let lines: Vec<&str> = text.lines().filter(|line| !line.contains("--stop")).collect();
    lines.join("\n").replace("/preview", "typo preview").replace("Play or stop local audio", "Play local audio")
}

pub(crate) fn cli(args: Vec<String>) -> Result<(), Error> {
    let tty = std::io::stdout().is_terminal();
    let text = command(
        &std::env::current_dir()?,
        args,
        output_images(tty),
        false,
        crate::interactive::terminal_width(),
    )
    .map(shell_help)
    .map_err(|error| Error::from(shell_help(error.to_string())))?;
    if tty {
        println!("{text}");
    } else {
        println!("{}", safe_output(&text));
    }
    while audio_card::running() {
        audio_card::tick();
        std::thread::park_timeout(std::time::Duration::from_millis(80));
    }
    Ok(())
}
fn safe_output(text: &str) -> String {
    crate::interactive::strip_ansi_and_controls(text, true)
}

pub(crate) fn tool_card(
    name: &str,
    result: &Value,
    id: &str,
    images: Images,
    fullscreen: bool,
    width: usize,
) -> Option<String> {
    if !matches!(
        name,
        "generate_image"
            | "capture_screenshot"
            | "preview_media"
            | "preview_3d_model"
            | "look_at_image"
            | "create_video"
            | "resume_video"
            | "image_to_svg"
            | "create_artifact"
            | "mobile_device"
    ) || result["isError"] == true
        || result["details"]["ok"] != true
    {
        return None;
    }
    let paths = request_paths(&result["details"]).ok()?;
    let cwd = std::env::current_dir().ok()?;
    let text = render(
        &cwd,
        paths,
        id,
        images,
        fullscreen,
        width,
        "",
        matches!(name, "image_to_svg" | "create_artifact"),
    )
    .ok()?;
    let note = result["content"]
        .members()
        .filter_map(|p| p["text"].as_str())
        .map(safe_output)
        .collect::<Vec<_>>()
        .join("\n");
    Some(if name.starts_with("preview_") || note.is_empty() {
        text
    } else {
        format!("{text}\n {note}")
    })
}

pub(crate) fn press(
    message: &str,
    row: usize,
    x: usize,
    y: usize,
    width: usize,
) -> Result<Option<Option<Drag>>, Error> {
    let cards = cards_store().lock().map_err(|_| "Preview unavailable.")?;
    for card in cards.iter().rev().filter(|card| card.fullscreen) {
        let Some((prefix, _)) = message.split_once(&card.text) else {
            continue;
        };
        let start = crate::display_rows::display_rows(prefix, width.max(1))
            .len()
            .saturating_sub(1);
        let Some(offset) = row.checked_sub(start) else {
            continue;
        };
        if offset >= card.text.lines().count() || x == 0 {
            continue;
        }
        let in_pixels = offset > 0 && offset <= card.rows;
        let line_width = if in_pixels && card.cols > 0 {
            card.cols
        } else {
            crate::width::visible_width(card.text.lines().nth(offset).unwrap_or(""))
                .saturating_sub(1)
        };
        if x > line_width {
            continue;
        }
        if matches!(card.media.body, Body::Mesh(_)) {
            if !in_pixels || card.cols == 0 {
                continue;
            }
            return Ok(Some(Some(Drag {
                id: card.id.clone(),
                x,
                y,
            })));
        }
        if media_file::remote() {
            continue;
        }
        let count = card.media.paths.len();
        if count > 1 && !in_pixels {
            continue;
        }
        let index = (x - 1) * count / line_width.max(1);
        let path = card.media.paths[index.min(count - 1)].clone();
        let cwd = card.media.cwd.clone();
        let audio = matches!(card.media.body, Body::Audio(_));
        drop(cards);
        if audio {
            audio_card::toggle(&cwd, &path)?;
        } else {
            open_local(&cwd, &path)?;
        }
        return Ok(Some(None));
    }
    Ok(None)
}

pub(crate) fn rotate(drag: &mut Drag, x: usize, y: usize) -> Option<Change> {
    let dx = x as f32 - drag.x as f32;
    let dy = y as f32 - drag.y as f32;
    if dx == 0. && dy == 0. {
        return None;
    }
    (drag.x, drag.y) = (x, y);
    let mut cards = cards_store().lock().ok()?;
    let card = cards.iter_mut().find(|card| card.id == drag.id)?;
    card.yaw += dx * 0.14;
    card.pitch = (card.pitch + dy * 0.10).clamp(-1.45, 1.45);
    card.update()
}
pub(crate) fn update_audio() -> Vec<Change> {
    let Ok(mut cards) = cards_store().lock() else {
        return Vec::new();
    };
    cards
        .iter_mut()
        .filter(|c| c.fullscreen && matches!(c.media.body, Body::Audio(_)))
        .filter_map(Card::update)
        .collect()
}
pub(crate) fn resize(width: usize) -> Vec<Change> {
    let Ok(mut cards) = cards_store().lock() else {
        return Vec::new();
    };
    let height = crate::interactive::terminal_dimensions().1;
    cards
        .iter_mut()
        .filter(|c| c.fullscreen)
        .filter_map(|c| {
            let rows = row_budget(height, matches!(c.media.body, Body::Video(_)));
            if c.width == width && c.max_rows == rows {
                return None;
            }
            c.width = width;
            c.max_rows = rows;
            c.update()
        })
        .collect()
}
pub(crate) fn clear() {
    audio_card::stop();
    if let Ok(mut cards) = cards_store().lock() {
        cards.clear()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_height_follows_the_terminal_and_preserves_space_for_input() {
        assert_eq!(row_budget(24, false), 16);
        assert_eq!(row_budget(60, false), 24);
        assert_eq!(row_budget(60, true), 18);
        assert!(row_budget(10, false) < 10);
        assert!(row_budget(0, true) > 0);
    }

    #[test]
    fn preview_actions_keep_a_keyboard_shortcut_on_narrow_screens() {
        let keyboard = "/preview --left FILE";
        assert_eq!(
            action_hint(false, 100, "Drag to rotate", keyboard),
            keyboard
        );
        assert_eq!(action_hint(true, 30, "Drag to rotate", keyboard), keyboard);
        assert_eq!(
            action_hint(true, 41, "Drag to rotate", keyboard),
            "Drag to rotate · /preview --left FILE"
        );
    }

    #[test]
    fn keyboard_rotation_reloads_mesh_replaced_at_the_same_path() {
        let root = std::env::temp_dir().join(format!(
            "typo-mesh-refresh-{}",
            crate::freepi::new_uuid()
        ));
        std::fs::create_dir(&root).unwrap();
        let file = root.join("model.obj");
        let first = "v 0 0 0\nv 2 0 0\nv 0 3 0\nf 1 2 3\n";
        let replacement = "v 0 0 0\nv 5 0 0\nv 0 7 0\nf 1 2 3\n";
        std::fs::write(&file, first).unwrap();
        let images = Images::default();
        let initial = command(&root, vec!["model.obj".into()], images.clone(), false, 80).unwrap();
        assert!(initial.contains("2.00 × 3.00 × 0.00"), "{initial}");
        std::fs::write(&file, replacement).unwrap();
        let refreshed = command(
            &root,
            vec!["--right".into(), "model.obj".into()],
            images,
            false,
            80,
        )
        .unwrap();
        assert!(refreshed.contains("5.00 × 7.00 × 0.00"), "{refreshed}");
        clear();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn keyboard_rotation_uses_the_newest_matching_mesh_card() {
        let root = std::env::temp_dir().join(format!(
            "typo-mesh-latest-{}",
            crate::freepi::new_uuid()
        ));
        std::fs::create_dir(&root).unwrap();
        std::fs::write(
            root.join("model.obj"),
            "v 0 0 0\nv 2 0 0\nv 0 3 0\nf 1 2 3\n",
        )
        .unwrap();
        clear();
        let media = || Media::load(&root, vec!["model.obj".into()], false, false).unwrap();
        let card = |id: &str, yaw: f32| Card {
            id: id.into(),
            media: media(),
            images: Images::default(),
            width: 80,
            fullscreen: false,
            max_rows: 0,
            yaw,
            pitch: -0.42,
            text: String::new(),
            cols: 0,
            rows: 0,
        };
        {
            let mut cards = cards_store().lock().unwrap();
            cards.push_back(card("older", -0.8));
            cards.push_back(card("newer", 1.1));
        }
        command(
            &root,
            vec!["--right".into(), "model.obj".into()],
            Images::default(),
            false,
            80,
        )
        .unwrap();
        let cards = cards_store().lock().unwrap();
        let older = cards.iter().find(|card| card.id == "older").unwrap();
        let newer = cards.iter().find(|card| card.id == "newer").unwrap();
        assert!((older.yaw - -0.8).abs() < f32::EPSILON);
        assert!((newer.yaw - 1.4).abs() < 0.0001);
        drop(cards);
        clear();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_shell_command_help_shows_shell_commands() {
        let help = shell_help(HELP.into());
        assert!(help.contains("typo preview FILE") && !help.contains("/preview") && !help.contains("--stop"), "{help}");
        assert_eq!(shell_help("Audio stopped.".into()), "Audio stopped.");
    }
}
