//! Windows console output for interactive sessions.
use std::cell::RefCell;
use std::io::{self, Read, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::time::Duration;
use winapi_util::{HandleRef, console};

// VT processing also requires ENABLE_PROCESSED_OUTPUT on this console handle.
const PROCESSED_OUTPUT: u32 = 0x0001;
const VT_OUTPUT: u32 = 0x0004;

pub(crate) fn dimensions() -> Option<(usize, usize)> {
    dimensions_for(false)
}

pub(crate) fn dimensions_for(stderr: bool) -> Option<(usize, usize)> {
    let handle = if stderr {
        HandleRef::stderr()
    } else {
        HandleRef::stdout()
    };
    let window = console::screen_buffer_info(handle).ok()?.window_rect();
    // Console coordinates include both ends of the visible rectangle.
    let width = i32::from(window.right) - i32::from(window.left) + 1;
    let height = i32::from(window.bottom) - i32::from(window.top) + 1;
    (width > 0 && height > 0).then_some((width as usize, height as usize))
}

pub(crate) struct VirtualTerminalOutput {
    added: u32,
    stderr: bool,
}

pub(crate) struct RawInput(u32);

pub(crate) fn input_mode() -> io::Result<u32> {
    console::mode(io::stdin())
}

pub(crate) fn set_input_mode(mode: u32) -> io::Result<()> {
    console::set_mode(io::stdin(), mode)
}

impl RawInput {
    pub(crate) fn original(&self) -> u32 {
        self.0
    }

    pub(crate) fn enter() -> io::Result<Self> {
        // Pi enables VT input after libuv switches the console to raw mode.
        const WINDOW_INPUT: u32 = 0x0008;
        const VT_INPUT: u32 = 0x0200;
        Self::set(WINDOW_INPUT | VT_INPUT)
    }

    pub(crate) fn foreground() -> io::Result<Self> {
        // libuv's normal mode enables processed, line, and echo input for
        // the foreground program. A child can change flags before exiting.
        Self::set(0x0001 | 0x0002 | 0x0004)
    }

    fn set(mode: u32) -> io::Result<Self> {
        let original = input_mode()?;
        set_input_mode(mode)?;
        Ok(Self(original))
    }
}

impl Drop for RawInput {
    fn drop(&mut self) {
        let _ = set_input_mode(self.0);
    }
}

thread_local! {
    static INPUT: RefCell<Option<ConsoleReader>> = const { RefCell::new(None) };
}

struct ConsoleReader {
    request: SyncSender<()>,
    response: Receiver<io::Result<Vec<u8>>>,
    pending: bool,
    data: std::io::Cursor<Vec<u8>>,
    eof: bool,
}

impl ConsoleReader {
    fn start() -> io::Result<Self> {
        let (request, requests) = mpsc::sync_channel(1);
        let (sender, response) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("console input".into())
            .spawn(move || {
                while requests.recv().is_ok() {
                    let mut bytes = vec![0; 4096];
                    let result = io::stdin().read(&mut bytes).map(|size| {
                        bytes.truncate(size);
                        bytes
                    });
                    if sender.send(result).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            request,
            response,
            pending: false,
            data: Default::default(),
            eof: false,
        })
    }

    fn prepare(&mut self, timeout: Option<Duration>) -> io::Result<bool> {
        if self.eof || self.data.position() < self.data.get_ref().len() as u64 {
            return Ok(true);
        }
        // Issue a read only when the editor needs input so foreground commands can use stdin.
        if !self.pending {
            self.request
                .send(())
                .map_err(|_| io::Error::other("Console input stopped"))?;
            self.pending = true;
        }
        let result = match timeout {
            Some(timeout) => self.response.recv_timeout(timeout),
            None => self
                .response
                .recv()
                .map_err(|_| RecvTimeoutError::Disconnected),
        };
        match result {
            Ok(result) => {
                self.pending = false;
                let bytes = result?;
                self.eof = bytes.is_empty();
                self.data = std::io::Cursor::new(bytes);
                Ok(true)
            }
            Err(RecvTimeoutError::Timeout) => Ok(false),
            Err(RecvTimeoutError::Disconnected) => Err(io::Error::other("Console input stopped")),
        }
    }
}

fn with_input<T>(use_reader: impl FnOnce(&mut ConsoleReader) -> io::Result<T>) -> io::Result<T> {
    INPUT.with_borrow_mut(|reader| {
        if reader.is_none() {
            *reader = Some(ConsoleReader::start()?);
        }
        use_reader(reader.as_mut().unwrap())
    })
}

pub(crate) fn wait_input(timeout: Duration) -> io::Result<bool> {
    with_input(|reader| reader.prepare(Some(timeout)))
}

pub(crate) fn read_input(buf: &mut [u8]) -> io::Result<usize> {
    with_input(|reader| {
        reader.prepare(None)?;
        reader.data.read(buf)
    })
}

#[derive(Clone)]
pub(crate) struct Output {
    stderr: bool,
    #[cfg(test)]
    capture: Option<std::sync::Arc<std::fs::File>>,
}

impl Output {
    pub(crate) fn new(stderr: bool) -> Self {
        Self {
            stderr,
            #[cfg(test)]
            capture: None,
        }
    }
    #[cfg(test)]
    pub(crate) fn capture(file: std::fs::File) -> Self {
        Self {
            stderr: false,
            capture: Some(std::sync::Arc::new(file)),
        }
    }
    pub(crate) fn dimensions(&self) -> Option<(usize, usize)> {
        #[cfg(test)]
        if self.capture.is_some() {
            return None;
        }
        dimensions_for(self.stderr)
    }
}

impl Write for Output {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        #[cfg(test)]
        if let Some(mut file) = self.capture.as_deref() {
            return file.write(buf);
        }
        if self.stderr {
            io::stderr().write(buf)
        } else {
            io::stdout().write(buf)
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        #[cfg(test)]
        if let Some(mut file) = self.capture.as_deref() {
            return file.flush();
        }
        if self.stderr {
            io::stderr().flush()
        } else {
            io::stdout().flush()
        }
    }
}
impl VirtualTerminalOutput {
    pub(crate) fn enable() -> Self {
        Self::enable_for(false)
    }
    pub(crate) fn enable_for(stderr: bool) -> Self {
        let output = if stderr {
            HandleRef::stderr()
        } else {
            HandleRef::stdout()
        };
        let mut added = 0;
        if let Ok(mode) = console::mode(&output) {
            let needed = (PROCESSED_OUTPUT | VT_OUTPUT) & !mode;
            if needed != 0 && console::set_mode(&output, mode | needed).is_ok() {
                added = needed;
            }
        }
        Self { added, stderr }
    }
}

impl Drop for VirtualTerminalOutput {
    fn drop(&mut self) {
        if self.added != 0 {
            let output = if self.stderr {
                HandleRef::stderr()
            } else {
                HandleRef::stdout()
            };
            if let Ok(mode) = console::mode(&output) {
                let _ = console::set_mode(&output, mode & !self.added);
            }
        }
    }
}
