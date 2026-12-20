//! Project media is decoded locally. Only small, structured facts go in tool
//! results and session logs. The terminal owns the pixels and playback state.
mod view;
pub(crate) use view::{
    Change, Drag, clear, cli, command, press, resize, rotate, tool_card, update_audio,
};

use crate::{Error, audio_card, image_render, media_file, mesh, video_card};
use image_codec::RgbaImage;
use json::{JsonValue as Value, object};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
};

enum Body {
    Image(RgbaImage),
    Audio(audio_card::Audio),
    Video(Option<RgbaImage>),
    Mesh(mesh::Mesh),
    Document,
}

struct Media {
    paths: Vec<String>,
    cwd: PathBuf,
    title: String,
    summary: String,
    body: Body,
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn safe_text(s: &str) -> String {
    crate::interactive::strip_ansi_and_controls(s, false)
}

fn thumbnail(px: RgbaImage, limit: u32) -> RgbaImage {
    let (w, h) = px.dimensions();
    if w.max(h) <= limit {
        return px;
    }
    let scale = limit as f64 / w.max(h) as f64;
    image_codec::imageops::thumbnail(
        &px,
        ((w as f64 * scale) as u32).max(1),
        ((h as f64 * scale) as u32).max(1),
    )
}

fn load_image(cwd: &Path, path: &str, limit: u32) -> Result<(RgbaImage, String), Error> {
    let (_, bytes, mime) = media_file::open_image(cwd, path, media_file::IMAGE_LIMIT)?;
    let pixels = image_render::decode_rgba(&bytes)
        .ok_or("Image could not be decoded within the 4096 pixel limit.")?;
    let info = format!(
        "{} · {} × {}",
        mime.trim_start_matches("image/").to_ascii_uppercase(),
        pixels.width(),
        pixels.height()
    );
    Ok((thumbnail(pixels, limit), info))
}

fn request_paths(args: &Value) -> Result<Vec<String>, Error> {
    if !args["path"].is_null() && !args["paths"].is_null() {
        return Err("Choose path or paths.".into());
    }
    let paths = if let Some(path) = args["path"].as_str() {
        vec![path.to_string()]
    } else if args["paths"].is_array() && args["paths"].len() <= 4 {
        args["paths"]
            .members()
            .map(|p| {
                p.as_str()
                    .map(str::to_owned)
                    .ok_or("Expected an image path.")
            })
            .collect::<Result<Vec<_>, _>>()?
    } else {
        return Err("Choose one media file or up to four images.".into());
    };
    check_paths(&paths)?;
    Ok(paths)
}

fn check_paths(paths: &[String]) -> Result<(), Error> {
    if !(1..=4).contains(&paths.len())
        || paths
            .iter()
            .any(|s| s.is_empty() || s.len() > 4096 || s.chars().any(char::is_control))
    {
        return Err("Choose one project file or up to four images with valid paths.".into());
    }
    Ok(())
}

impl Media {
    fn load(
        cwd: &Path,
        paths: Vec<String>,
        pixels: bool,
        allow_document: bool,
    ) -> Result<Self, Error> {
        check_paths(&paths)?;
        let path = &paths[0];
        let ext = extension(Path::new(path));
        let files = paths
            .iter()
            .map(|s| {
                safe_text(
                    Path::new(s)
                        .file_name()
                        .and_then(|p| p.to_str())
                        .unwrap_or(s),
                )
            })
            .collect::<Vec<_>>();
        let title = files.join("  ·  ");
        let (summary, body) = if paths.len() > 1 {
            let images = paths
                .iter()
                .map(|p| load_image(cwd, p, 360).map(|(image, _)| image))
                .collect::<Result<Vec<_>, _>>()?;
            let grid =
                image_render::compose_image_grid(&images, image_render::GridOptions::default())
                    .ok_or("No images to compare.")?;
            (
                format!(
                    "{} images · {} × {} grid",
                    paths.len(),
                    grid.columns,
                    grid.rows
                ),
                Body::Image(grid.image),
            )
        } else {
            match ext.as_str() {
                "obj" | "stl" => {
                    const LIMIT: u64 = 25 * 1024 * 1024;
                    let (_, file) = media_file::open(cwd, path, LIMIT)?;
                    let model = mesh::parse(&media_file::read(file, LIMIT)?, &ext)
                        .map_err(|why| format!("Cannot preview this model ({why})."))?;
                    let [x, y, z] =
                        std::array::from_fn(|i| model.max[i] as f64 - model.min[i] as f64);
                    (
                        format!(
                            "{} · {} {} · {x:.2} × {y:.2} × {z:.2}",
                            model.format.to_ascii_uppercase(),
                            model.triangles(),
                            if model.triangles() == 1 {
                                "triangle"
                            } else {
                                "triangles"
                            }
                        ),
                        Body::Mesh(model),
                    )
                }
                "wav" | "mp3" | "m4a" | "aac" | "ogg" | "flac" | "opus" => {
                    let audio = audio_card::load(cwd, path)?;
                    (audio.summary.clone(), Body::Audio(audio))
                }
                "mp4" | "mov" | "m4v" | "webm" | "mkv" | "avi" => {
                    let video = video_card::inspect(cwd, path, pixels)?;
                    let frames = video
                        .storyboard
                        .as_deref()
                        .and_then(image_render::decode_rgba);
                    (video.metadata, Body::Video(frames))
                }
                "html" | "svg" if allow_document => {
                    let (_, file) = media_file::open(cwd, path, media_file::IMAGE_LIMIT)?;
                    (
                        format!(
                            "{} · {} bytes",
                            ext.to_ascii_uppercase(),
                            file.metadata()?.len()
                        ),
                        Body::Document,
                    )
                }
                _ => {
                    let (image, summary) = load_image(cwd, path, 1000)?;
                    (summary, Body::Image(image))
                }
            }
        };
        Ok(Self {
            cwd: cwd.to_owned(),
            paths,
            title,
            summary,
            body,
        })
    }
}

pub(crate) fn preview(cwd: &Path, name: &str, args: &Value) -> Result<Value, Error> {
    let paths = request_paths(args)?;
    if name == "preview_3d_model"
        && (paths.len() != 1 || !matches!(extension(Path::new(&paths[0])).as_str(), "obj" | "stl"))
    {
        return Err("Choose an OBJ or STL file.".into());
    }
    let media = Media::load(cwd, paths, false, false)?;
    let mut details = object! {ok:true};
    if media.paths.len() == 1 {
        details["path"] = media.paths[0].as_str().into()
    } else {
        details["paths"] = media.paths.clone().into()
    }
    if let Body::Mesh(m) = &media.body {
        details["triangleCount"] = m.triangles().into();
        details["format"] = m.format.into();
        details["bounds"] = object! {min:m.min.to_vec(),max:m.max.to_vec()};
    }
    let text = format!("{} · {}", media.title, media.summary);
    Ok(object! {content:[{type:"text",text:text.as_str()}],details:details})
}

/// Recheck the target at click time. A file can have been replaced since the
/// card was drawn. Never dispatch a program based on an untrusted extension.
pub(crate) fn open_local(cwd: &Path, path: &str) -> Result<(), Error> {
    if media_file::remote() {
        return Err("A local viewer is unavailable over SSH.".into());
    }
    let real = match extension(Path::new(path)).as_str() {
        "mp4" | "mov" | "m4v" | "webm" | "mkv" | "avi" => {
            video_card::inspect(cwd, path, false)?.real_path
        }
        "svg" | "html" => {
            let (real, _) = media_file::open(cwd, path, media_file::IMAGE_LIMIT)?;
            if !matches!(extension(&real).as_str(), "svg" | "html") {
                return Err("Document type changed.".into());
            }
            real
        }
        _ => {
            let (real, bytes, mime) = media_file::open_image(cwd, path, media_file::IMAGE_LIMIT)?;
            if !matches!(
                (extension(&real).as_str(), mime),
                ("png", "image/png")
                    | ("jpg" | "jpeg", "image/jpeg")
                    | ("gif", "image/gif")
                    | ("webp", "image/webp")
                    | ("bmp", "image/bmp")
            ) || image_render::decode_rgba(&bytes).is_none()
            {
                return Err("Image type does not match its filename.".into());
            }
            real
        }
    };
    #[cfg(target_os = "macos")]
    let mut cmd = media_file::command("/usr/bin/open");
    #[cfg(windows)]
    let mut cmd = {
        let mut cmd = media_file::command("rundll32.exe");
        cmd.arg("url.dll,FileProtocolHandler");
        cmd
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut cmd = media_file::command("xdg-open");
    let mut child = cmd
        .arg(real)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
