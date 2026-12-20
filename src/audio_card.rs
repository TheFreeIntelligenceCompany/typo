//! Zero-dependency terminal audio waveform card + safe local OS audio playback.
//!
//! Parses standard PCM (8/16/24/32-bit) and 32-bit IEEE float `.wav` files
//! directly in Rust to compute a peak-normalized mono envelope rendered with
//! Unicode bars (`▁▂▃▄▅▆▇█`) inside a framed card. Works in every terminal
//! (Kitty, Ghostty, VS Code, Windows Terminal, tmux, SSH). Clicking toggles
//! local playback via the OS native player (disabled over SSH).

use crate::{Error, media_file};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    sync::Mutex,
    time::{Duration, Instant},
};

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
    if bytes.len() >= 2 && bytes[0] == 0xff && bytes[1] & 0xf6 == 0xf0 {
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

    if bits_per_sample % 8 != 0 {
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

    let buckets = total_frames
        .min(max_buckets.max(8))
        .max(8.min(total_frames));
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
        let f0 = ((b as u64 * total_frames as u64) / buckets as u64) as usize;
        let f1 = ((((b + 1) as u64 * total_frames as u64) / buckets as u64) as usize)
            .max(f0 + 1)
            .min(total_frames);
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

    normalize(&mut envelope);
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

fn normalize(envelope: &mut [f32]) {
    let peak = envelope.iter().copied().fold(0_f32, f32::max);
    if peak > 0.0 {
        for v in envelope {
            *v /= peak;
        }
    }
}

pub(crate) struct Audio {
    pub path: PathBuf,
    pub summary: String,
    pub wave: Option<ParsedWav>,
}

fn checked(cwd: &Path, path: &str) -> Result<(PathBuf, AudioFormat, std::fs::File), Error> {
    let (real, mut file) = media_file::open(cwd, path, MAX_AUDIO_BYTES as u64)?;
    let mut header = [0; 16];
    let n = file.read(&mut header)?;
    let format = sniff_audio_format(&header[..n]).ok_or("Unknown audio format.")?;
    let ext = real
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !format.allowed_extensions().contains(&ext.as_str()) {
        return Err("Audio format does not match the file extension.".into());
    }
    Ok((real, format, file))
}

fn compressed_wave(path: &Path, format: AudioFormat) -> Option<ParsedWav> {
    let demux = match format {
        AudioFormat::Mp3 => "mp3",
        AudioFormat::Flac => "flac",
        AudioFormat::Ogg => "ogg",
        AudioFormat::M4a if path.extension()?.eq_ignore_ascii_case("aac") => "aac",
        AudioFormat::M4a => "mov",
        AudioFormat::Wav => "wav",
    };
    let mut cmd = media_file::command("ffmpeg");
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-f",
        demux,
        "-i",
    ])
    .arg(path)
    .args(["-vn", "-ac", "1", "-ar", "8000", "-f", "s16le", "pipe:1"])
    .stdin(Stdio::null())
    .stderr(Stdio::null())
    .stdout(Stdio::piped());
    let data = crate::video_card::run_stdout(cmd, 8 * 1024 * 1024)?;
    let count = data.len() / 2;
    if count == 0 {
        return None;
    }
    let mut envelope: Vec<f32> = data
        .chunks(2 * count.div_ceil(512))
        .map(|chunk| {
            chunk
                .chunks_exact(2)
                .map(|s| f32::from(i16::from_le_bytes([s[0], s[1]])).abs())
                .fold(0.0, f32::max)
        })
        .collect();
    normalize(&mut envelope);
    Some(ParsedWav {
        sample_rate: 8000,
        channels: 1,
        bits_per_sample: 16,
        duration_sec: count as f64 / 8000.0,
        envelope,
    })
}

pub(crate) fn load(cwd: &Path, path: &str) -> Result<Audio, Error> {
    use std::io::Seek;
    let (real, format, mut file) = checked(cwd, path)?;
    let mut summary = format.as_upper().to_string();
    let pcm = if format == AudioFormat::Wav {
        file.rewind()?;
        let bytes = media_file::read(file, MAX_AUDIO_BYTES as u64)?;
        parse_wav(&bytes, 512)
    } else {
        None
    };
    if let Some(w) = &pcm {
        let layout = match w.channels {
            1 => "mono".into(),
            2 => "stereo".into(),
            n => format!("{n}ch"),
        };
        summary = format!(
            "{summary} · {} kHz · {}-bit · {layout}",
            w.sample_rate as f64 / 1000.,
            w.bits_per_sample
        );
    }
    let wave = pcm.or_else(|| compressed_wave(&real, format));
    Ok(Audio {
        path: real,
        summary,
        wave,
    })
}

struct Playing {
    path: PathBuf,
    child: Child,
    started: Instant,
    next_update: Instant,
}
impl Drop for Playing {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
static PLAYER: Mutex<Option<Playing>> = Mutex::new(None);
static FINAL_REDRAW: AtomicBool = AtomicBool::new(false);

pub(crate) fn stop() {
    if let Ok(mut p) = PLAYER.lock() {
        *p = None;
    }
}
/// Stop playback and request one final refresh of the fullscreen play control.
pub(crate) fn stop_for_redraw() {
    stop();
    FINAL_REDRAW.store(true, Ordering::Release);
}
pub(crate) fn running() -> bool {
    FINAL_REDRAW.load(Ordering::Acquire) || PLAYER.lock().is_ok_and(|p| p.is_some())
}
pub(crate) fn progress(path: &Path) -> Option<f32> {
    let p = PLAYER.lock().ok()?;
    let player = p.as_ref().filter(|p| p.path == path)?;
    Some(player.started.elapsed().as_secs_f32())
}
/// Periodic redraw only while active. Return a final update to restore the play control.
pub(crate) fn tick() -> bool {
    if FINAL_REDRAW.swap(false, Ordering::AcqRel) {
        return true;
    }
    let Ok(mut playing) = PLAYER.lock() else {
        return false;
    };
    let Some(now_playing) = playing.as_mut() else {
        return false;
    };
    let now = Instant::now();
    if now < now_playing.next_update {
        return false;
    }
    now_playing.next_update = now + Duration::from_millis(250);
    if !matches!(now_playing.child.try_wait(), Ok(None)) {
        *playing = None;
    }
    true
}
pub(crate) fn toggle(cwd: &Path, path: &str) -> Result<bool, Error> {
    if media_file::remote() {
        return Err("Audio playback is unavailable over SSH.".into());
    }
    let (real, format, _) = checked(cwd, path)?;
    let mut player = PLAYER.lock().map_err(|_| "Audio player is unavailable.")?;
    let same = player.as_ref().is_some_and(|p| p.path == real);
    *player = None;
    if same {
        return Ok(false);
    }
    let mut cmd = player_command(&real, format)?;
    let child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not start audio playback: {e}"))?;
    let now = Instant::now();
    *player = Some(Playing {
        path: real,
        child,
        started: now,
        next_update: now,
    });
    Ok(true)
}
fn player_command(path: &Path, format: AudioFormat) -> Result<std::process::Command, Error> {
    let _ = format;
    #[cfg(target_os = "macos")]
    {
        let mut cmd = media_file::command("/usr/bin/afplay");
        cmd.arg(path);
        Ok(cmd)
    }
    #[cfg(target_os = "linux")]
    {
        let mut cmd = media_file::command("ffplay");
        cmd.args([
            "-nodisp",
            "-autoexit",
            "-loglevel",
            "quiet",
            "-protocol_whitelist",
            "file",
        ])
        .arg(path);
        Ok(cmd)
    }
    #[cfg(windows)]
    {
        if format != AudioFormat::Wav {
            return Err("Native playback on Windows requires a WAV file.".into());
        }
        let mut cmd = media_file::command("powershell.exe");
        cmd.env("TYPO_WAV_PATH", path).args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "(New-Object System.Media.SoundPlayer $env:TYPO_WAV_PATH).PlaySync()",
        ]);
        Ok(cmd)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = path;
        Err("No local player is available on this platform.".into())
    }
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
    fn explicit_stop_requests_one_final_audio_redraw() {
        // This covers the real stop state without starting an OS audio player.
        stop_for_redraw();
        assert!(running(), "the pending final redraw must keep the loop alive");
        assert!(tick(), "stop must schedule the final play-control redraw");
        assert!(!tick(), "the final redraw must be consumed exactly once");
        assert!(!running(), "consuming the redraw must let the loop exit");
    }
}
