//! Terminal handling shared by the conversation editor and its selectors.
use crate::Error;
use std::{
    cell::RefCell,
    collections::VecDeque,
    io::{self, IsTerminal, Read, Write},
};
#[cfg(unix)]
use std::{
    fs::{File, OpenOptions},
    os::fd::{AsFd, AsRawFd},
};

static INPUT_HOST: std::sync::Mutex<std::sync::Weak<crate::extensions::Host>> =
    std::sync::Mutex::new(std::sync::Weak::new());
/// First SIGTERM/SIGHUP received by an interactive or print-mode process.
/// Upstream keeps its handlers registered until cleanup finishes and exits
/// gracefully, so readers surface this as EOF instead of dying in raw mode.
#[cfg(unix)]
static PROCESS_SIGNAL: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
pub(crate) fn process_signal() -> i32 {
    #[cfg(unix)]
    {
        PROCESS_SIGNAL.load(std::sync::atomic::Ordering::Relaxed)
    }
    #[cfg(not(unix))]
    {
        0
    }
}
/// Record the first termination signal; returns true only for that signal.
#[cfg(unix)]
pub(crate) fn set_process_signal(signal: i32) -> bool {
    PROCESS_SIGNAL
        .compare_exchange(
            0,
            signal,
            std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::SeqCst,
        )
        .is_ok()
}
/// Mirror upstream `InteractiveMode.registerSignalHandlers` (and print mode):
/// SIGTERM/SIGHUP abort in-flight work and unwind through normal shutdown so
/// the session_shutdown hook runs and the terminal is restored.
#[cfg(unix)]
pub(crate) fn install_signal_handler(
    cancel: std::sync::Arc<std::sync::Mutex<crate::provider::Cancellation>>,
) -> Result<signal_hook::iterator::Handle, Error> {
    use signal_hook::{
        consts::{SIGHUP, SIGTERM},
        iterator::Signals,
    };
    let mut signals = Signals::new([SIGTERM, SIGHUP])?;
    let handle = signals.handle();
    std::thread::spawn(move || {
        for signal in signals.forever() {
            if set_process_signal(signal) {
                cancel.lock().unwrap().abort();
            }
        }
    });
    Ok(handle)
}
#[cfg(unix)]
type InputMode = rustix::termios::Termios;
#[cfg(windows)]
type InputMode = u32;
pub(crate) fn publish_working_frame(active: bool, frame: &str, message: &str, verbatim: bool) {
    if let Some(host) = INPUT_HOST.lock().unwrap().upgrade() {
        host.working_frame(active, frame, message, verbatim);
    }
}
pub(crate) fn set_input_host(host: Option<std::sync::Arc<crate::extensions::Host>>) {
    *INPUT_HOST.lock().unwrap() = host
        .as_ref()
        .map(std::sync::Arc::downgrade)
        .unwrap_or_default();
}

thread_local! {
    // A paste read may also receive following keys destined for a nested selector.
    static HANDLED_TYPEAHEAD: RefCell<VecDeque<u8>> = const { RefCell::new(VecDeque::new()) };
    static TYPEAHEAD: RefCell<VecDeque<u8>> = const { RefCell::new(VecDeque::new()) };
    static MODES: RefCell<Vec<Mode>> = const { RefCell::new(Vec::new()) };
    static ORIGINAL_INPUT: RefCell<Option<InputMode>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Selector,
    SessionSelector,
    ModelSelector,
    ThinkingSelector,
    ScopedModels,
    ConfigSelector,
    TreeSelector,
    DialogInput,
    DialogEditor,
    FullscreenEditor,
    InlineEditor,
}

impl Mode {
    pub fn is_selector(self) -> bool {
        matches!(
            self,
            Self::Selector
                | Self::SessionSelector
                | Self::ModelSelector
                | Self::ThinkingSelector
                | Self::TreeSelector
                | Self::ScopedModels
                | Self::ConfigSelector
        )
    }
}

pub(crate) struct Terminal {
    bindings: crate::keybindings::Bindings,
    pub menu_visible: bool,
    pub menu_action: Option<Key>,
    key_bytes: Option<Vec<u8>>,
    pub(crate) editor_input: Option<Vec<u8>>,
    transformed: VecDeque<u8>,
    reading_transformed: bool,
    mode: Mode,
    entered: bool,
    #[cfg(unix)]
    readiness: popol::Sources<()>,
    #[cfg(unix)]
    events: Vec<popol::Event<()>>,
    #[cfg(unix)]
    file: File,
    #[cfg(unix)]
    pub output: File,
    #[cfg(windows)]
    pub output: crate::windows_console::Output,
    #[cfg(unix)]
    restore: InputMode,
    #[cfg(windows)]
    raw: Option<crate::windows_console::RawInput>,
    #[cfg(windows)]
    vt_output: Option<crate::windows_console::VirtualTerminalOutput>,
    pub height: usize,
    pub width: usize,
}
/// Read shell interrupts while retaining the remaining bytes for the editor.
/// The outer editor already owns the terminal mode and screen.
#[cfg(any(unix, windows))]
pub(crate) struct BashInput {
    terminal: Terminal,
    pending: Vec<u8>,
    paste: bool,
}
#[cfg(any(unix, windows))]
impl BashInput {
    pub fn active() -> Result<Option<Self>, Error> {
        let Some(mode @ (Mode::InlineEditor | Mode::FullscreenEditor)) =
            MODES.with_borrow(|modes| modes.last().copied())
        else {
            return Ok(None);
        };
        #[cfg(unix)]
        let terminal = {
            let input = File::from(io::stdin().as_fd().try_clone_to_owned()?);
            let output = File::from(io::stdout().as_fd().try_clone_to_owned()?);
            let restore = rustix::termios::tcgetattr(&input)?;
            Terminal::reader(input, output, mode, restore)
        };
        #[cfg(windows)]
        let terminal = Terminal::console_reader(false, mode);
        Ok(Some(Self {
            terminal,
            pending: Vec::new(),
            paste: false,
        }))
    }
    pub fn poll(&mut self, cancel: &crate::provider::Cancellation) -> Result<(), Error> {
        // Limit each pass so a large paste never starves process output.
        for _ in 0..256 {
            self.terminal.key_bytes = Some(Vec::new());
            let key = self.terminal.poll_key()?;
            let bytes = self.terminal.key_bytes.take().unwrap();
            let Some(key) = key else { break };
            if key == Key::Eof
                || (!self.paste && self.terminal.bindings.resolve(&bytes, key) == Key::Cancel)
            {
                cancel.abort();
                break;
            }
            self.pending.extend_from_slice(&bytes);
            if key == Key::Paste {
                self.paste = true;
            } else if self.paste && self.pending.ends_with(b"\x1b[201~") {
                self.paste = false;
            }
        }
        Ok(())
    }
    pub fn replay(&mut self) {
        self.pending.extend(self.terminal.transformed.drain(..));
        HANDLED_TYPEAHEAD.with_borrow_mut(|queue| {
            for byte in self.pending.drain(..).rev() {
                queue.push_front(byte);
            }
        });
        self.paste = false;
    }
}
#[cfg(any(unix, windows))]
impl Drop for BashInput {
    fn drop(&mut self) {
        self.replay();
    }
}
impl Read for Terminal {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = if self.reading_transformed {
            self.transformed.read(buf)?
        } else {
            let count = TYPEAHEAD.with_borrow_mut(|pending| pending.read(buf))?;
            if count == 0 {
                #[cfg(unix)]
                let count = self.file.read(buf)?;
                #[cfg(windows)]
                let count = crate::windows_console::read_input(buf)?;
                count
            } else {
                count
            }
        };
        if let Some(bytes) = &mut self.key_bytes {
            bytes.extend_from_slice(&buf[..n]);
        }
        Ok(n)
    }
}

impl Terminal {
    #[cfg(unix)]
    fn dimensions(file: &File) -> Option<(usize, usize)> {
        terminal_size::terminal_size_using_fd(file.as_raw_fd())
            .map(|(w, h)| (usize::from(w.0), usize::from(h.0)))
    }
    fn current_dimensions(&self) -> Option<(usize, usize)> {
        #[cfg(unix)]
        return Self::dimensions(&self.file);
        #[cfg(windows)]
        return self.output.dimensions();
    }
    fn timed_read(&mut self, buf: &mut [u8]) -> io::Result<Option<usize>> {
        if self.reading_transformed {
            return if self.transformed.is_empty() {
                Ok(None)
            } else {
                self.read(buf).map(Some)
            };
        }
        if !TYPEAHEAD.with_borrow(VecDeque::is_empty) {
            return self.read(buf).map(Some);
        }
        if self.wait_input(std::time::Duration::from_millis(100))? {
            self.read(buf).map(Some)
        } else {
            Ok(None)
        }
    }
    #[cfg(unix)]
    fn wait_input(&mut self, timeout: std::time::Duration) -> io::Result<bool> {
        self.events.clear();
        match self.readiness.wait_timeout(&mut self.events, timeout) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::TimedOut => Ok(false),
            Err(error) => Err(error),
        }
    }
    #[cfg(windows)]
    fn wait_input(&mut self, timeout: std::time::Duration) -> io::Result<bool> {
        crate::windows_console::wait_input(timeout)
    }
    #[cfg(unix)]
    fn restore_input(file: &File, mode: &InputMode) -> Result<(), Error> {
        rustix::termios::tcsetattr(file, rustix::termios::OptionalActions::Now, mode)?;
        #[cfg(target_vendor = "apple")]
        if mode.local_modes.contains(rustix::termios::LocalModes::ICANON) {
            // Darwin sets PENDIN on return to canonical mode. Let the line
            // discipline reprocess queued input without reading or flushing it.
            rustix::io::ioctl_fionread(file)?;
        }
        Ok(())
    }
    pub(crate) fn acknowledge_startup(prompt: &str) -> Result<(), Error> {
        #[cfg(unix)]
        {
            let mut input = File::from(io::stdin().as_fd().try_clone_to_owned()?);
            let restore = rustix::termios::tcgetattr(&input)?;
            let mut raw = restore.clone();
            raw.make_raw();
            rustix::termios::tcsetattr(&input, rustix::termios::OptionalActions::Now, &raw)?;
            let result = (|| -> io::Result<()> {
                writeln!(io::stdout(), "{prompt}\r")?;
                io::stdout().flush()?;
                input.read(&mut [0; 1024])?;
                Ok(())
            })();
            let restored = Self::restore_input(&input, &restore);
            result?;
            restored?;
        }
        #[cfg(windows)]
        {
            let _raw = crate::windows_console::RawInput::enter()?;
            writeln!(io::stdout(), "{prompt}")?;
            io::stdout().flush()?;
            crate::windows_console::read_input(&mut [0; 1024])?;
        }
        println!();
        Ok(())
    }

    #[cfg(unix)]
    pub fn open(mode: Mode) -> Result<Self, Error> {
        let (file, output) = if !mode.is_selector() {
            (
                File::from(io::stdin().as_fd().try_clone_to_owned()?),
                File::from(io::stdout().as_fd().try_clone_to_owned()?),
            )
        } else if io::stdin().is_terminal() && io::stderr().is_terminal() {
            (
                File::from(io::stdin().as_fd().try_clone_to_owned()?),
                File::from(io::stderr().as_fd().try_clone_to_owned()?),
            )
        } else {
            let tty = OpenOptions::new()
                .read(true)
                .write(true)
                .open("/dev/tty")
                .map_err(|_| {
                    if mode == Mode::ConfigSelector {
                        "config requires a terminal"
                    } else {
                        "--resume requires a terminal"
                    }
                })?;
            (tty.try_clone()?, tty)
        };
        let restore = rustix::termios::tcgetattr(&file)?;
        let mut term = Self::reader(file, output, mode, restore);
        term.enter()?;
        Ok(term)
    }
    #[cfg(windows)]
    pub fn open(mode: Mode) -> Result<Self, Error> {
        if !io::stdin().is_terminal() {
            return Err("Interactive mode requires a terminal".into());
        }
        let stderr = mode.is_selector() && io::stderr().is_terminal();
        if !stderr && !io::stdout().is_terminal() {
            return Err("Interactive mode requires a terminal output".into());
        }
        let mut terminal = Self::console_reader(stderr, mode);
        terminal.vt_output = Some(crate::windows_console::VirtualTerminalOutput::enable_for(
            stderr,
        ));
        terminal.enter()?;
        Ok(terminal)
    }
    #[cfg(windows)]
    fn console_reader(stderr: bool, mode: Mode) -> Self {
        let output = crate::windows_console::Output::new(stderr);
        let (width, height) = output
            .dimensions()
            .unwrap_or_else(crate::interactive::fallback_terminal_dimensions);
        Self {
            bindings: crate::keybindings::Bindings::load(mode),
            menu_visible: false,
            menu_action: None,
            key_bytes: None,
            editor_input: None,
            transformed: VecDeque::new(),
            reading_transformed: false,
            mode,
            entered: false,
            output,
            raw: None,
            vt_output: None,
            width,
            height,
        }
    }
    #[cfg(unix)]
    fn reader(file: File, output: File, mode: Mode, restore: InputMode) -> Self {
        let (width, height) = Self::dimensions(&file)
            .unwrap_or_else(crate::interactive::fallback_terminal_dimensions);
        let mut readiness = popol::Sources::new();
        readiness.register((), &file, popol::interest::READ);
        Self {
            bindings: crate::keybindings::Bindings::load(mode),
            menu_visible: false,
            menu_action: None,
            key_bytes: None,
            editor_input: None,
            transformed: VecDeque::new(),
            reading_transformed: false,
            readiness,
            events: Vec::with_capacity(1),
            mode,
            entered: false,
            file,
            output,
            restore,
            height,
            width,
        }
    }
    pub fn description(&mut self, text: &str) -> io::Result<()> {
        for line in text.lines() {
            let plain: String = line
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            for row in
                crate::display_rows::display_rows(&plain, self.width.saturating_sub(1).max(1))
            {
                writeln!(self.output, "{}\r", row.text(&plain))?;
            }
        }
        Ok(())
    }
    pub fn branch_summary() -> Result<Self, Error> {
        let mut terminal = Self::open(Mode::Selector)?;
        writeln!(
            terminal.output,
            "\x1b[H\x1b[2JSummarizing branch…   Esc cancel"
        )?;
        Ok(terminal)
    }
    pub fn summary_cancelled(&mut self) -> Result<bool, Error> {
        Ok(matches!(
            self.poll_key()?,
            Some(Key::Cancel | Key::Interrupt | Key::Eof)
        ))
    }
    pub fn enter(&mut self) -> Result<(), Error> {
        #[cfg(unix)]
        {
            use rustix::termios::{
                InputModes, LocalModes, OptionalActions, SpecialCodeIndex, tcgetattr, tcsetattr,
            };
            let mut raw = tcgetattr(&self.file)?;
            raw.local_modes.remove(
                LocalModes::ICANON | LocalModes::ECHO | LocalModes::ISIG | LocalModes::IEXTEN,
            );
            raw.input_modes.remove(InputModes::ICRNL | InputModes::IXON);
            raw.special_codes[SpecialCodeIndex::VMIN] = 1;
            raw.special_codes[SpecialCodeIndex::VTIME] = 0;
            tcsetattr(&self.file, OptionalActions::Now, &raw)?;
        }
        #[cfg(windows)]
        {
            self.raw = Some(crate::windows_console::RawInput::enter()?);
        }
        let parent = MODES.with_borrow_mut(|modes| {
            let parent = modes.last().copied();
            modes.push(self.mode);
            parent
        });
        self.entered = true;
        if parent.is_none() {
            #[cfg(unix)]
            let original = self.restore.clone();
            #[cfg(windows)]
            let original = self.raw.as_ref().unwrap().original();
            ORIGINAL_INPUT.with_borrow_mut(|slot| *slot = Some(original));
        }
        if !matches!(self.mode, Mode::InlineEditor | Mode::FullscreenEditor) {
            crate::working_indicator::dialog(true)?;
        }
        if matches!(parent, None | Some(Mode::InlineEditor)) && self.mode != Mode::InlineEditor {
            write!(self.output, "\x1b[?1049h")?;
        }
        if self.mode.is_selector() {
            write!(self.output, "\x1b[?2004l\x1b[?25l")?;
        } else {
            write!(self.output, "\x1b[?2004h")?;
        }
        Ok(())
    }

    pub(crate) fn foreground<T>(&mut self, run: impl FnOnce() -> T) -> Result<T, Error> {
        self.leave()?;
        let original = ORIGINAL_INPUT.with_borrow(Clone::clone);
        let result = if let Some(original) = original {
            // A dialog can sit on top of another raw terminal. Restore the
            // original input and screen while the foreground process owns them.
            #[cfg(unix)]
            let parent = rustix::termios::tcgetattr(&self.file)?;
            #[cfg(windows)]
            let parent = crate::windows_console::input_mode()?;
            let alternate =
                MODES.with_borrow(|modes| modes.iter().any(|&mode| mode != Mode::InlineEditor));
            self.set_input_mode(&original)?;
            let result = (|| -> Result<T, Error> {
                write!(self.output, "\x1b[?2004l")?;
                if alternate {
                    write!(self.output, "\x1b[?1049l")?;
                }
                self.output.flush()?;
                Ok(run())
            })();
            self.set_input_mode(&parent)?;
            if alternate {
                write!(self.output, "\x1b[?1049h")?;
            }
            result?
        } else {
            self.output.flush()?;
            run()
        };
        self.enter()?;
        Ok(result)
    }

    fn set_input_mode(&self, mode: &InputMode) -> Result<(), Error> {
        #[cfg(unix)]
        Self::restore_input(&self.file, mode)?;
        #[cfg(windows)]
        crate::windows_console::set_input_mode(*mode)?;
        Ok(())
    }
    pub fn key(&mut self) -> Result<Key, Error> {
        self.menu_action = None;
        if self.transformed.is_empty() {
            HANDLED_TYPEAHEAD.with_borrow_mut(|queue| self.transformed.append(queue));
        }
        self.reading_transformed = !self.transformed.is_empty();
        if !self.reading_transformed {
            let host = INPUT_HOST
                .lock()
                .unwrap()
                .upgrade()
                .filter(|h| h.has_input_listeners());
            if let Some(host) = host {
                let recording = self.key_bytes.replace(Vec::new());
                let key = self.read_key();
                let mut raw = self.key_bytes.take().unwrap();
                let key = key?;
                if raw.is_empty() {
                    self.key_bytes = recording;
                    return Ok(key);
                }
                if key == Key::Paste {
                    raw.extend(self.paste_bytes()?);
                    raw.extend_from_slice(b"\x1b[201~");
                }
                self.key_bytes = recording;
                let input = String::from_utf8_lossy(&raw);
                let data = host.terminal_input(&input)?;
                if data.is_empty() {
                    return Ok(Key::Ignore);
                }
                self.transformed.extend(data.bytes());
                self.reading_transformed = true;
            }
        }
        if self.key_bytes.is_some()
            || (!self.bindings.active() && !self.menu_visible && self.editor_input.is_none())
        {
            return self.read_key();
        }
        self.key_bytes = Some(Vec::new());
        let key = self.read_key();
        let bytes = self.key_bytes.take().unwrap();
        let key = self.bindings.resolve(&bytes, key?);
        if let Some(raw) = &mut self.editor_input {
            raw.extend_from_slice(&bytes);
        }
        if self.menu_visible
            && !matches!(
                key,
                Key::Interrupt | Key::Edit(EditKey::App(EditorEvent::Shortcut(_)))
            )
        {
            self.menu_action = self.bindings.menu_action(&bytes);
        }
        Ok(key)
    }
    pub(crate) fn component_input(&mut self) -> Result<Option<(Key, Vec<u8>)>, Error> {
        self.key_bytes = Some(Vec::new());
        let key = self.poll_key()?;
        let mut raw = self.key_bytes.take().unwrap();
        if key == Some(Key::Paste) {
            raw.extend(self.paste_bytes()?);
            raw.extend_from_slice(b"\x1b[201~");
        }
        Ok(key.map(|key| (key, raw)))
    }
    pub(crate) fn replay_component_input(&mut self, mut bytes: Vec<u8>) {
        bytes.extend(self.transformed.drain(..));
        HANDLED_TYPEAHEAD.with_borrow_mut(|queue| {
            for byte in bytes.into_iter().rev() {
                queue.push_front(byte);
            }
        });
    }
    pub fn poll_key(&mut self) -> Result<Option<Key>, Error> {
        self.wait_key(std::time::Duration::ZERO)
    }
    pub fn wait_key(&mut self, timeout: std::time::Duration) -> Result<Option<Key>, Error> {
        if self.transformed.is_empty()
            && HANDLED_TYPEAHEAD.with_borrow(VecDeque::is_empty)
            && TYPEAHEAD.with_borrow(VecDeque::is_empty)
        {
            if let Some((w, h)) = self.current_dimensions()
                && (w, h) != (self.width, self.height)
            {
                self.width = w;
                self.height = h;
                return Ok(Some(Key::Resize));
            }
            if !self.wait_input(timeout)? {
                return Ok(None);
            }
        }
        self.key().map(Some)
    }
    pub fn key_label<'a>(&'a self, key: Key, fallback: &'a str) -> &'a str {
        self.bindings.label(key, fallback)
    }
    pub fn scope_key_label(&self) -> &str {
        self.bindings.label(Key::Scope, "Tab")
    }
    pub fn selection_hint(&self, verb: &str, navigation: bool) -> String {
        let mut hint = String::new();
        if navigation {
            let up = self.bindings.label(Key::Up, "↑");
            let down = self.bindings.label(Key::Down, "↓");
            if up == "↑" && down == "↓" {
                hint.push_str("↑↓ select   ");
            } else {
                hint.push_str(&format!("{up}/{down} select   "));
            }
        }
        let confirm = self.bindings.label(Key::Enter, "Enter");
        let cancel = self.bindings.label(Key::Cancel, "Esc");
        hint.push_str(&format!("{confirm} {verb}   {cancel} cancel"));
        if self.mode == Mode::TreeSelector {
            let fold = self.bindings.label(Key::TreeFold(true), "Ctrl+←");
            let unfold = self.bindings.label(Key::TreeFold(false), "Ctrl+→");
            let label = self.bindings.label(Key::Text('L'), "Shift+L");
            let timestamp = self.bindings.label(Key::Text('T'), "Shift+T");
            hint.push_str(&format!(
                "\r\n{fold}/{unfold} branch   {label} label   {timestamp} label time"
            ));
        }
        if matches!(self.mode, Mode::ModelSelector | Mode::ThinkingSelector) {
            hint.push_str(&format!(
                "   {} set default",
                self.bindings.label(Key::Sort, "^S")
            ));
        }
        hint
    }
    pub fn set_shortcuts(&mut self, shortcuts: &[json::JsonValue]) {
        self.bindings.set_shortcuts(shortcuts);
    }
    pub fn print_hotkeys(&self) {
        self.bindings.print_hotkeys();
    }
    pub fn reload_bindings(&mut self) {
        self.bindings = crate::keybindings::Bindings::load(self.mode);
    }
    fn read_key(&mut self) -> Result<Key, Error> {
        let mut byte = [0];
        loop {
            if process_signal() != 0 {
                return Ok(Key::Eof);
            }
            if let Some((width, height)) = self.current_dimensions()
                && (width, height) != (self.width, self.height)
            {
                (self.width, self.height) = (width, height);
                return Ok(Key::Resize);
            }
            match self.timed_read(&mut byte)? {
                Some(0) => return Ok(Key::Eof),
                Some(_) => break,
                None => continue,
            }
        }
        Ok(match byte[0] {
            27 => self.escape_key()?,
            8 if is_windows_terminal_session() => {
                if self.mode == Mode::SessionSelector {
                    Key::DeleteSessionIfQueryEmpty
                } else {
                    Key::Ignore
                }
            }
            b if b < 32 || b == 127 => control_key(b, self.mode),
            b => {
                let count = match b {
                    0..=127 => 1,
                    194..=223 => 2,
                    224..=239 => 3,
                    240..=244 => 4,
                    _ => return Ok(Key::Ignore),
                };
                let mut bytes = [0; 4];
                bytes[0] = b;
                self.read_exact(&mut bytes[1..count])?;
                std::str::from_utf8(&bytes[..count])
                    .ok()
                    .and_then(|s| s.chars().next())
                    .map(Key::Text)
                    .unwrap_or(Key::Ignore)
            }
        })
    }
    pub(crate) fn paste_bytes(&mut self) -> Result<Vec<u8>, Error> {
        let mut bytes = Vec::new();
        const END: &[u8] = b"\x1b[201~";
        let mut chunk = [0; 8192];
        loop {
            let count = self.read(&mut chunk)?;
            if count == 0 {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
            }
            let start = bytes.len().saturating_sub(END.len() - 1);
            bytes.extend_from_slice(&chunk[..count]);
            if let Some(offset) = bytes[start..]
                .windows(END.len())
                .position(|part| part == END)
            {
                let end = start + offset;
                let replay = |pending: &mut VecDeque<u8>| {
                    for &byte in bytes[end + END.len()..].iter().rev() {
                        pending.push_front(byte);
                    }
                };
                if self.reading_transformed {
                    replay(&mut self.transformed)
                } else {
                    TYPEAHEAD.with_borrow_mut(replay)
                }
                bytes.truncate(end);
                break;
            }
        }
        Ok(bytes)
    }
    pub fn paste(&mut self) -> Result<String, Error> {
        Ok(Self::normalize_paste(&self.paste_bytes()?))
    }
    pub(crate) fn normalize_paste(bytes: &[u8]) -> String {
        static CONTROL_LETTER: std::sync::LazyLock<regex_lite::Regex> =
            std::sync::LazyLock::new(|| regex_lite::Regex::new(r"\x1b\[([0-9]+);5u").unwrap());
        let text = String::from_utf8_lossy(bytes);
        let decoded =
            CONTROL_LETTER.replace_all(&text, |captures: &regex_lite::Captures<'_>| match captures
                [1]
            .parse::<u8>()
            {
                Ok(code) if code.is_ascii_alphabetic() => char::from(code & 31).to_string(),
                _ => captures[0].to_owned(),
            });
        let normalized = decoded
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\t', "    ");
        normalized
            .chars()
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
            .collect()
    }

    fn escape_key(&mut self) -> Result<Key, Error> {
        let mut byte = [0];
        if self.timed_read(&mut byte)? != Some(1) {
            return Ok(Key::Cancel);
        }
        Ok(match byte[0] {
            29 => Key::Edit(EditKey::JumpBackward),
            b'b' => Key::Edit(EditKey::WordLeft),
            b'f' => Key::Edit(EditKey::WordRight),
            b'd' => Key::Edit(EditKey::KillWordForward),
            b'y' => Key::Edit(EditKey::YankPop),
            8 | 127 => Key::WordErase,
            13 if matches!(self.mode, Mode::InlineEditor | Mode::FullscreenEditor) => {
                Key::Edit(EditKey::FollowUp)
            }
            10 | 13 => Key::Edit(EditKey::Newline),
            kind @ (b']' | b'P' | b'_') => {
                let mut escape = false;
                while self.timed_read(&mut byte)? == Some(1) {
                    if (escape && byte[0] == b'\\') || (kind == b']' && byte[0] == 7) {
                        break;
                    }
                    escape = byte[0] == 27;
                }
                Key::Ignore
            }
            b'[' | b'O' => {
                let csi = byte[0] == b'[';
                let mut sequence = Vec::new();
                while sequence.len() < 4096 && self.timed_read(&mut byte)? == Some(1) {
                    sequence.push(byte[0]);
                    if (0x40..=0x7e).contains(&byte[0]) {
                        break;
                    }
                }
                let sequence = match (csi, sequence.as_slice()) {
                    (false, b"d") => b"1;5D",
                    (false, b"c") => b"1;5C",
                    (_, sequence) => sequence,
                };
                match sequence {
                    [
                        ..,
                        b':',
                        b'3',
                        b'u' | b'~' | b'A' | b'B' | b'C' | b'D' | b'H' | b'F',
                    ] if csi => Key::Release,
                    b"M" if csi => {
                        for _ in 0..3 {
                            if self.timed_read(&mut byte)? != Some(1) {
                                break;
                            }
                        }
                        Key::Ignore
                    }
                    b"M" => Key::Enter,
                    b"Z" if !self.mode.is_selector() => {
                        Key::Edit(EditKey::App(EditorEvent::CycleThinking))
                    }
                    b"1;3A" if self.mode == Mode::ScopedModels => Key::ModelReorder(true),
                    b"1;3B" if self.mode == Mode::ScopedModels => Key::ModelReorder(false),
                    b"A" => Key::Up,
                    b"B" => Key::Down,
                    b"C" => Key::Right,
                    b"D" => Key::Left,
                    b"1;3D" | b"1;5D" if self.mode == Mode::TreeSelector => Key::TreeFold(true),
                    b"1;3C" | b"1;5C" if self.mode == Mode::TreeSelector => Key::TreeFold(false),
                    b"1;3D" | b"1;5D" => Key::Edit(EditKey::WordLeft),
                    b"1;3C" | b"1;5C" => Key::Edit(EditKey::WordRight),
                    b"H" | b"7~" | b"1~" | b"1;5H" | b"7^" => Key::Home,
                    b"F" | b"8~" | b"4~" | b"1;5F" | b"8^" => Key::End,
                    b"3~" | b"3;2~" => Key::Edit(EditKey::DeleteForward),
                    b"3;3~" => Key::Edit(EditKey::KillWordForward),
                    b"13;2~" | b"13;2u" | b"27;2;13~" | b"106;5u" => Key::Edit(EditKey::Newline),
                    b"200~" => Key::Paste,
                    b"5~" | b"5;5~" | b"5^" => Key::PageUp,
                    b"6~" | b"6;5~" | b"6^" => Key::PageDown,
                    _ => encoded_key(&sequence, self.mode).unwrap_or(Key::Ignore),
                }
            }
            _ => Key::Ignore,
        })
    }
}
pub(crate) fn is_windows_terminal_session() -> bool {
    let configured = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    // Windows console input delivers its own Backspace control character.
    cfg!(unix)
        && configured("WT_SESSION")
        && !["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"]
            .into_iter()
            .any(configured)
}

fn control_key(byte: u8, mode: Mode) -> Key {
    match byte {
        1 if mode == Mode::ScopedModels => Key::ModelsEnable(true),
        24 if mode == Mode::ScopedModels => Key::ModelsEnable(false),
        16 if mode == Mode::ScopedModels => Key::ModelProvider,
        3 if mode == Mode::ScopedModels => Key::Interrupt,
        4 if mode == Mode::TreeSelector => Key::TreeFilter(0),
        20 if mode == Mode::TreeSelector => Key::TreeFilter(1),
        21 if mode == Mode::TreeSelector => Key::TreeFilter(2),
        12 if mode == Mode::TreeSelector => Key::TreeFilter(3),
        1 if mode == Mode::TreeSelector => Key::TreeFilter(4),
        15 if mode == Mode::TreeSelector => Key::TreeCycle(true),
        24 if mode == Mode::TreeSelector => Key::TreeCopy,
        20 if matches!(mode, Mode::FullscreenEditor | Mode::InlineEditor) => {
            Key::Edit(EditKey::App(EditorEvent::ToggleThinking))
        }
        15 if matches!(mode, Mode::FullscreenEditor | Mode::InlineEditor) => {
            Key::Edit(EditKey::App(EditorEvent::ExpandTools))
        }
        3 if mode.is_selector() => Key::Cancel,
        3 => Key::Interrupt,
        4 => Key::Delete,
        18 => Key::Rename,
        1 => Key::Home,
        5 => Key::End,
        21 => Key::Clear,
        23 => Key::WordErase,
        29 => Key::Edit(EditKey::JumpForward),
        31 => Key::Edit(EditKey::Undo),
        10 if mode == Mode::DialogInput => Key::Enter,
        10 if !mode.is_selector() => Key::Edit(EditKey::Newline),
        10 | 13 => Key::Enter,
        2 => Key::Left,
        6 => Key::Right,
        7 if !mode.is_selector() => Key::Edit(EditKey::External),
        11 => Key::Edit(EditKey::KillEnd),
        12 if !mode.is_selector() => Key::Edit(EditKey::App(EditorEvent::SelectModel)),
        24 if !mode.is_selector() => Key::Edit(EditKey::App(EditorEvent::CopyMessage)),
        25 => Key::Edit(EditKey::Yank),
        9 => Key::Scope,
        19 => Key::Sort,
        14 => Key::Named,
        16 if !mode.is_selector() => Key::Edit(EditKey::App(EditorEvent::CycleModel(
            crate::model_scope::Direction::Forward,
        ))),
        16 => Key::Path,
        8 | 127 => Key::Erase,
        _ => Key::Ignore,
    }
}

pub(crate) struct KittyKey {
    code: u32,
    shifted: Option<u32>,
    base: Option<u32>,
    modifiers: u32,
}

impl KittyKey {
    pub(crate) fn parse(sequence: &[u8]) -> Option<Self> {
        let value = std::str::from_utf8(sequence).ok()?.strip_suffix('u')?;
        let (keys, flags) = value.split_once(';').unwrap_or((value, "1"));
        let (flags, event) = flags.split_once(':').unwrap_or((flags, "1"));
        if !matches!(event, "1" | "2") {
            return None;
        }
        let mut codes = keys.split(':');
        let code = codes.next()?.parse().ok()?;
        let shifted = codes
            .next()
            .filter(|s| !s.is_empty())
            .map(str::parse)
            .transpose()
            .ok()?;
        let base = codes.next().map(str::parse).transpose().ok()?;
        if codes.next().is_some() {
            return None;
        }
        let modifiers = flags.parse::<u32>().ok()?.checked_sub(1)? & !(64 | 128);
        Some(Self {
            code,
            shifted,
            base,
            modifiers,
        })
    }

    fn parse_modify_other_keys(sequence: &[u8]) -> Option<Self> {
        let (flags, code) = std::str::from_utf8(sequence)
            .ok()?
            .strip_prefix("27;")?
            .strip_suffix('~')?
            .split_once(';')?;
        Some(Self {
            code: code.parse().ok()?,
            shifted: None,
            base: None,
            modifiers: flags.parse::<u32>().ok()?.checked_sub(1)? & !(64 | 128),
        })
    }

    pub(crate) fn parse_shortcut(sequence: &[u8]) -> Option<Self> {
        Self::parse(sequence).or_else(|| Self::parse_modify_other_keys(sequence))
    }

    fn shortcut_code(&self) -> u32 {
        let code = self.code;
        if self.modifiers & 1 != 0 && (65..=90).contains(&code) {
            return code + 32;
        }
        if char::from_u32(code)
            .is_some_and(|c| c.is_ascii_alphanumeric() || c.is_ascii_punctuation())
        {
            return code;
        }
        self.base.unwrap_or(code)
    }

    pub(crate) fn shortcut_encoding(&self) -> Vec<u8> {
        let code = match self.shortcut_code() {
            code @ 57399..=57408 => code - 57399 + u32::from(b'0'),
            code @ 57409..=57413 => u32::from(b"./*-+"[(code - 57409) as usize]),
            57414 => 13,
            57415 => u32::from(b'='),
            57416 => u32::from(b','),
            code @ 57417..=57418 => code - 57417 + 57350,
            code @ 57419..=57424 => code - 57419 + 57352,
            57425 => 57348,
            57426 => 57349,
            code => code,
        };
        format!("\x1b[{code};{}u", self.modifiers + 1).into_bytes()
    }
}

fn encoded_key(sequence: &[u8], mode: Mode) -> Option<Key> {
    let (code, shifted, modifiers) = if let Some(key) = KittyKey::parse(sequence) {
        let code = if key.modifiers > 1 {
            key.shortcut_code()
        } else {
            key.code
        };
        (code, key.shifted, key.modifiers)
    } else {
        let key = KittyKey::parse_modify_other_keys(sequence)?;
        (key.code, None, key.modifiers)
    };
    if !mode.is_selector() && modifiers == 1 && code == 9 {
        return Some(Key::Edit(EditKey::App(EditorEvent::CycleThinking)));
    }
    if !mode.is_selector() && modifiers == 5 && matches!(code, 80 | 112) {
        return Some(Key::Edit(EditKey::App(EditorEvent::CycleModel(
            crate::model_scope::Direction::Backward,
        ))));
    }
    if mode == Mode::TreeSelector && modifiers == 5 && matches!(code, 79 | 111) {
        return Some(Key::TreeCycle(false));
    }
    if modifiers == 4 && (97..=122).contains(&code) {
        return Some(control_key((code - 96) as u8, mode));
    }
    if mode == Mode::ScopedModels && modifiers == 2 && matches!(code, 57352 | 57419 | 57353 | 57420)
    {
        return Some(Key::ModelReorder(matches!(code, 57352 | 57419)));
    }
    if mode == Mode::TreeSelector && matches!(modifiers, 2 | 4) {
        match code {
            57350 | 57417 => return Some(Key::TreeFold(true)),
            57351 | 57418 => return Some(Key::TreeFold(false)),
            _ => {}
        }
    }
    if modifiers > 1 {
        return Some(match (modifiers, code) {
            (2 | 4, 57350 | 57417) | (2, 98) => Key::Edit(EditKey::WordLeft),
            (2 | 4, 57351 | 57418) | (2, 102) => Key::Edit(EditKey::WordRight),
            (2, 100 | 57349 | 57426) => Key::Edit(EditKey::KillWordForward),
            (4, 127) if mode == Mode::SessionSelector => Key::DeleteSessionIfQueryEmpty,
            (2, 127) => Key::WordErase,
            (2, 121) => Key::Edit(EditKey::YankPop),
            (2, 13 | 57414) if matches!(mode, Mode::InlineEditor | Mode::FullscreenEditor) => {
                Key::Edit(EditKey::FollowUp)
            }
            (2, 13 | 57414) => Key::Edit(EditKey::Newline),
            (4, 57354 | 57421) => Key::PageUp,
            (4, 57355 | 57422) => Key::PageDown,
            (4, 57356 | 57423) => Key::Home,
            (4, 57357 | 57424) => Key::End,
            (4, 45) => Key::Edit(EditKey::Undo),
            (4, 93) => Key::Edit(EditKey::JumpForward),
            (6, 93) => Key::Edit(EditKey::JumpBackward),
            _ => return None,
        });
    }
    let code = if modifiers == 1 {
        shifted.unwrap_or(code)
    } else {
        code
    };
    Some(match code {
        13 | 57414 if modifiers == 1 => Key::Edit(EditKey::Newline),
        13 | 57414 => Key::Enter,
        27 => Key::Cancel,
        9 => Key::Scope,
        127 => Key::Erase,
        57399..=57408 => Key::Text(char::from(b'0' + (code - 57399) as u8)),
        57409..=57413 => Key::Text(char::from(b"./*-+"[(code - 57409) as usize])),
        57415 => Key::Text('='),
        57416 => Key::Text(','),
        57350 | 57417 => Key::Left,
        57351 | 57418 => Key::Right,
        57352 | 57419 => Key::Up,
        57353 | 57420 => Key::Down,
        57354 | 57421 => Key::PageUp,
        57355 | 57422 => Key::PageDown,
        57356 | 57423 => Key::Home,
        57357 | 57424 => Key::End,
        57349 | 57426 => Key::Edit(EditKey::DeleteForward),
        57344..=63743 => return None,
        _ => Key::Text(char::from_u32(code).filter(|c| !c.is_control())?),
    })
}

impl Terminal {
    pub fn leave(&mut self) -> Result<(), Error> {
        if self.entered {
            self.entered = false;
            let parent = MODES.with_borrow_mut(|modes| {
                modes.pop();
                modes.last().copied()
            });
            if parent.is_none() {
                ORIGINAL_INPUT.with_borrow_mut(|slot| *slot = None);
            }
            let end = match (parent, self.mode) {
                (None, Mode::InlineEditor) => "\x1b[?2004l",
                (None, _) => "\x1b[?2004l\x1b[?1049l",
                (Some(Mode::InlineEditor), mode) if mode != Mode::InlineEditor => {
                    "\x1b[?1049l\x1b[?2004h"
                }
                _ => "\x1b[2J\x1b[H\x1b[?2004h",
            };
            let _ = write!(self.output, "\x1b[?25h{end}");
            #[cfg(windows)]
            {
                self.raw.take();
                self.output.flush()?;
            }
            #[cfg(unix)]
            Self::restore_input(&self.file, &self.restore)?;
            if !matches!(self.mode, Mode::InlineEditor | Mode::FullscreenEditor) {
                crate::working_indicator::dialog(false)?;
            }
        }
        Ok(())
    }
}
impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.leave();
        if MODES.with_borrow(Vec::is_empty) {
            TYPEAHEAD.with_borrow_mut(VecDeque::clear);
        }
    }
}
#[cfg(all(test, unix))]
mod signal_tests {
    use super::*;
    #[test]
    fn termination_signal_aborts_cancellation_and_turns_terminal_reads_into_eof() {
        let cancel = crate::provider::Cancellation::default();
        let cell = std::sync::Arc::new(std::sync::Mutex::new(cancel.clone()));
        let handle = install_signal_handler(cell).unwrap();
        std::process::Command::new("/bin/kill")
            .args(["-TERM", &std::process::id().to_string()])
            .status()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while process_signal() == 0 {
            assert!(std::time::Instant::now() < deadline, "signal handler did not run");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(process_signal(), signal_hook::consts::SIGTERM);
        assert!(cancel.aborted());
        assert!(!set_process_signal(signal_hook::consts::SIGHUP), "first signal wins");
        let file = File::open("/dev/null").unwrap();
        let output = File::open("/dev/null").unwrap();
        let mut terminal = Terminal::reader(file, output, Mode::InlineEditor, String::new());
        assert!(matches!(terminal.read_key().unwrap(), Key::Eof));
        handle.close();
        PROCESS_SIGNAL.store(0, std::sync::atomic::Ordering::SeqCst);
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum EditorEvent {
    CacheWarmed,
    Shortcut(usize),
    CopyMessage,
    LoadTranscript,
    RefreshTranscript,
    RefreshHeader,
    ToggleThinking,
    ExpandTools,
    SessionCommand(&'static str),
    DoubleEscape,
    SelectModel,
    CycleThinking,
    Redraw,
    CycleModel(crate::model_scope::Direction),
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum EditKey {
    RefreshWidgets,
    Scroll(crate::editor_viewport::Scroll),
    App(EditorEvent),
    HistoryPrevious,
    HistoryNext,
    External,
    JumpForward,
    JumpBackward,
    Undo,
    WordLeft,
    WordRight,
    KillEnd,
    KillWordForward,
    Yank,
    YankPop,
    Newline,
    FollowUp,
    DeleteForward,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Key {
    Resize,
    Edit(EditKey),
    Paste,
    Interrupt,
    Eof,
    Enter,
    Cancel,
    Delete,
    DeleteSessionIfQueryEmpty,
    Rename,
    WordErase,
    Clear,
    PageUp,
    PageDown,
    Home,
    End,
    Left,
    Right,
    Scope,
    Sort,
    Named,
    ModelsEnable(bool),
    ModelProvider,
    ModelReorder(bool),
    TreeFilter(usize),
    TreeFold(bool),
    TreeCycle(bool),
    TreeCopy,
    Path,
    Erase,
    Up,
    Down,
    Text(char),
    Release,
    Ignore,
}
