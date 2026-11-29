//! Copy terminal output to the local desktop and, over SSH or Mosh, the client terminal.
use crate::Error;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    env,
    io::{self, Write},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn configured(name: &str) -> bool {
    env::var_os(name).is_some_and(|v| !v.is_empty())
}

fn pipe_to(program: &str, args: &[&str], text: &str) -> bool {
    let Ok(mut child) = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let mut input = child.stdin.take().unwrap();
    // A fresh Unix pipe can accept at least POSIX's minimum PIPE_BUF
    // immediately. Close its writer before waiting for the helper to read EOF.
    let writer = if cfg!(unix) && text.len() <= 512 {
        let result = input.write_all(text.as_bytes());
        drop(input);
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
        None
    } else {
        let bytes = text.as_bytes().to_owned();
        Some(thread::spawn(move || input.write_all(&bytes)))
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return false;
                }
                let Some(writer) = writer else {
                    return true;
                };
                while !writer.is_finished() && start.elapsed() < Duration::from_secs(5) {
                    thread::sleep(Duration::from_millis(10));
                }
                return writer.is_finished() && writer.join().is_ok_and(|r| r.is_ok());
            }
            Ok(None) if start.elapsed() < Duration::from_secs(5) => {
                thread::sleep(Duration::from_millis(10))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn terminal_copy(text: &str) -> Result<(), Error> {
    if text.len() > 75_000 {
        return Err("Clipboard unavailable: text exceeds the OSC 52 size limit".into());
    }
    let mut out = io::stdout().lock();
    write!(out, "\x1b]52;c;{}\x07", STANDARD.encode(text))?;
    out.flush()?;
    Ok(())
}

pub fn copy(text: &str) -> Result<(), Error> {
    let remote = ["SSH_CONNECTION", "SSH_CLIENT", "MOSH_CONNECTION"]
        .into_iter()
        .any(configured);
    let mut commands: Vec<(&str, &[&str])> = Vec::new();
    let headless = match env::consts::OS {
        "macos" => {
            commands.push(("pbcopy", &[]));
            false
        }
        "windows" => {
            commands.push(("clip", &[]));
            false
        }
        _ => {
            if configured("TERMUX_VERSION") {
                commands.push(("termux-clipboard-set", &[]));
            }
            if configured("WAYLAND_DISPLAY") {
                commands.push(("wl-copy", &[]));
            }
            if configured("DISPLAY") {
                commands.push(("xclip", &["-selection", "clipboard"]));
                commands.push(("xsel", &["--clipboard", "--input"]));
            }
            commands.is_empty()
        }
    };
    let mut copied = commands
        .iter()
        .any(|(name, args)| pipe_to(name, args, text));
    if !copied && cfg!(target_os = "linux") && configured("WSL_DISTRO_NAME") {
        if configured("WT_SESSION") && terminal_copy(text).is_ok() {
            return Ok(());
        }
        copied = pipe_to(
            "powershell.exe",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Set-Clipboard -Value ([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String([Console]::In.ReadToEnd())))",
            ],
            &STANDARD.encode(text),
        );
    }
    let _ = headless;
    if remote || !copied {
        match terminal_copy(text) {
            Err(_) if copied => return Ok(()),
            result => return result,
        }
    }
    if copied {
        Ok(())
    } else {
        Err("Clipboard unavailable".into())
    }
}
