//! Zero-dependency terminal audio waveform card + safe local OS audio playback.
//!
//! Parses standard PCM (8/16/24/32-bit) and 32-bit IEEE float `.wav` files
//! directly in Rust to compute a peak-normalized mono envelope rendered with
//! Unicode bars (`▁▂▃▄▅▆▇█`) inside a framed card. Works in every terminal
//! (Kitty, Ghostty, VS Code, Windows Terminal, tmux, SSH). Clicking toggles
//! local playback via the OS native player (disabled over SSH).

use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{LazyLock, Mutex};

pub const MAX_AUDIO_BYTES: usize = 50 * 1024 * 1024;
const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioFormat {
    Wav,
    Mp3,
    Flac,
    Ogg,
    M4a,
}

impl AudioFormat {
    pub fn as_upper(self) -> &'static str {
        match self {
            Self::Wav => "WAV",
            Self::Mp3 => "MP3",
            Self::Flac => "FLAC",
            Self::Ogg => "OGG",
            Self::M4a => "M4A",
        }
    }

    pub fn allowed_extensions(self) -> &'static [&'static str] {
        match self {
            Self::Wav => &["wav"],
            Self::Mp3 => &["mp3"],
            Self::Flac => &["flac"],
            Self::Ogg => &["ogg", "opus"],
            Self::M4a => &["m4a", "aac", "mp4"],
        }
    }
}

/// Sniff audio container format from magic bytes (never trusts extensions alone).
pub fn sniff_audio_format(bytes: &[u8]) -> Option<AudioFormat> {
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return Some(AudioFormat::Wav);
    }
    if bytes.len() >= 4 && &bytes[0..4] == b"fLaC" {
        return Some(AudioFormat::Flac);
    }
    if bytes.len() >= 4 && &bytes[0..4] == b"OggS" {
        return Some(AudioFormat::Ogg);
    }
    if bytes.len() >= 8 && &bytes[4..8] == b"ftyp" {
        return Some(AudioFormat::M4a);
    }
    if (bytes.len() >= 3 && &bytes[0..3] == b"ID3")
        || (bytes.len() >= 2 && bytes[0] == 0xff && (bytes[1] & 0xe0) == 0xe0)
    {
        return Some(AudioFormat::Mp3);
    }
    None
}

#[derive(Clone, Debug)]
pub struct ParsedWav {
    pub sample_rate: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
    pub duration_sec: f64,
    /// Mono peak-normalized amplitudes in `[0.0, 1.0]`.
    pub envelope: Vec<f32>,
}

/// Pure-Rust WAV parser supporting PCM (8/16/24/32-bit) and 32-bit IEEE float.
pub fn parse_wav(bytes: &[u8], max_buckets: usize) -> Option<ParsedWav> {
    if sniff_audio_format(bytes) != Some(AudioFormat::Wav) || bytes.len() < 44 {
        return None;
    }

    let mut audio_format = 0_u16;
    let mut channels = 0_u16;
    let mut sample_rate = 0_u32;
    let mut bits_per_sample = 0_u16;
    let mut data_start = None;
    let mut data_len = 0_usize;

    let mut off = 12_usize;
    while off + 8 <= bytes.len() {
        let id = &bytes[off..off + 4];
        let size = u32::from_le_bytes(bytes[off + 4..off + 8].try_into().ok()?) as usize;
        let body = off + 8;
        if body > bytes.len() {
            break;
        }
        let avail = size.min(bytes.len() - body);
        if id == b"fmt " && avail >= 16 {
            audio_format = u16::from_le_bytes(bytes[body..body + 2].try_into().ok()?);
            channels = u16::from_le_bytes(bytes[body + 2..body + 4].try_into().ok()?);
            sample_rate = u32::from_le_bytes(bytes[body + 4..body + 8].try_into().ok()?);
            bits_per_sample = u16::from_le_bytes(bytes[body + 14..body + 16].try_into().ok()?);
        } else if id == b"data" {
            data_start = Some(body);
            data_len = avail;
            break;
        }
        off = body.saturating_add(size).saturating_add(size & 1);
    }

    let data_start = data_start?;
    if channels == 0
        || channels > 16
        || sample_rate == 0
        || sample_rate > 384_000
        || (audio_format != 1 && audio_format != 3)
    {
        return None;
    }

    let bytes_per_sample = usize::from(bits_per_sample / 8);
    if (audio_format == 1 && !matches!(bytes_per_sample, 1 | 2 | 3 | 4))
        || (audio_format == 3 && bytes_per_sample != 4)
    {
        return None;
    }

    let frame_bytes = bytes_per_sample.checked_mul(usize::from(channels))?;
    if frame_bytes == 0 {
        return None;
    }
    let total_frames = data_len / frame_bytes;
    if total_frames == 0 {
        return None;
    }

    let buckets = total_frames.min(max_buckets.max(8)).max(8.min(total_frames));
    let mut envelope = vec![0.0_f32; buckets];

    let read_sample_abs = |byte_offset: usize| -> f32 {
        if audio_format == 3 {
            let v = f32::from_le_bytes([
                bytes[byte_offset],
                bytes[byte_offset + 1],
                bytes[byte_offset + 2],
                bytes[byte_offset + 3],
            ]);
            return if v.is_finite() { v.abs().min(1.0) } else { 0.0 };
        }
        match bytes_per_sample {
            1 => ((f32::from(bytes[byte_offset]) - 128.0) / 128.0).abs(),
            2 => {
                let v = i16::from_le_bytes([bytes[byte_offset], bytes[byte_offset + 1]]);
                (f32::from(v) / 32768.0).abs()
            }
            3 => {
                let mut v = i32::from(bytes[byte_offset])
                    | (i32::from(bytes[byte_offset + 1]) << 8)
                    | (i32::from(bytes[byte_offset + 2]) << 16);
                if (v & 0x0080_0000) != 0 {
                    v |= !0x00ff_ffff;
                }
                (v as f32 / 8_388_608.0).abs()
            }
            _ => {
                let v = i32::from_le_bytes([
                    bytes[byte_offset],
                    bytes[byte_offset + 1],
                    bytes[byte_offset + 2],
                    bytes[byte_offset + 3],
                ]);
                (v as f64 / 2_147_483_648.0).abs() as f32
            }
        }
    };

    for (b, slot) in envelope.iter_mut().enumerate() {
        let f0 = (b * total_frames) / buckets;
        let f1 = (((b + 1) * total_frames) / buckets).max(f0 + 1).min(total_frames);
        // Stride large buckets so 50 MB WAVs parse in <10ms.
        let step = ((f1 - f0) / 128).max(1);
        let mut peak = 0.0_f32;
        let mut f = f0;
        while f < f1 {
            let frame_off = data_start + f * frame_bytes;
            for ch in 0..usize::from(channels) {
                let s = read_sample_abs(frame_off + ch * bytes_per_sample);
                if s > peak {
                    peak = s;
                }
            }
            f += step;
        }
        *slot = peak.min(1.0);
    }

    Some(ParsedWav {
        sample_rate,
        channels,
        bits_per_sample,
        duration_sec: total_frames as f64 / f64::from(sample_rate),
        envelope,
    })
}

/// Render an envelope into a single Unicode bar waveform string of exact column width `cols`.
pub fn render_waveform_row(envelope: &[f32], cols: usize, progress: f32, styled: bool) -> String {
    let width = cols.max(4);
    if envelope.is_empty() {
        return "▁".repeat(width);
    }
    let split = ((width as f32) * progress.clamp(0.0, 1.0)).round() as usize;
    let split = split.min(width);
    let mut played = String::with_capacity(split * 3);
    let mut unplayed = String::with_capacity((width - split) * 3);
    for i in 0..width {
        let idx = ((i * envelope.len()) / width).min(envelope.len() - 1);
        let amp = envelope[idx].clamp(0.0, 1.0);
        let bar_idx = ((amp * (BARS.len() as f32 - 0.001)).floor() as usize).min(BARS.len() - 1);
        let ch = BARS[bar_idx];
        if i < split {
            played.push(ch);
        } else {
            unplayed.push(ch);
        }
    }
    if !styled {
        return format!("{played}{unplayed}");
    }
    let mut out = String::new();
    if !played.is_empty() {
        out.push_str(&crate::canvas::accent(&played));
    }
    if !unplayed.is_empty() {
        out.push_str(&unplayed);
    }
    out
}

#[derive(Clone, Debug)]
pub struct ValidatedAudio {
    pub real_path: PathBuf,
    pub format: AudioFormat,
    pub bytes: usize,
    pub wav: Option<ParsedWav>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioError {
    OutsideAllowedRoots,
    NotAFile,
    SizeOutOfBounds,
    NotAnAudioFile,
    Unreadable,
    SshDisabled,
    ExtensionMismatch,
    UnsupportedPlatform,
    SpawnFailed,
}

impl AudioError {
    pub fn display_reason(self) -> &'static str {
        match self {
            Self::NotAnAudioFile => "Not an audio file",
            Self::OutsideAllowedRoots => "Outside project folder",
            Self::SizeOutOfBounds => "Audio file too large or empty",
            Self::SshDisabled => "Playback unavailable over SSH",
            Self::ExtensionMismatch => "Audio extension does not match file format",
            Self::UnsupportedPlatform => "Audio playback unsupported on this platform",
            Self::SpawnFailed => "Could not start audio player",
            Self::NotAFile | Self::Unreadable => "Audio file unreadable",
        }
    }
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Load and validate a local audio file inside `cwd` (symlink-safe + magic bytes).
pub fn load_local_audio(cwd: &Path, file_path: &str) -> Result<ValidatedAudio, AudioError> {
    let raw_root = normalize_lexical(cwd);
    let real_root = fs::canonicalize(&raw_root).unwrap_or_else(|_| raw_root.clone());
    let candidate = {
        let p = Path::new(file_path);
        if p.is_absolute() {
            normalize_lexical(p)
        } else {
            normalize_lexical(&raw_root.join(p))
        }
    };
    if !candidate.starts_with(&raw_root) && !candidate.starts_with(&real_root) {
        return Err(AudioError::OutsideAllowedRoots);
    }
    let meta = fs::metadata(&candidate).map_err(|_| AudioError::Unreadable)?;
    if !meta.is_file() {
        return Err(AudioError::NotAFile);
    }
    let real_path = fs::canonicalize(&candidate).map_err(|_| AudioError::Unreadable)?;
    if !real_path.starts_with(&real_root) {
        return Err(AudioError::OutsideAllowedRoots);
    }
    let mut file = File::open(&real_path).map_err(|_| AudioError::Unreadable)?;
    let fd_meta = file.metadata().map_err(|_| AudioError::Unreadable)?;
    if !fd_meta.is_file() {
        return Err(AudioError::NotAFile);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let path_meta = fs::metadata(&real_path).map_err(|_| AudioError::Unreadable)?;
        if fd_meta.dev() != path_meta.dev() || fd_meta.ino() != path_meta.ino() {
            return Err(AudioError::NotAFile);
        }
    }
    let size = fd_meta.len() as usize;
    if size == 0 || size > MAX_AUDIO_BYTES {
        return Err(AudioError::SizeOutOfBounds);
    }
    let mut data = Vec::with_capacity(size.min(MAX_AUDIO_BYTES));
    (&mut file)
        .take((MAX_AUDIO_BYTES + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|_| AudioError::Unreadable)?;
    if data.is_empty() || data.len() > MAX_AUDIO_BYTES {
        return Err(AudioError::SizeOutOfBounds);
    }
    let format = sniff_audio_format(&data).ok_or(AudioError::NotAnAudioFile)?;
    let wav = if format == AudioFormat::Wav {
        parse_wav(&data, 256)
    } else {
        None
    };
    Ok(ValidatedAudio {
        real_path,
        format,
        bytes: data.len(),
        wav,
    })
}

struct ActivePlayback {
    path: PathBuf,
    child: Child,
}

static ACTIVE_PLAYBACK: LazyLock<Mutex<Option<ActivePlayback>>> =
    LazyLock::new(|| Mutex::new(None));

/// Stop any active audio playback process cleanly.
pub fn stop_playback() {
    if let Ok(mut guard) = ACTIVE_PLAYBACK.lock() {
        if let Some(mut active) = guard.take() {
            let _ = active.child.kill();
            let _ = active.child.wait();
        }
    }
}

/// Returns `true` if `real_path` is currently playing (reaping finished children).
pub fn is_playing(real_path: &Path) -> bool {
    let Ok(mut guard) = ACTIVE_PLAYBACK.lock() else {
        return false;
    };
    let finished = match guard.as_mut() {
        Some(active) => matches!(active.child.try_wait(), Ok(Some(_)) | Err(_)),
        None => return false,
    };
    if finished {
        *guard = None;
        return false;
    }
    guard
        .as_ref()
        .is_some_and(|active| active.path == real_path)
}

/// Toggle playback for a vetted local audio file. Returns `Ok(true)` if started,
/// `Ok(false)` if stopped.
pub fn toggle_local_audio(cwd: &Path, file_path: &str) -> Result<bool, AudioError> {
    if crate::image_card::is_ssh_session() {
        return Err(AudioError::SshDisabled);
    }
    let check = load_local_audio(cwd, file_path)?;
    let ext = check
        .real_path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !check.format.allowed_extensions().contains(&ext.as_str()) {
        return Err(AudioError::ExtensionMismatch);
    }

    if is_playing(&check.real_path) {
        stop_playback();
        return Ok(false);
    }
    stop_playback();

    let child = spawn_os_player(&check.real_path, check.format)?;
    if let Ok(mut guard) = ACTIVE_PLAYBACK.lock() {
        *guard = Some(ActivePlayback {
            path: check.real_path,
            child,
        });
    }
    Ok(true)
}

fn spawn_os_player(real_path: &Path, format: AudioFormat) -> Result<Child, AudioError> {
    #[cfg(target_os = "macos")]
    {
        let _ = format;
        Command::new("afplay")
            .arg(real_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| AudioError::SpawnFailed)
    }
    #[cfg(target_os = "linux")]
    {
        let _ = format;
        Command::new("ffplay")
            .args(["-nodisp", "-autoexit", "-loglevel", "quiet"])
            .arg(real_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| AudioError::SpawnFailed)
    }
    #[cfg(target_os = "windows")]
    {
        use base64::Engine as _;
        if format != AudioFormat::Wav {
            return Err(AudioError::UnsupportedPlatform);
        }
        let b64 = base64::engine::general_purpose::STANDARD
            .encode(real_path.to_string_lossy().as_bytes());
        let ps = format!(
            "$p=[System.Text.Encoding]::UTF8.GetString([System.Convert]::FromBase64String('{b64}'));(New-Object Media.SoundPlayer $p).PlaySync()"
        );
        Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| AudioError::SpawnFailed)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = (real_path, format);
        Err(AudioError::UnsupportedPlatform)
    }
}

fn fmt_duration(sec: f64) -> String {
    let total = sec.max(0.0).round() as u64;
    let m = total / 60;
    let s = total % 60;
    format!("{m}:{s:02}")
}

fn sanitize_label(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

fn border_fg(s: &str) -> String {
    match crate::canvas::border_pair() {
        Some((start, end)) => format!("{start}{s}{end}"),
        None => s.to_owned(),
    }
}

fn pad_to_width(text: &str, inner_width: usize) -> String {
    let w = crate::width::visible_width(text);
    if w >= inner_width {
        text.to_owned()
    } else {
        format!("{text}{}", " ".repeat(inner_width - w))
    }
}

/// Render a framed terminal audio card with Unicode waveform and transport status.
pub fn render_audio_card(
    cwd: &Path,
    file_path: &str,
    width: usize,
    max_width_cells: usize,
) -> (Vec<String>, Option<PathBuf>) {
    if width == 0 {
        return (Vec::new(), None);
    }
    let loaded = load_local_audio(cwd, file_path);
    let safe_path = sanitize_label(file_path);
    let name = Path::new(file_path)
        .file_name()
        .and_then(|n| n.to_str())
        .map(sanitize_label)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "audio".to_owned());

    if width < 8 {
        return (
            vec![crate::session_picker::clipped_ellipsis(&name, width)],
            loaded.as_ref().ok().map(|v| v.real_path.clone()),
        );
    }

    let max_w = max_width_cells.max(4);
    let box_w = width.min(max_w + 4);
    let inner_w = box_w.saturating_sub(4).max(4);

    let meta_suffix = match &loaded {
        Ok(v) => match &v.wav {
            Some(wav) => {
                let khz = format!("{:.1}", f64::from(wav.sample_rate) / 1000.0);
                let khz = khz.strip_suffix(".0").unwrap_or(&khz);
                let ch = if wav.channels == 1 {
                    "mono".to_owned()
                } else {
                    format!("{}ch", wav.channels)
                };
                format!(" · {} · {khz}kHz {ch}", fmt_duration(wav.duration_sec))
            }
            None => format!(" · {} · {}KB", v.format.as_upper(), (v.bytes / 1024).max(1)),
        },
        Err(_) => String::new(),
    };

    let title_room = inner_w.saturating_sub(2).max(1);
    let full_title = format!("{name}{meta_suffix}");
    let title = if crate::width::visible_width(&full_title) <= title_room {
        full_title
    } else if !meta_suffix.is_empty() && crate::width::visible_width(&meta_suffix) + 4 <= title_room {
        let name_room = title_room - crate::width::visible_width(&meta_suffix);
        let cut = crate::session_picker::clipped_ellipsis(&name, name_room);
        format!("{cut}{meta_suffix}")
    } else {
        crate::session_picker::clipped_ellipsis(&full_title, title_room)
    };

    let top_fill = box_w.saturating_sub(5 + crate::width::visible_width(&title));
    let top = format!(
        "{}{}{}",
        border_fg("╭─ "),
        border_fg(&title),
        border_fg(&format!(" {}╮", "─".repeat(top_fill)))
    );
    let bottom = border_fg(&format!("╰{}╯", "─".repeat(box_w.saturating_sub(2))));

    let playing = loaded
        .as_ref()
        .ok()
        .is_some_and(|v| is_playing(&v.real_path));
    let ssh = crate::image_card::is_ssh_session();
    let transport = match &loaded {
        Err(err) => err.display_reason(),
        Ok(_) if ssh => "Playback unavailable over SSH",
        Ok(_) if playing => "■ Playing · Click to stop",
        Ok(_) => "▶ Click to play",
    };
    let transport_trim = crate::session_picker::clipped_ellipsis(transport, inner_w);

    let body_line = match &loaded {
        Ok(v) if v.wav.is_some() => {
            let wav = v.wav.as_ref().unwrap();
            render_waveform_row(&wav.envelope, inner_w, if playing { 1.0 } else { 0.0 }, true)
        }
        _ => crate::session_picker::clipped_ellipsis(&format!("[Audio: {safe_path}]"), inner_w),
    };

    let real_path = loaded.ok().map(|v| v.real_path);
    let styled_transport = {
        let base = crate::canvas::muted(&transport_trim);
        if crate::terminal_image::get_capabilities().hyperlinks {
            if let Some(ref p) = real_path {
                if let Ok(url) = url::Url::from_file_path(p) {
                    format!("\x1b]8;;{url}\x07{base}\x1b]8;;\x07")
                } else {
                    base
                }
            } else {
                base
            }
        } else {
            base
        }
    };
    let lines = vec![
        top,
        format!(
            "{} {} {}",
            border_fg("│"),
            pad_to_width(&body_line, inner_w),
            border_fg("│")
        ),
        format!(
            "{} {} {}",
            border_fg("│"),
            pad_to_width(&styled_transport, inner_w),
            border_fg("│")
        ),
        bottom,
    ];
    (lines, real_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_wav_pcm16(sample_rate: u32, samples: &[i16]) -> Vec<u8> {
        let data_len = (samples.len() * 2) as u32;
        let mut out = Vec::with_capacity(44 + data_len as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16_u32.to_le_bytes());
        out.extend_from_slice(&1_u16.to_le_bytes()); // PCM
        out.extend_from_slice(&1_u16.to_le_bytes()); // mono
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        out.extend_from_slice(&2_u16.to_le_bytes());
        out.extend_from_slice(&16_u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        for &s in samples {
            out.extend_from_slice(&s.to_le_bytes());
        }
        out
    }

    #[test]
    fn parses_pcm16_wav_and_renders_waveform_bars() {
        let samples: Vec<i16> = (0..1600)
            .map(|i| ((f64::from(i) * 0.05).sin() * 28000.0) as i16)
            .collect();
        let wav_bytes = make_wav_pcm16(8000, &samples);
        assert_eq!(sniff_audio_format(&wav_bytes), Some(AudioFormat::Wav));
        let parsed = parse_wav(&wav_bytes, 64).expect("parse wav");
        assert_eq!(parsed.sample_rate, 8000);
        assert_eq!(parsed.channels, 1);
        assert!((parsed.duration_sec - 0.2).abs() < 0.01);
        let row = render_waveform_row(&parsed.envelope, 24, 0.0, false);
        assert_eq!(row.chars().count(), 24);
        assert!(row.chars().all(|c| BARS.contains(&c)));
    }

    #[test]
    fn renders_framed_audio_card_with_metadata() {
        let dir = std::env::temp_dir().join(format!("typo-audio-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let samples: Vec<i16> = vec![16000; 44100];
        fs::write(dir.join("voice.wav"), make_wav_pcm16(44100, &samples)).unwrap();

        let (lines, path) = render_audio_card(&dir, "voice.wav", 64, 58);
        assert!(path.is_some());
        assert_eq!(lines.len(), 4);
        assert!(lines[0].contains("voice.wav"));
        assert!(lines[0].contains("0:01"));
        assert!(lines[0].contains("44.1kHz mono"));
        assert!(lines[1].chars().any(|c| BARS.contains(&c)));
        let _ = fs::remove_dir_all(&dir);
    }
}
