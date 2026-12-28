//! Temporary files and cancellable child processes for interactive uploads.
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    time::Duration,
};

use crate::Error;
pub(crate) struct Directory(pub(crate) PathBuf);
impl Directory {
    pub(crate) fn create(prefix: &str) -> io::Result<Self> {
        let mut random = [0u8; 16];
        getrandom::getrandom(&mut random).map_err(|e| io::Error::other(e.to_string()))?;
        let path =
            std::env::temp_dir().join(format!("{prefix}-{:032x}", u128::from_be_bytes(random)));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&path)?;
        Ok(Self(path))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) struct Output {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}
pub(crate) fn capture(
    cmd: &mut Command,
    dir: &Path,
    message: &str,
    input: Option<String>,
) -> Result<Option<Output>, Error> {
    #[cfg(unix)]
    let mut terminal = {
        use std::io::IsTerminal;
        if io::stdin().is_terminal() {
            Some(crate::terminal::Terminal::open(
                crate::terminal::Mode::Selector,
            )?)
        } else {
            None
        }
    };
    #[cfg(unix)]
    if let Some(term) = terminal.as_mut() {
        use crate::modal::{self, Layout, Modal};
        Modal {
            rows: modal::text(message, Layout::of(term).width, crate::session_picker::plain),
            hint: format!("{} cancel", term.key_label(crate::terminal::Key::Cancel, "Esc")),
            ..Modal::new("Sharing session")
        }
        .draw(term)?;
    } else {
        println!("{message}");
    }
    #[cfg(not(unix))]
    println!("{message}");
    let stdout = dir.join("stdout");
    let stderr = dir.join("stderr");
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(File::create(&stdout)?)
        .stderr(File::create(&stderr)?)
        .spawn()?;
    let writer = input.map(|config| {
        let mut pipe = child.stdin.take().expect("piped upload configuration");
        std::thread::spawn(move || pipe.write_all(config.as_bytes()))
    });
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        #[cfg(unix)]
        if let Some(term) = terminal.as_mut() {
            match term.summary_cancelled() {
                Ok(false) => {}
                outcome => {
                    let _ = child.kill();
                    let _ = child.wait();
                    outcome?;
                    return Ok(None);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if let Some(writer) = writer {
        let sent = writer
            .join()
            .map_err(|_| "Could not send upload configuration")?;
        if status.success() {
            sent?;
        }
    }
    Ok(Some(Output {
        status,
        stdout: String::from_utf8_lossy(&fs::read(stdout)?)
            .trim()
            .to_owned(),
        stderr: String::from_utf8_lossy(&fs::read(stderr)?)
            .trim()
            .to_owned(),
    }))
}
