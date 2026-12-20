//! Local video metadata and bounded storyboard extraction for the terminal card.
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const MAX_VIDEO_BYTES: u64 = 500 * 1024 * 1024;
const TOOL_TIMEOUT: Duration = Duration::from_secs(5);
const PROBE_LIMIT: u64 = 256 * 1024;
const STORYBOARD_LIMIT: u64 = 8 * 1024 * 1024;

pub(crate) struct Video {
    pub real_path: PathBuf,
    pub metadata: String,
    pub storyboard: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Mp4,
    Webm,
    Avi,
}

impl Format {
    fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::Webm => "WebM",
            Self::Avi => "AVI",
        }
    }
    fn demuxer(self) -> &'static str {
        match self {
            Self::Mp4 => "mov",
            Self::Webm => "matroska",
            Self::Avi => "avi",
        }
    }
    fn extension_ok(self, ext: &str) -> bool {
        match self {
            Self::Mp4 => matches!(ext, ".mp4" | ".mov" | ".m4v"),
            Self::Webm => matches!(ext, ".webm" | ".mkv"),
            Self::Avi => ext == ".avi",
        }
    }
}

fn sniff(header: &[u8]) -> Option<Format> {
    if header.get(4..8) == Some(b"ftyp") {
        Some(Format::Mp4)
    } else if header.starts_with(b"\x1a\x45\xdf\xa3") {
        Some(Format::Webm)
    } else if header.starts_with(b"RIFF") && header.get(8..12) == Some(b"AVI ") {
        Some(Format::Avi)
    } else {
        None
    }
}

pub(crate) fn inspect(cwd: &Path, path: &str, want_pixels: bool) -> Result<Video, crate::Error> {
    let (real_path, mut file) = crate::media_file::open(cwd, path, MAX_VIDEO_BYTES)?;
    let mut header = [0u8; 16];
    let n = file.read(&mut header)?;
    let format =
        sniff(&header[..n]).ok_or_else(|| crate::Error::from("Unsupported video format"))?;
    let extension = real_path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default();
    let extension = format!(".{}", extension.to_ascii_lowercase());
    if !format.extension_ok(&extension) {
        return Err("Video extension does not match its container format".into());
    }
    let size = file.metadata()?.len();
    let metadata = probe(&real_path, format).unwrap_or_default();
    let summary = format_metadata(format, &metadata, size);
    let storyboard = if want_pixels {
        extract(&real_path, format, metadata.duration)
    } else {
        None
    };
    Ok(Video {
        real_path,
        metadata: summary,
        storyboard,
    })
}

#[derive(Default)]
struct Meta {
    width: Option<u32>,
    height: Option<u32>,
    duration: Option<f64>,
    fps: Option<f64>,
}

fn probe(path: &Path, format: Format) -> Option<Meta> {
    let args = [
        "-v",
        "error",
        "-f",
        format.demuxer(),
        "-protocol_whitelist",
        "file",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=width,height,r_frame_rate:format=duration",
        "-of",
        "json",
    ];
    let output = run_bounded("ffprobe", &args, path, PROBE_LIMIT)?;
    let parsed = json::parse(std::str::from_utf8(&output).ok()?).ok()?;
    let stream = &parsed["streams"][0];
    let width = stream["width"].as_u32().filter(|n| *n > 0);
    let height = stream["height"].as_u32().filter(|n| *n > 0);
    let duration = parsed["format"]["duration"]
        .as_str()
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|n| n.is_finite() && *n > 0.0);
    let fps = stream["r_frame_rate"].as_str().and_then(parse_fps);
    Some(Meta {
        width,
        height,
        duration,
        fps,
    })
}

fn parse_fps(raw: &str) -> Option<f64> {
    let (num, den) = raw.split_once('/').unwrap_or((raw, "1"));
    let num: f64 = num.parse().ok()?;
    let den: f64 = den.parse().ok()?;
    let fps = num / den;
    (fps.is_finite() && fps > 0.0).then_some((fps * 10.0).round() / 10.0)
}

fn format_metadata(format: Format, meta: &Meta, bytes: u64) -> String {
    let mut parts = vec![format.label().to_owned()];
    if let (Some(w), Some(h)) = (meta.width, meta.height) {
        parts.push(format!("{w}×{h}"));
    }
    if let Some(seconds) = meta.duration {
        if seconds < 60.0 {
            parts.push(format!("{seconds:.1}s"));
        } else {
            let rounded = seconds.round() as u64;
            parts.push(format!("{}m{:02}s", rounded / 60, rounded % 60));
        }
    }
    if let Some(fps) = meta.fps {
        parts.push(format!("{}fps", fps));
    }
    if parts.len() == 1 {
        parts.push(if bytes >= 1024 * 1024 {
            format!("{:.1} MB", bytes as f64 / 1_048_576.0)
        } else {
            format!("{} KB", bytes.div_ceil(1024))
        });
    }
    parts.join(" · ")
}

fn run_bounded(program: &str, args: &[&str], input: &Path, limit: u64) -> Option<Vec<u8>> {
    let mut command = crate::media_file::command(program);
    command
        .args(args)
        .arg(input)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    run_stdout(command, limit)
}

pub(crate) fn run_stdout(mut command: Command, limit: u64) -> Option<Vec<u8>> {
    let mut child = command.spawn().ok()?;
    let stdout = child.stdout.take()?;
    // Drain on a reader thread while polling the child, retaining at most `limit` bytes.
    let reader = std::thread::spawn(move || {
        let mut stdout = stdout;
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let n = stdout.read(&mut chunk).ok()?;
            if n == 0 {
                break;
            }
            if bytes.len().saturating_add(n) > limit as usize {
                return None;
            }
            bytes.extend_from_slice(&chunk[..n]);
        }
        Some(bytes)
    });
    if !wait_timeout(&mut child) {
        return None;
    }
    reader.join().ok()?
}

fn wait_timeout(child: &mut Child) -> bool {
    let deadline = Instant::now() + TOOL_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn extract(path: &Path, format: Format, duration: Option<f64>) -> Option<Vec<u8>> {
    let mut command = crate::media_file::command("ffmpeg");
    command.args(["-nostdin", "-v", "error", "-filter_complex_threads", "1"]);
    let scale = "scale=320:180:force_original_aspect_ratio=decrease,pad=320:180:(ow-iw)/2:(oh-ih)/2:color=0x16161c";
    let input = |c: &mut Command| {
        c.args([
            "-threads",
            "1",
            "-f",
            format.demuxer(),
            "-protocol_whitelist",
            "file",
            "-i",
        ])
        .arg(path);
    };
    if let Some(d) = duration.filter(|v| *v > 1.0) {
        let mut graph = String::new();
        for (i, frac) in [0.08, 0.35, 0.65, 0.90].iter().enumerate() {
            command.args(["-ss", &format!("{:.3}", d * frac)]);
            input(&mut command);
            graph.push_str(&format!("[{i}:v:0]{scale}[v{i}];"));
        }
        graph.push_str(
            "[v0][v1][v2][v3]xstack=inputs=4:layout=0_0|w0+6_0|0_h0+6|w0+6_h0+6:fill=0x16161c[out]",
        );
        command.args(["-filter_complex", &graph, "-map", "[out]"]);
    } else {
        input(&mut command);
        command.args(["-vf", &format!("{scale},tile=2x2:padding=6:color=0x16161c")]);
    }
    command
        .args([
            "-frames:v",
            "1",
            "-threads",
            "1",
            "-f",
            "image2pipe",
            "-vcodec",
            "png",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    run_stdout(command, STORYBOARD_LIMIT).filter(|bytes| valid_png(bytes))
}

fn valid_png(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        && bytes.len() >= 24
        && bytes.get(12..16) == Some(b"IHDR")
}

#[cfg(test)]
mod tests {
    use super::{Format, Meta, format_metadata, parse_fps, sniff};

    #[test]
    fn recognizes_container_headers_and_rejects_non_video_headers() {
        assert_eq!(sniff(b"\0\0\0\x18ftypisom"), Some(Format::Mp4));
        assert_eq!(
            sniff(b"\x1a\x45\xdf\xa3\x93\x42\x82\x88"),
            Some(Format::Webm)
        );
        assert_eq!(sniff(b"RIFF\0\0\0\0AVI "), Some(Format::Avi));
        assert_eq!(sniff(b"#EXTM3U\n"), None);
    }

    #[test]
    fn parses_fractional_frame_rates_without_accepting_invalid_values() {
        assert_eq!(parse_fps("24000/1001"), Some(24.0));
        assert_eq!(parse_fps("30"), Some(30.0));
        assert_eq!(parse_fps("1/0"), None);
        assert_eq!(parse_fps("nan/1"), None);
    }

    #[test]
    fn formats_metadata_and_falls_back_to_file_size() {
        let meta = Meta {
            width: Some(1920),
            height: Some(1080),
            duration: Some(2.1),
            fps: Some(24.0),
        };
        assert_eq!(
            format_metadata(Format::Mp4, &meta, 100),
            "MP4 · 1920×1080 · 2.1s · 24fps"
        );
        assert_eq!(
            format_metadata(Format::Webm, &Meta::default(), 2_097_152),
            "WebM · 2.0 MB"
        );
    }
}
