//! Materialize short video references from user supplied HTTP(S) links.
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::Stdio,
    thread,
    time::{Duration, Instant},
};

const MAX_LINKS: usize = 3;
const MAX_BYTES: u64 = 80 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(120);

pub(crate) struct References {
    pub(crate) args: json::JsonValue,
    pub(crate) labels: Vec<String>,
    dir: Option<PathBuf>,
}

impl Drop for References {
    fn drop(&mut self) {
        if let Some(dir) = self.dir.take() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

fn err(s: impl Into<String>) -> crate::Error {
    io::Error::new(io::ErrorKind::InvalidInput, s.into()).into()
}

fn ms(v: f64) -> Result<i64, crate::Error> {
    if !v.is_finite() || v < 0.0 || v > 86_400.0 {
        return Err(err(
            "Video link times must be finite, nonnegative, and at most 24 hours.",
        ));
    }
    Ok((v * 1000.0).round() as i64)
}

fn stamp(ms: i64) -> String {
    format!("{:.3}", ms as f64 / 1000.0)
}

fn executable(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let binary = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(&binary))
        .find(|p| p.is_file())
}

fn size(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| {
            let p = e.path();
            fs::symlink_metadata(&p)
                .ok()
                .map(|m| {
                    if m.file_type().is_dir() {
                        size(&p)
                    } else {
                        m.len()
                    }
                })
                .unwrap_or(0)
        })
        .sum()
}

fn run(
    program: &Path,
    args: &[String],
    cwd: &Path,
    input: Option<&str>,
    cancel: &crate::provider::Cancellation,
) -> Result<(), crate::Error> {
    if cancel.aborted() {
        return Err(err("Video reference preparation cancelled."));
    }
    let mut command = crate::media_file::command(program);
    command
        .args(args)
        .current_dir(cwd)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    crate::harness::process::configure_isolated_process_group(&mut command);
    let mut child = command.spawn()?;
    // yt-dlp can own FFmpeg subprocesses. Reap the whole group on timeout
    // or cancellation, including failures while delivering the input.
    let finish = |child: &mut std::process::Child| {
        crate::harness::process::terminate_process_group(child.id(), Duration::from_millis(200));
        let _ = child.kill();
        let _ = child.wait();
    };
    if let Some(url) = input {
        let result = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("Missing video input pipe."))
            .and_then(|mut pipe| writeln!(pipe, "{url}"));
        if let Err(error) = result {
            finish(&mut child);
            return Err(error.into());
        }
    }
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => return Err(err("Video reference tool failed.")),
            Err(error) => {
                finish(&mut child);
                return Err(error.into());
            }
            Ok(None) => {}
        }
        let reason = if cancel.aborted() {
            "Video reference preparation cancelled."
        } else if start.elapsed() > TIMEOUT {
            "Video reference tool timed out."
        } else if size(cwd) > MAX_BYTES {
            "Video download exceeded the 80 MiB limit."
        } else {
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        finish(&mut child);
        return Err(err(reason));
    }
}

fn private_dir(cwd: &Path) -> Result<PathBuf, crate::Error> {
    let cwd = cwd.canonicalize()?;
    for _ in 0..16 {
        let mut token = [0u8; 16];
        getrandom::getrandom(&mut token)
            .map_err(|_| err("Could not create private video folder."))?;
        let name = token.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let path = cwd.join(format!(".typo-vref-{name}"));
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = fs::DirBuilder::new();
            builder.mode(0o700);
            builder
        };
        #[cfg(not(unix))]
        let builder = fs::DirBuilder::new();
        match builder.create(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(err("Could not create private video folder."))
}

pub(crate) fn prepare(
    cwd: &Path,
    args: &json::JsonValue,
    cancel: &crate::provider::Cancellation,
) -> Result<References, crate::Error> {
    let mut cleaned = args.clone();
    let links = cleaned["reference_video_links"].clone();
    cleaned.remove("reference_video_links");
    cleaned.remove("reference_video_labels");
    let mut labels = Vec::new();
    let mut originals: Vec<json::JsonValue> =
        cleaned["reference_videos"].members().cloned().collect();
    if links.is_null() || links.members().next().is_none() {
        return Ok(References {
            args: cleaned,
            labels,
            dir: None,
        });
    }
    if !crate::process_env::model_network_enabled() {
        return Err(err("Video link downloads are unavailable offline."));
    }
    let links: Vec<_> = links.members().cloned().collect();
    if links.len() > MAX_LINKS || originals.len() + links.len() > MAX_LINKS {
        return Err(err("At most three reference videos are allowed."));
    }
    let ytdlp = executable("yt-dlp")
        .ok_or_else(|| err("yt-dlp is required to download video references."))?;
    let ffmpeg = executable("ffmpeg")
        .ok_or_else(|| err("ffmpeg is required to prepare video references."))?;
    let mut validated = Vec::new();
    let mut total_ms = 0i64;
    for link in &links {
        let raw = link["url"]
            .as_str()
            .ok_or_else(|| err("Each video link needs a URL and start/end times."))?
            .trim();
        let url =
            url::Url::parse(raw).map_err(|_| err("Video link must be a valid HTTP(S) URL."))?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(err(
                "Video link must be a valid HTTP(S) URL without embedded credentials.",
            ));
        }
        let start = ms(link["start_seconds"]
            .as_f64()
            .ok_or_else(|| err("Each video link needs numeric start/end times."))?)?;
        let end = ms(link["end_seconds"]
            .as_f64()
            .ok_or_else(|| err("Each video link needs numeric start/end times."))?)?;
        if end <= start || end - start > 60_000 {
            return Err(err(
                "Video link range must be positive and no longer than 60 seconds.",
            ));
        }
        total_ms += end - start;
        validated.push((url, start, end));
    }
    if total_ms > 120_000 {
        return Err(err("Combined linked video sections exceed two minutes."));
    }
    let dir = private_dir(cwd)?;
    let outcome = (|| -> Result<(), crate::Error> {
        for (i, (url, start, end)) in validated.iter().enumerate() {
            if cancel.aborted() {
                return Err(err("Video reference preparation cancelled."));
            }
            let base = format!("clip-{i}");
            let output = dir.join(format!("{base}.dl.%(ext)s"));
            run(
                &ytdlp,
                &[
                    "--ignore-config".into(),
                    "--no-plugin-dirs".into(),
                    "--no-cache-dir".into(),
                    "--no-cookies-from-browser".into(),
                    "--no-progress".into(),
                    "--download-sections".into(),
                    format!("*{}-{}", stamp(*start), stamp(*end)),
                    "--force-keyframes-at-cuts".into(),
                    "--max-filesize".into(),
                    "60M".into(),
                    "-f".into(),
                    "bv*[height<=720]+ba/b[height<=720]/bv*+ba/b".into(),
                    "--no-playlist".into(),
                    "--playlist-items".into(),
                    "1".into(),
                    "-o".into(),
                    output.to_string_lossy().into_owned(),
                    "--batch-file".into(),
                    "-".into(),
                ],
                &dir,
                Some(url.as_str()),
                cancel,
            )?;
            let mut produced: Vec<_> = fs::read_dir(&dir)?
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name().is_some_and(|n| {
                        n.to_string_lossy().starts_with(&format!("{base}.dl."))
                            && !n.to_string_lossy().ends_with(".part")
                    })
                })
                .collect();
            produced.sort();
            if produced.len() != 1 {
                return Err(err("Video link did not produce exactly one clip."));
            }
            let out = dir.join(format!("{base}.mp4"));
            run(
                &ffmpeg,
                &[
                    "-nostdin".into(), "-hide_banner".into(), "-loglevel".into(), "error".into(),
                    "-n".into(), "-protocol_whitelist".into(), "file,pipe".into(),
                    "-format_whitelist".into(), "mov,matroska,webm,avi,mpegts,flv".into(),
                    "-i".into(), produced[0].to_string_lossy().into_owned(),
                    "-t".into(), stamp(end-start), "-vf".into(),
                    "scale=w='min(1280,iw)':h='min(720,ih)':force_original_aspect_ratio=decrease,scale=trunc(iw/2)*2:trunc(ih/2)*2".into(),
                    "-c:v".into(), "libx264".into(), "-preset".into(), "veryfast".into(),
                    "-crf".into(), "23".into(), "-c:a".into(), "aac".into(),
                    "-movflags".into(), "+faststart".into(), out.to_string_lossy().into_owned(),
                ],
                &dir,
                None,
                cancel,
            )?;
            let size = fs::metadata(&out)?.len();
            if size == 0 || size > MAX_BYTES {
                return Err(err(
                    "Prepared video clip is empty or exceeds the 80 MB limit.",
                ));
            }
            // Keep every converted clip until load_videos has read the whole set.
            fs::remove_file(&produced[0])?;
            originals.push(json::JsonValue::String(
                out.strip_prefix(cwd.canonicalize()?)?
                    .to_string_lossy()
                    .into_owned(),
            ));
            let host = url.host_str().unwrap_or("video");
            labels.push(format!(
                "Camera reference: {host} {}–{}",
                stamp(*start),
                stamp(*end)
            ));
        }
        Ok(())
    })();
    if let Err(e) = outcome {
        let _ = fs::remove_dir_all(&dir);
        return Err(e);
    }
    cleaned["reference_videos"] = originals.into();
    Ok(References {
        args: cleaned,
        labels,
        dir: Some(dir),
    })
}
