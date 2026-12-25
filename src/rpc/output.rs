use std::io::{self, Write};
use std::sync::{LazyLock, Mutex, MutexGuard};

#[cfg(unix)]
pub(super) static EXIT_SIGNAL: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

pub(super) fn shutting_down() -> bool {
    #[cfg(unix)]
    {
        EXIT_SIGNAL.load(std::sync::atomic::Ordering::Relaxed) != 0
    }
    #[cfg(not(unix))]
    {
        false
    }
}

#[cfg(unix)]
pub(super) struct StdoutFlags(rustix::fs::OFlags);

#[cfg(unix)]
impl StdoutFlags {
    pub(super) fn nonblocking() -> io::Result<Option<Self>> {
        use rustix::fs::{FileType, OFlags, fstat};
        let stdout = io::stdout();
        if !matches!(
            FileType::from_raw_mode(fstat(&stdout)?.st_mode),
            FileType::Fifo | FileType::Socket
        ) {
            return Ok(None);
        }
        let flags = rustix::fs::fcntl_getfl(&stdout)?;
        if flags.contains(OFlags::NONBLOCK) {
            return Ok(None);
        }
        rustix::fs::fcntl_setfl(&stdout, flags | OFlags::NONBLOCK)?;
        Ok(Some(Self(flags)))
    }
}

#[cfg(unix)]
impl Drop for StdoutFlags {
    fn drop(&mut self) {
        let _ = rustix::fs::fcntl_setfl(io::stdout(), self.0);
    }
}

pub(super) struct Output {
    #[cfg(unix)]
    hangup_output: Option<Vec<u8>>,
    /// Set once a signalled server's client took nothing for too long.
    #[cfg(unix)]
    abandoned: bool,
}

impl Write for Output {
    #[cfg(unix)]
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};
        use rustix::io::Errno;
        let stdout = io::stdout();
        let mut stalled = None;
        loop {
            // Pi skips flushing stdout on SIGTERM so an abandoned reader cannot
            // hold open the runtime or its detached child processes.
            let signal = EXIT_SIGNAL.load(std::sync::atomic::Ordering::Relaxed);
            if signal == signal_hook::consts::SIGTERM || self.abandoned {
                return Ok(data.len());
            }
            if let Some(pending) = &mut self.hangup_output
                && !pending.is_empty()
            {
                pending.extend_from_slice(data);
                return Ok(data.len());
            }
            match rustix::io::write(&stdout, data) {
                Err(Errno::AGAIN) => {
                    // SIGHUP runs shutdown hooks and reaps children before draining stdout.
                    if signal == signal_hook::consts::SIGHUP
                        && let Some(pending) = &mut self.hangup_output
                    {
                        pending.extend_from_slice(data);
                        return Ok(data.len());
                    }
                    // After another signal, a client that reads nothing must not keep
                    // the server from shutting down.
                    if signal != 0
                        && stalled.get_or_insert_with(std::time::Instant::now).elapsed() >= crate::CLIENT_STALL
                    {
                        self.abandoned = true;
                        return Ok(data.len());
                    }
                    let timeout = Timespec {
                        tv_sec: 0,
                        tv_nsec: 50_000_000,
                    };
                    let mut fds = [PollFd::new(&stdout, PollFlags::OUT)];
                    match poll(&mut fds, Some(&timeout)) {
                        Ok(_) | Err(Errno::INTR) => {}
                        Err(error) => return Err(error.into()),
                    }
                }
                result => return result.map_err(Into::into),
            }
        }
    }
    #[cfg(not(unix))]
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        io::stdout().write(data)
    }
    fn flush(&mut self) -> io::Result<()> {
        #[cfg(not(unix))]
        io::stdout().flush()?;
        Ok(())
    }
}

pub(super) fn frame() -> MutexGuard<'static, io::BufWriter<Output>> {
    static FRAMES: LazyLock<Mutex<io::BufWriter<Output>>> = LazyLock::new(|| {
        Mutex::new(io::BufWriter::new(Output {
            #[cfg(unix)]
            hangup_output: Some(Vec::new()),
            #[cfg(unix)]
            abandoned: false,
        }))
    });
    FRAMES.lock().unwrap()
}

#[cfg(unix)]
pub(super) fn drain_hangup() -> io::Result<()> {
    let mut frame = frame();
    frame.flush()?;
    if let Some(pending) = frame.get_mut().hangup_output.take() {
        frame.get_mut().write_all(&pending)?;
    }
    Ok(())
}
