use std::{
    io::{self, PipeReader, Read},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const POLL_INTERVAL: Duration = Duration::from_millis(10);
const EXIT_IDLE_GRACE: Duration = Duration::from_millis(100);

fn idle_after_exit(exit: Instant, last_read: Option<Instant>, now: Instant) -> bool {
    now.duration_since(last_read.unwrap_or(exit).max(exit)) >= EXIT_IDLE_GRACE
}

#[derive(Default)]
struct Exit {
    at: OnceLock<Instant>,
    stopped: AtomicBool,
}

#[derive(Default)]
pub(super) struct OutputDrain(Arc<Exit>);

impl OutputDrain {
    pub(super) fn reader(&self, pipe: PipeReader) -> io::Result<DrainingPipe> {
        #[cfg(unix)]
        {
            use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
            fcntl_setfl(&pipe, fcntl_getfl(&pipe)? | OFlags::NONBLOCK)?;
        }
        Ok(DrainingPipe {
            pipe,
            exit: self.0.clone(),
            last_read: None,
        })
    }

    pub(super) fn exited(&self) {
        self.0.at.get_or_init(Instant::now);
    }

    pub(super) fn stop(&self) {
        self.exited();
        self.0.stopped.store(true, Ordering::Release);
    }
}

impl Drop for OutputDrain {
    fn drop(&mut self) {
        self.stop();
    }
}

pub(super) struct DrainingPipe {
    pipe: PipeReader,
    exit: Arc<Exit>,
    last_read: Option<Instant>,
}

impl DrainingPipe {
    #[cfg(not(windows))]
    fn read_available(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.pipe.read(buffer)
    }

    #[cfg(windows)]
    fn read_available(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match windows_pipe::available(&self.pipe) {
            Ok(Some(0)) => Err(io::ErrorKind::WouldBlock.into()),
            Ok(Some(bytes)) => {
                let size = bytes.min(buffer.len());
                self.pipe.read(&mut buffer[..size])
            }
            Ok(None) => Ok(0),
            Err(error) => Err(error),
        }
    }

    #[cfg(unix)]
    fn wait(&self) -> io::Result<()> {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};
        let mut fds = [PollFd::new(&self.pipe, PollFlags::IN)];
        let timeout = Timespec {
            tv_sec: 0,
            tv_nsec: POLL_INTERVAL.as_nanos() as _,
        };
        match poll(&mut fds, Some(&timeout)) {
            Ok(_) | Err(rustix::io::Errno::INTR) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    #[cfg(not(unix))]
    fn wait(&self) -> io::Result<()> {
        std::thread::sleep(POLL_INTERVAL);
        Ok(())
    }
}

impl Read for DrainingPipe {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        loop {
            let exited = self.exit.at.get().copied();
            // Bound cancellation even if an inherited writer survives process-tree cleanup.
            if self.exit.stopped.load(Ordering::Acquire)
                && exited.is_some_and(|at| at.elapsed() >= EXIT_IDLE_GRACE)
            {
                return Ok(0);
            }
            match self.read_available(buffer) {
                Ok(0) => return Ok(0),
                Ok(len) => {
                    self.last_read = Some(Instant::now());
                    return Ok(len);
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if exited.is_some_and(|at| idle_after_exit(at, self.last_read, Instant::now()))
                    {
                        return Ok(0);
                    }
                    self.wait()?;
                }
                Err(error) => return Err(error),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_extends_the_idle_deadline_after_exit() {
        let exit = Instant::now();
        let tick = Duration::from_millis(50);
        let mut last_read = None;
        for i in 1..=6 {
            let now = exit + i * tick;
            assert!(!idle_after_exit(exit, last_read, now));
            last_read = Some(now);
        }
        let last_read = last_read.unwrap();
        assert!(!idle_after_exit(
            exit,
            Some(last_read),
            last_read + Duration::from_millis(99)
        ));
        assert!(idle_after_exit(
            exit,
            Some(last_read),
            last_read + EXIT_IDLE_GRACE
        ));
    }

    #[test]
    fn a_quiet_pipe_gets_a_full_grace_period_after_exit() {
        let last_read = Instant::now();
        let exit = last_read + Duration::from_secs(1);
        assert!(!idle_after_exit(
            exit,
            Some(last_read),
            exit + Duration::from_millis(99)
        ));
        assert!(idle_after_exit(
            exit,
            Some(last_read),
            exit + EXIT_IDLE_GRACE
        ));
    }
}
