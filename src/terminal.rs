//! Terminal handling shared by the conversation editor and its selectors.
use crate::Error;
use crate::stdin_buffer::{
    Event as InputEvent, Options as InputOptions, StdinBuffer, resolve_escape_timeout_ms,
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    io::{self, IsTerminal, Read, Write},
    time::{Duration, Instant},
    sync::{Arc, LazyLock, Mutex},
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
static SIGNALLED_AT: std::sync::OnceLock<(std::time::Instant, u64)> = std::sync::OnceLock::new();
/// When the terminal was closed (or Typo was told to end), as an instant and in Unix ms.
pub(crate) fn signalled_at() -> Option<(std::time::Instant, u64)> {
    SIGNALLED_AT.get().copied()
}
/// Record the first termination signal; returns true only for that signal.
#[cfg(unix)]
pub(crate) fn set_process_signal(signal: i32) -> bool {
    let _ = SIGNALLED_AT.set((std::time::Instant::now(), crate::hot_reload::now_ms()));
    PROCESS_SIGNAL
        .compare_exchange(
            0,
            signal,
            std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::SeqCst,
        )
        .is_ok()
}
#[cfg(unix)]
pub(crate) struct SignalHandler(signal_hook::iterator::Handle);
#[cfg(unix)]
impl Drop for SignalHandler {
    fn drop(&mut self) {
        self.0.close();
    }
}
/// Mirror upstream `InteractiveMode.registerSignalHandlers` (and print mode):
/// SIGTERM/SIGHUP abort in-flight work and unwind through normal shutdown so
/// the session_shutdown hook runs and the terminal is restored. Print mode
/// passes `include_sigint` so SIGINT does the same; interactive handles
/// Ctrl+C itself through raw-mode input and leaves SIGINT unregistered.
#[cfg(unix)]
pub(crate) fn install_signal_handler(
    cancel: std::sync::Arc<std::sync::Mutex<crate::provider::Cancellation>>,
    include_sigint: bool,
) -> Result<SignalHandler, Error> {
    use signal_hook::{
        consts::{SIGHUP, SIGINT, SIGTERM},
        iterator::Signals,
    };
    let mut registered = vec![SIGTERM, SIGHUP];
    if include_sigint {
        registered.push(SIGINT);
    }
    crate::oauth_http::signals::handle(&registered);
    let mut signals = Signals::new(registered)?;
    let handle = signals.handle();
    std::thread::spawn(move || {
        let mut interrupts = 0usize;
        for signal in signals.forever() {
            interrupts += usize::from(signal == SIGINT);
            if set_process_signal(signal) {
                cancel.lock().unwrap().abort();
            } else if signal == SIGINT && interrupts >= 2 {
                // A second Ctrl+C means "stop now", even if shutdown is stuck. A first
                // SIGINT after SIGTERM/SIGHUP still lets that shutdown finish.
                crate::proc::kill_running();
                crate::background_shells::manager().stop_all_reporting();
                crate::exit(130);
            }
        }
    });
    Ok(SignalHandler(handle))
}
#[cfg(unix)]
type InputMode = rustix::termios::Termios;
#[cfg(windows)]
type InputMode = u32;
pub(crate) fn publish_working_frame(active: bool, frame: &str, message: &str, verbatim: bool) {
    // Upgrade first: a host that stops reading blocks the write, and the key
    // loop needs this lock to read Ctrl+C.
    let host = INPUT_HOST.lock().unwrap().upgrade();
    if let Some(host) = host {
        host.working_frame(active, frame, message, verbatim);
    }
}
pub(crate) fn set_input_host(host: Option<std::sync::Arc<crate::extensions::Host>>) {
    *INPUT_HOST.lock().unwrap() = host
        .as_ref()
        .map(std::sync::Arc::downgrade)
        .unwrap_or_default();
    if let Some(host) = &host {
        host.keyboard_protocol(crate::keyboard_protocol::is_kitty_protocol_active());
    }
}

fn update_keyboard_protocol(active: bool) {
    if crate::keyboard_protocol::set_kitty_protocol_active(active) {
        let host = INPUT_HOST.lock().unwrap().upgrade();
        if let Some(host) = host {
            host.keyboard_protocol(active);
        }
    }
}

// A popup may open on the model thread while the prompt thread is waiting for
// a readable terminal. Discard that readiness if focus changed in the meantime.
static FOCUS_GENERATION: Mutex<u64> = Mutex::new(0);

fn dialog_focus(open: bool) -> io::Result<()> {
    let mut generation = FOCUS_GENERATION.lock().unwrap();
    *generation = generation.wrapping_add(1);
    crate::working_indicator::dialog(open)
}

/// Who may read the keyboard. Dialogs can open on several threads at once (a turn's
/// question over a background agent's approval); only the newest, the one on
/// screen, takes keys, so an answer never reaches a dialog hidden under it.
struct Keyboard {
    dialogs: Vec<u64>,
    last_id: u64,
    /// A program such as `$EDITOR` has the terminal: no dialog opens over it.
    foreground: bool,
}
static KEYBOARD: Mutex<Keyboard> = Mutex::new(Keyboard { dialogs: Vec::new(), last_id: 0, foreground: false });

fn keyboard() -> std::sync::MutexGuard<'static, Keyboard> {
    KEYBOARD.lock().unwrap_or_else(|e| e.into_inner())
}

impl Keyboard {
    fn open(&mut self) -> u64 {
        self.last_id += 1;
        self.dialogs.push(self.last_id);
        self.last_id
    }
    fn close(&mut self, id: u64) {
        self.dialogs.retain(|&open| open != id);
    }
    /// Another dialog, perhaps of another thread, already has the alternate screen.
    fn others(&self, id: Option<u64>) -> bool {
        self.dialogs.iter().any(|&open| Some(open) != id)
    }
    fn covers(&self, id: u64) -> bool {
        self.foreground || self.dialogs.last() != Some(&id)
    }
}

/// The terminal belongs to another program until this is dropped.
struct Foreground;
impl Foreground {
    fn begin() -> io::Result<Self> {
        keyboard().foreground = true;
        let held = Self;
        dialog_focus(true)?;
        Ok(held)
    }
}
impl Drop for Foreground {
    fn drop(&mut self) {
        keyboard().foreground = false;
        let _ = dialog_focus(false);
    }
}

/// The console the prompt editor owns, for dialogs opened by threads that did not
/// start as a turn (a subagent's approval).
static EDITOR_CONSOLE: Mutex<Option<ParentTerminal>> = Mutex::new(None);

#[derive(Clone)]
pub(crate) struct ParentTerminal {
    mode: Option<Mode>,
    original: Option<InputMode>,
}

impl ParentTerminal {
    /// Nest this thread's dialogs under the editor, so closing one leaves the
    /// editor's screen and input modes as they were.
    pub(crate) fn adopt_editor() {
        if MODES.with_borrow(Vec::is_empty)
            && let Some(editor) = EDITOR_CONSOLE.lock().unwrap_or_else(|e| e.into_inner()).clone()
        {
            editor.enter_turn_thread();
        }
    }

    /// Remember the calling thread's console as the editor's.
    pub(crate) fn publish(&self) {
        if !matches!(self.mode, Some(Mode::InlineEditor | Mode::FullscreenEditor)) {
            return;
        }
        *EDITOR_CONSOLE.lock().unwrap_or_else(|e| e.into_inner()) = Some(self.clone());
    }

    pub(crate) fn capture() -> Self {
        Self {
            mode: MODES.with_borrow(|modes| modes.last().copied()),
            original: ORIGINAL_INPUT.with_borrow(Clone::clone),
        }
    }

    pub(crate) fn enter_turn_thread(self) {
        MODES.with_borrow_mut(|modes| modes.extend(self.mode));
        ORIGINAL_INPUT.with_borrow_mut(|original| *original = self.original);
        HAS_LIVE_EDITOR.set(true);
    }
}

thread_local! {
    static HAS_LIVE_EDITOR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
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

// The editor, nested selectors and shell-input monitor all consume one physical
// console. A single transport read can contain keys for successive owners.
static CONSOLE_INPUT: LazyLock<Arc<Mutex<TerminalInput>>> =
    LazyLock::new(|| Arc::new(Mutex::new(TerminalInput::new())));

struct TerminalInput {
    /// Complete input units decoded from [`Self::stdin`].
    decoded: VecDeque<InputEvent>,
    /// The same reassembler `ProcessTerminal` uses for every stdin chunk.
    stdin: StdinBuffer,
    /// Extension-transformed and replayed input. It precedes transport data,
    /// so it gets its own reassembler rather than sharing a chunk boundary.
    priority_stdin: StdinBuffer,
    /// Already processed by terminal input listeners; dispatch before raw events.
    handled: VecDeque<InputEvent>,
    /// Input replayed from a negotiation-prefix timeout. It has already been
    /// inspected by the Kitty state machine and must bypass it on the way back.
    negotiation: VecDeque<InputEvent>,
    /// Bytes of a split UTF-8 code point waiting for the rest of the chunk.
    utf8_pending: Vec<u8>,
    eof: bool,
}

impl TerminalInput {
    fn new() -> Self {
        Self {
            decoded: VecDeque::new(),
            stdin: Terminal::input_buffer(),
            priority_stdin: Terminal::input_buffer(),
            handled: VecDeque::new(),
            negotiation: VecDeque::new(),
            utf8_pending: Vec::new(),
            eof: false,
        }
    }
    /// Decode UTF-8 incrementally so a code point split across reads is not
    /// replaced per chunk. Upstream sets `stdin.setEncoding("utf8")`, whose
    /// decoder holds an incomplete trailing sequence until the next chunk.
    fn take_decoded_utf8(&mut self) -> String {
        let mut text = String::new();
        let mut consumed = 0;
        while consumed < self.utf8_pending.len() {
            let bytes = &self.utf8_pending[consumed..];
            match std::str::from_utf8(bytes) {
                Ok(valid) => {
                    text.push_str(valid);
                    consumed = self.utf8_pending.len();
                }
                Err(error) => {
                    let valid = error.valid_up_to();
                    if valid > 0 {
                        text.push_str(
                            std::str::from_utf8(&bytes[..valid]).expect("checked valid prefix"),
                        );
                        consumed += valid;
                    }
                    if error.error_len().is_none() {
                        break;
                    }
                    text.push('\u{fffd}');
                    consumed += error.error_len().unwrap();
                }
            }
        }
        self.utf8_pending.drain(..consumed);
        text
    }
    fn feed_input(&mut self, data: &[u8], now_micros: u64) {
        self.utf8_pending.extend_from_slice(data);
        let text = self.take_decoded_utf8();
        if text.is_empty() {
            return;
        }
        let events = self.stdin.process_str(&text, now_micros);
        self.decoded.extend(events);
    }
    /// Handle replacement text before the next physical key from the same read.
    fn feed_priority(&mut self, data: &[u8], now_micros: u64) {
        if data.is_empty() {
            return;
        }
        let text = String::from_utf8_lossy(data);
        let events = self.priority_stdin.process_str(&text, now_micros);
        self.handled.extend(events);
    }

    fn next(&mut self, now: u64) -> Option<NextInput> {
        if self.priority_stdin.deadline().is_some_and(|due| due <= now) {
            self.handled.extend(self.priority_stdin.flush_pending());
        }
        if let Some(event) = self.negotiation.pop_front() {
            return Some(NextInput::Negotiation(event));
        }
        if let Some(event) = self.handled.pop_front() {
            return Some(NextInput::Handled(event));
        }
        if self.stdin.deadline().is_some_and(|due| due <= now) || self.eof {
            self.decoded.extend(self.stdin.flush_pending());
        }
        if let Some(event) = self.decoded.pop_front() {
            return Some(NextInput::Raw(event));
        }
        self.eof.then_some(NextInput::Eof)
    }

    fn deadline(&self) -> Option<u64> {
        self.stdin
            .deadline()
            .into_iter()
            .chain(self.priority_stdin.deadline())
            .min()
    }

    fn accept(&mut self, data: &[u8], now: u64) {
        if data.is_empty() {
            self.eof = true;
            if !self.utf8_pending.is_empty() {
                self.utf8_pending.clear();
                self.decoded.extend(self.stdin.process_str("\u{fffd}", now));
            }
        } else {
            self.feed_input(data, now);
        }
    }
}

pub(crate) struct Terminal {
    /// This dialog's place in `KEYBOARD`; `None` for the prompt editor.
    dialog: Option<u64>,
    /// Another dialog was on top at the last read, so this one must be redrawn.
    covered: bool,
    pub(crate) live_reader: bool,
    bindings: crate::keybindings::Bindings,
    pub menu_visible: bool,
    pub menu_action: Option<Key>,
    key_bytes: Option<Vec<u8>>,
    pub(crate) editor_input: Option<Vec<u8>>,
    /// Raw bytes for the most recently returned key, used by fullscreen
    /// overlays that interpret the same bytes contextually (transcript search).
    last_raw: Option<Vec<u8>>,
    input: Arc<Mutex<TerminalInput>>,
    /// Content of the last [`InputEvent::Paste`], handed to `paste_bytes`.
    pending_paste: Option<Vec<u8>>,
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
    restore: Option<InputMode>,
    #[cfg(windows)]
    raw: Option<crate::windows_console::RawInput>,
    #[cfg(windows)]
    vt_output: Option<crate::windows_console::VirtualTerminalOutput>,
    pub height: usize,
    pub width: usize,
}
static TYPED_AT: Mutex<Option<Instant>> = Mutex::new(None);

pub(crate) fn typed_within(window: std::time::Duration) -> bool {
    TYPED_AT.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|at| at.elapsed() < window)
}

/// What was pressed so far was not writing: it opened the question that follows.
pub(crate) fn forget_typed() {
    *TYPED_AT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Read shell interrupts while retaining the remaining bytes for the editor.
/// The outer editor already owns the terminal mode and screen.
#[cfg(any(unix, windows))]
pub(crate) struct BashInput {
    terminal: Terminal,
    pending: Vec<u8>,
}

/// One result of waiting for transport input.
enum NextInput {
    Raw(InputEvent),
    /// Replayed negotiation-prefix input; bypasses the Kitty state machine.
    Negotiation(InputEvent),
    Handled(InputEvent),
    Colors,
    Resize,
    Idle,
    Eof,
}

/// Result of inspecting one raw sequence for a Kitty protocol reply.
enum ProtocolFeed {
    /// Not a reply or pending prefix; deliver the sequence unchanged.
    Unchanged,
    /// Reply consumed (or a prefix buffered for a possible reply).
    Consumed,
    /// Deliver a reassembled/replayed sequence instead of the original.
    Replaced(NextInput),
}

/// Events parked while waiting for terminal colours, restored in order.
enum HeldInput {
    Raw(InputEvent),
    Negotiation(InputEvent),
    Handled(InputEvent),
}
#[cfg(any(unix, windows))]
impl BashInput {
    pub fn active() -> Result<Option<Self>, Error> {
        if HAS_LIVE_EDITOR.get() {
            return Ok(None);
        }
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
        }))
    }
    pub fn poll(&mut self, cancel: &crate::provider::Cancellation) -> Result<bool, Error> {
        // Limit each pass so a large paste never starves process output.
        for _ in 0..256 {
            self.terminal.key_bytes = Some(Vec::new());
            let key = self.terminal.poll_key()?;
            let bytes = self.terminal.key_bytes.take().unwrap();
            let Some(key) = key else { break };
            if key == Key::Eof || self.terminal.bindings.resolve(&bytes, key) == Key::Cancel {
                cancel.abort();
                return Ok(true);
            }
            self.pending.extend_from_slice(&bytes);
            if key == Key::Paste {
                // The reassembler emits a paste atomically, so the content is
                // not part of the raw key bytes read above. Rebuild the exact
                // bracketed sequence the outer editor expects.
                self.pending
                    .extend_from_slice(&self.terminal.paste_bytes()?);
                self.pending.extend_from_slice(b"\x1b[201~");
            }
        }
        Ok(false)
    }
    pub fn replay(&mut self) {
        self.terminal.replay_component_input(std::mem::take(&mut self.pending));
    }
}
#[cfg(any(unix, windows))]
impl Drop for BashInput {
    fn drop(&mut self) {
        self.replay();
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
    /// The terminal's size now, without taking the resize away from the next read.
    pub(crate) fn size_now(&self) -> (usize, usize) {
        self.current_dimensions()
            .filter(|&(w, h)| w > 0 && h > 0)
            .unwrap_or((self.width, self.height))
    }
    pub(crate) fn refresh_dimensions(&mut self) {
        if let Some((w, h)) = self.current_dimensions() {
            if w > 0 && h > 0 {
                self.width = w;
                self.height = h;
            }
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
        if !matches!(mode, Mode::InlineEditor | Mode::FullscreenEditor) {
            while keyboard().foreground && process_signal() == 0 {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        let (file, output) = if !mode.is_selector() {
            (
                File::from(io::stdin().as_fd().try_clone_to_owned()?),
                File::from(io::stdout().as_fd().try_clone_to_owned()?),
            )
        } else {
            let unavailable = |_: io::Error| {
                if mode == Mode::ConfigSelector {
                    "config requires a terminal"
                } else {
                    "--resume requires a terminal"
                }
            };
            let (stdin, stdout, stderr) = (io::stdin(), io::stdout(), io::stderr());
            let input = Self::selector_input(stdin.as_fd(), [stderr.as_fd(), stdout.as_fd()])
                .map_err(unavailable)?;
            let output = if stderr.is_terminal() {
                File::from(stderr.as_fd().try_clone_to_owned()?)
            } else {
                OpenOptions::new()
                    .write(true)
                    .open("/dev/tty")
                    .map_err(unavailable)?
            };
            (input, output)
        };
        let restore = rustix::termios::tcgetattr(&file)?;
        let mut term = Self::reader(file, output, mode, restore);
        term.enter()?;
        Ok(term)
    }
    /// Where a selector reads keys. macOS cannot poll() `/dev/tty` (the read that follows
    /// blocks, so a lone Esc or a resize goes unseen), so the terminal is taken from stdin,
    /// or else opened by the device name of one of `screens`.
    #[cfg(unix)]
    fn selector_input(
        stdin: std::os::fd::BorrowedFd,
        screens: [std::os::fd::BorrowedFd; 2],
    ) -> io::Result<File> {
        use std::os::unix::ffi::OsStrExt;
        if stdin.is_terminal() {
            return Ok(File::from(stdin.try_clone_to_owned()?));
        }
        let open = |path: &std::ffi::OsStr| OpenOptions::new().read(true).write(true).open(path);
        // ponytail: `/dev/tty` is what is left with all three streams redirected, or when the
        // device belongs to another user (after `su`). macOS cannot poll it; reading it from a
        // thread would be the way out.
        screens
            .into_iter()
            .find(|screen| screen.is_terminal())
            .and_then(|screen| rustix::termios::ttyname(screen, Vec::new()).ok())
            .and_then(|name| open(std::ffi::OsStr::from_bytes(name.to_bytes())).ok())
            .map_or_else(|| open("/dev/tty".as_ref()), Ok)
    }
    #[cfg(windows)]
    pub fn open(mode: Mode) -> Result<Self, Error> {
        if !matches!(mode, Mode::InlineEditor | Mode::FullscreenEditor) {
            while keyboard().foreground && process_signal() == 0 {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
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
    fn input_buffer() -> StdinBuffer {
        StdinBuffer::new(InputOptions {
            timeout: None,
            escape_timeout: Some(resolve_escape_timeout_ms(|name| std::env::var(name).ok())),
        })
    }
    #[cfg(windows)]
    fn console_reader(stderr: bool, mode: Mode) -> Self {
        let output = crate::windows_console::Output::new(stderr);
        let (width, height) = output
            .dimensions()
            .unwrap_or_else(crate::interactive::fallback_terminal_dimensions);
        Self {
            dialog: None,
            covered: false,
            live_reader: false,
            bindings: crate::keybindings::Bindings::load(mode),
            menu_visible: false,
            menu_action: None,
            key_bytes: None,
            editor_input: None,
            last_raw: None,
            input: CONSOLE_INPUT.clone(),
            pending_paste: None,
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
            dialog: None,
            covered: false,
            live_reader: false,
            bindings: crate::keybindings::Bindings::load(mode),
            menu_visible: false,
            menu_action: None,
            key_bytes: None,
            editor_input: None,
            last_raw: None,
            input: CONSOLE_INPUT.clone(),
            pending_paste: None,
            readiness,
            events: Vec::with_capacity(1),
            mode,
            entered: false,
            file,
            output,
            restore: Some(restore),
            height,
            width,
        }
    }
    #[cfg(all(test, windows))]
    pub(crate) fn for_suite(
        _input: std::fs::File, output: std::fs::File, width: usize, height: usize,
    ) -> Self {
        let mode = Mode::InlineEditor;
        let mut terminal = Self::console_reader(false, mode);
        terminal.bindings = crate::keybindings::Bindings::builtin(mode);
        terminal.output = crate::windows_console::Output::capture(output);
        terminal.width = width;
        terminal.height = height;
        let mut input = TerminalInput::new();
        input.eof = true; // Replayed keys are consumed before EOF; never read the live console.
        terminal.input = Arc::new(Mutex::new(input));
        terminal
    }
    #[cfg(all(test, unix))]
    pub(crate) fn for_suite(file: File, output: File, width: usize, height: usize) -> Self {
        let mut readiness = popol::Sources::new();
        readiness.register((), &file, popol::interest::READ);
        Self {
            dialog: None,
            covered: false,
            live_reader: false,
            bindings: crate::keybindings::Bindings::builtin(Mode::InlineEditor),
            menu_visible: false,
            menu_action: None,
            key_bytes: None,
            last_raw: None,
            editor_input: None,
            input: Arc::new(Mutex::new(TerminalInput::new())),
            pending_paste: None,
            readiness,
            events: Vec::with_capacity(1),
            mode: Mode::InlineEditor,
            entered: false,
            file,
            output,
            // `leave` never reads this when the terminal was not entered.
            restore: None,
            height,
            width,
        }
    }
    pub fn branch_summary() -> Result<Self, Error> {
        let mut terminal = Self::open(Mode::Selector)?;
        terminal.summary_status(Self::SUMMARIZING)?;
        Ok(terminal)
    }
    pub const SUMMARIZING: &str = "Summarizing branch…";
    /// Redraw the summary box with a new status.
    pub fn summary_status(&mut self, status: &str) -> Result<(), Error> {
        use crate::modal::{self, Layout, Modal};
        Modal {
            rows: modal::text(status, Layout::of(self).width, crate::session_picker::plain),
            hint: format!("{} cancel", self.key_label(Key::Cancel, "Esc")),
            ..Modal::new("Branch summary")
        }
        .draw(self)?;
        Ok(())
    }
    pub fn summary_cancelled(&mut self) -> Result<bool, Error> {
        Ok(matches!(
            self.poll_key()?,
            Some(Key::Cancel | Key::Interrupt | Key::Eof)
        ))
    }
    /// Whether another dialog is on top of this one.
    pub(crate) fn is_covered(&self) -> bool {
        self.dialog.is_some_and(|id| keyboard().covers(id))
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
            let original = self
                .restore
                .clone()
                .expect("an entered terminal has a saved input mode");
            #[cfg(windows)]
            let original = self.raw.as_ref().unwrap().original();
            ORIGINAL_INPUT.with_borrow_mut(|slot| *slot = Some(original));
        }
        if !matches!(self.mode, Mode::InlineEditor | Mode::FullscreenEditor) {
            self.dialog = Some(keyboard().open());
            dialog_focus(true)?;
        }
        if matches!(parent, None | Some(Mode::InlineEditor)) && self.mode != Mode::InlineEditor {
            crate::modal::forget();
            crate::terminal_image::uploads_lost();
            if !keyboard().others(self.dialog) {
                write!(self.output, "\x1b[?1049h")?;
            }
        }
        if parent == Some(Mode::FullscreenEditor)
            && crate::terminal_image::get_capabilities().images == Some(crate::terminal_image::ImageProtocol::Kitty)
        {
            // Images draw over text, so they would cover this dialog. The view below
            // places them again when it repaints.
            write!(self.output, "{}", crate::terminal_image::delete_all_kitty_placements())?;
        }
        if self.mode == Mode::FullscreenEditor {
            // The fullscreen renderer paints absolute rows that can end exactly
            // on the last column, so pending wrap would scroll the frame.
            // Upstream disables autowrap on the alternate screen for this
            // reason and re-enables it when leaving.
            write!(self.output, "\x1b[?7l{}", mouse_enable_sequence())?;
        }
        // Selectors bracket pastes too: unmarked, a pasted line break is Enter.
        write!(self.output, "\x1b[?2004h")?;
        if self.mode.is_selector() {
            write!(self.output, "\x1b[?25l")?;
        }
        if parent.is_none() {
            // The outermost terminal owns the one physical console; nested
            // dialogs reuse its negotiated state and must not query again.
            let (writes, kitty_active) = {
                let mut protocol = crate::keyboard_protocol::global().lock().unwrap();
                let writes = protocol.start();
                (writes, protocol.kitty_active())
            };
            update_keyboard_protocol(kitty_active);
            for write in writes {
                self.output.write_all(write.as_bytes())?;
            }
            self.output.flush()?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn make_fullscreen(&mut self) {
        self.mode = Mode::FullscreenEditor;
    }

    pub fn is_fullscreen(&self) -> bool {
        self.mode == Mode::FullscreenEditor
    }

    pub(crate) fn foreground<T>(&mut self, run: impl FnOnce() -> T) -> Result<T, Error> {
        let held = Foreground::begin()?;
        self.leave()?;
        #[cfg(windows)]
        let foreground_input = crate::windows_console::RawInput::foreground()?;
        let original = ORIGINAL_INPUT.with_borrow(Clone::clone);
        let (result, restored) = if let Some(_original) = original {
            // A dialog can sit on top of another raw terminal. Restore the
            // original input and screen while the foreground process owns them.
            #[cfg(unix)]
            let prepared = rustix::termios::tcgetattr(&self.file)
                .map_err(Error::from)
                .and_then(|parent| Self::restore_input(&self.file, &_original).map(|()| parent));
            #[cfg(not(unix))]
            let prepared: Result<(), Error> = Ok(());
            match prepared {
                Err(error) => (Err(error), Ok(())),
                Ok(_parent) => {
                    let alternate = MODES
                        .with_borrow(|modes| modes.iter().any(|&mode| mode != Mode::InlineEditor));
                    let result = (|| -> Result<T, Error> {
                        write!(self.output, "\x1b[?2004l")?;
                        if alternate {
                            write!(self.output, "\x1b[?1049l")?;
                        }
                        self.output.flush()?;
                        Ok(run())
                    })();
                    // Attempt every restore step even if one fails, then
                    // report the first error, so a failure never leaves the
                    // parent half-restored.
                    #[cfg(unix)]
                    let input = Self::restore_input(&self.file, &_parent);
                    #[cfg(not(unix))]
                    let input: Result<(), Error> = Ok(());
                    let screen = if alternate {
                        crate::terminal_image::uploads_lost();
                        write!(self.output, "\x1b[?1049h").map_err(Error::from)
                    } else {
                        Ok(())
                    };
                    (result, input.and(screen))
                }
            }
        } else {
            let flushed = self.output.flush();
            (Ok(run()), flushed.map_err(Error::from))
        };
        #[cfg(windows)]
        drop(foreground_input);
        drop(held);
        let entered = self.enter();
        let result = result?;
        restored?;
        entered?;
        Ok(result)
    }
    /// Run `run` with mouse reporting off, so a sign-in link or code can be selected and
    /// copied natively. Input stays raw, so `run` can still poll for Esc and Ctrl+C.
    pub(crate) fn with_text_selection<T>(&mut self, run: impl FnOnce(&mut Self) -> T) -> Result<T, Error> {
        let fullscreen = MODES.with_borrow(|modes| modes.contains(&Mode::FullscreenEditor));
        if fullscreen {
            self.output.write_all(MOUSE_DISABLE.as_bytes())?;
            self.output.flush()?;
        }
        let result = run(self);
        if fullscreen {
            self.output.write_all(mouse_enable_sequence().as_bytes())?;
            self.output.flush()?;
        }
        Ok(result)
    }
    /// Report the wheel to a full-screen view. The full-screen editor below has it on already.
    pub(crate) fn wheel(&mut self, on: bool) -> std::io::Result<()> {
        if MODES.with_borrow(|modes| modes.contains(&Mode::FullscreenEditor)) {
            return Ok(());
        }
        self.output.write_all(if on { mouse_enable_sequence() } else { MOUSE_DISABLE }.as_bytes())?;
        self.output.flush()
    }
    pub fn key(&mut self) -> Result<Key, Error> {
        loop {
            if let Some(key) = self.read_input(None)? {
                return Ok(key);
            }
        }
    }
    /// Ask the terminal for its default foreground/background and ANSI palette.
    /// The reply is consumed by the input reader, never by the editor.
    pub(crate) fn query_terminal_colors(&mut self) -> Result<(), Error> {
        crate::terminal_palette::start_query();
        self.output.write_all(crate::terminal_palette::query_bytes().as_bytes())?;
        self.output.flush()?;
        Ok(())
    }

    /// Wait for the color query to complete or time out. Keys typed in the
    /// meantime are kept for the editor rather than consumed by this wait.
    pub(crate) fn wait_for_terminal_colors(&mut self) -> Result<(), Error> {
        let Some(deadline) = crate::terminal_palette::query_deadline() else {
            return Ok(());
        };
        let mut held = Vec::new();
        loop {
            let now = Instant::now();
            if now >= deadline {
                crate::terminal_palette::timeout_query(now);
                break;
            }
            let remaining = deadline.saturating_duration_since(now);
            match self.next_input_unit(Some(remaining))? {
                NextInput::Colors => {
                    if !crate::terminal_palette::is_pending() {
                        break;
                    }
                }
                NextInput::Idle => {
                    crate::terminal_palette::timeout_query(Instant::now());
                    break;
                }
                NextInput::Eof => {
                    crate::terminal_palette::timeout_query(Instant::now());
                    break;
                }
                NextInput::Resize => {}
                NextInput::Raw(event) => held.push(HeldInput::Raw(event)),
                NextInput::Negotiation(event) => held.push(HeldInput::Negotiation(event)),
                NextInput::Handled(event) => held.push(HeldInput::Handled(event)),
            }
        }
        if !crate::terminal_palette::is_pending() {
            crate::terminal_palette::timeout_query(Instant::now());
        }
        let mut input = self.input.lock().unwrap();
        for event in held.into_iter().rev() {
            match event {
                HeldInput::Raw(event) => input.decoded.push_front(event),
                HeldInput::Negotiation(event) => input.negotiation.push_front(event),
                HeldInput::Handled(event) => input.handled.push_front(event),
            }
        }
        Ok(())
    }
    fn read_input(&mut self, deadline: Option<Instant>) -> Result<Option<Key>, Error> {
        self.menu_action = None;
        self.last_raw = None;
        loop {
            let remaining = deadline.map(|end| end.saturating_duration_since(Instant::now()));
            let event = match self.next_input_unit(remaining)? {
                NextInput::Resize => {
                    self.refresh_dimensions();
                    return Ok(Some(Key::Resize));
                }
                NextInput::Idle => return Ok(None),
                NextInput::Eof => return Ok(Some(Key::Eof)),
                NextInput::Colors => {
                    return Ok(Some(Key::Edit(EditKey::App(EditorEvent::TerminalColors))));
                }
                NextInput::Handled(event) => event,
                NextInput::Negotiation(event) | NextInput::Raw(event) => {
                    let host = INPUT_HOST
                        .lock()
                        .unwrap()
                        .upgrade()
                        .filter(|h| h.has_input_listeners());
                    if let Some(host) = host {
                        let raw = match &event {
                            InputEvent::Data(data) => std::borrow::Cow::Borrowed(data.as_str()),
                            InputEvent::Paste(data) => format!("\x1b[200~{data}\x1b[201~").into(),
                        };
                        let data = host.terminal_input(&raw)?;
                        if data.is_empty() {
                            return Ok(Some(Key::Ignore));
                        }
                        if data != raw {
                            self.input
                                .lock()
                                .unwrap()
                                .feed_priority(data.as_bytes(), Self::now_micros());
                            continue;
                        }
                    }
                    event
                }
            };
            if self.key_bytes.is_some()
                || (!self.bindings.active() && !self.menu_visible && self.editor_input.is_none())
            {
                return Ok(Some(self.decode_input_event(event)));
            }
            self.key_bytes = Some(Vec::new());
            let key = self.decode_input_event(event);
            let bytes = self.key_bytes.take().unwrap();
            let key = self.bindings.resolve(&bytes, key);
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
            return Ok(Some(key));
        }
    }
    /// Raw bytes consumed by the last [`Self::key`] result. Synthetic events
    /// (resize, EOF) return `None`.
    pub(crate) fn take_last_raw(&mut self) -> Option<Vec<u8>> {
        self.last_raw.take()
    }
    pub(crate) fn search_binding_labels(&self) -> (String, String) {
        (
            self.bindings.action_label("tui.altScreen.searchPrevious"),
            self.bindings.action_label("tui.altScreen.searchNext"),
        )
    }
    pub(crate) fn matches_binding(&self, raw: &[u8], action: &str) -> bool {
        self.bindings.matches_action(raw, action)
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
    /// The next key and the bytes it arrived as, so a dialog can hand them on.
    pub(crate) fn recorded_key(&mut self, timeout: std::time::Duration) -> Result<Option<(Key, Vec<u8>)>, Error> {
        self.key_bytes = Some(Vec::new());
        let key = self.wait_key(timeout);
        let mut raw = self.key_bytes.take().unwrap_or_default();
        let Some(mut key) = key? else { return Ok(None) };
        if key == Key::Paste {
            raw.extend(self.paste_bytes()?);
            raw.extend_from_slice(b"\x1b[201~");
        } else if !raw.is_empty() {
            key = self.bindings.resolve(&raw, key);
        }
        Ok(Some((key, raw)))
    }
    pub(crate) fn replay_component_input(&mut self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        let mut buffer = Self::input_buffer();
        let mut events = buffer.process_str(&String::from_utf8_lossy(&bytes), Self::now_micros());
        events.extend(buffer.flush_pending());
        let mut input = self.input.lock().unwrap();
        for event in events.into_iter().rev() {
            input.handled.push_front(event);
        }
    }
    pub fn poll_key(&mut self) -> Result<Option<Key>, Error> {
        self.wait_key(std::time::Duration::ZERO)
    }
    pub fn wait_key(&mut self, timeout: std::time::Duration) -> Result<Option<Key>, Error> {
        self.read_input(Some(Instant::now() + timeout))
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
                hint.push_str("↑↓ move   ");
            } else {
                hint.push_str(&format!("{up}/{down} move   "));
            }
        }
        let confirm = self.bindings.label(Key::Enter, "Enter");
        let cancel = self.bindings.label(Key::Cancel, "Esc");
        hint.push_str(&format!("{confirm} {verb}   "));
        if matches!(self.mode, Mode::ModelSelector | Mode::ThinkingSelector) {
            let save = self.bindings.label(Key::Sort, "Ctrl+S");
            hint.push_str(&format!("{save} make default   "));
        }
        hint.push_str(&format!("{cancel} cancel"));
        let mut hint = fit_hint(&hint, crate::modal::Layout::of(self).width + 1);
        if self.mode == Mode::TreeSelector {
            let fold = self.bindings.label(Key::TreeFold(true), "Ctrl+←");
            let unfold = self.bindings.label(Key::TreeFold(false), "Ctrl+→");
            let label = self.bindings.label(Key::Text('L'), "Shift+L");
            let timestamp = self.bindings.label(Key::Text('T'), "Shift+T");
            // Pi's tree help lists the filter key; the header shows which filter is on.
            let cycle = self.bindings.label(Key::TreeCycle(true), "Ctrl+O");
            hint.push_str(&format!(
                "\r\n{fold}/{unfold} branch   {label} label   {timestamp} label time   {cycle} filter"
            ));
        }
        hint
    }
    pub fn set_shortcuts(&mut self, shortcuts: &[json::JsonValue]) {
        if self.bindings.set_shortcuts(shortcuts) {
            let warnings = self.bindings.shortcut_warnings();
            if self.is_fullscreen() && !warnings.is_empty() {
                crate::editor::pin_notice(&warnings.join("\n"));
            } else {
                for warning in warnings {
                    eprintln!("{warning}");
                }
            }
        }
    }
    pub fn hotkeys_text(&self) -> String {
        self.bindings.format_hotkeys(crate::interactive::terminal_width())
    }
    pub fn reload_bindings(&mut self) {
        self.bindings = crate::keybindings::Bindings::load(self.mode);
    }
    fn now_micros() -> u64 {
        static START: LazyLock<Instant> = LazyLock::new(Instant::now);
        START.elapsed().as_micros() as u64
    }
    fn read_transport(&mut self, now_micros: u64) -> io::Result<()> {
        let mut chunk = [0; 8192];
        #[cfg(unix)]
        let count = match self.file.read(&mut chunk) {
            Ok(count) => count,
            // Some PTYs report EIO after a hangup instead of returning zero.
            // Drain readable bytes first and flush buffered input through the EOF path.
            Err(error)
                if error.raw_os_error() == Some(rustix::io::Errno::IO.raw_os_error())
                    && self.events.iter().any(|event| event.is_hangup()) =>
            {
                0
            }
            Err(error) => return Err(error),
        };
        #[cfg(windows)]
        let count = crate::windows_console::read_input(&mut chunk)?;
        self.input
            .lock()
            .unwrap()
            .accept(&chunk[..count], now_micros);
        Ok(())
    }
    /// Feed one raw sequence through the Kitty negotiation state machine.
    fn feed_keyboard_protocol(&mut self, data: &str) -> Result<ProtocolFeed, Error> {
        let (feed, kitty_active) = {
            let mut protocol = crate::keyboard_protocol::global().lock().unwrap();
            let feed = protocol.feed(data, Instant::now());
            (feed, protocol.kitty_active())
        };
        update_keyboard_protocol(kitty_active);
        if !feed.writes.is_empty() {
            for write in &feed.writes {
                self.output.write_all(write.as_bytes())?;
            }
            self.output.flush()?;
        }
        if feed.forward.is_empty() {
            return Ok(ProtocolFeed::Consumed);
        }
        let mut forward = feed.forward.into_iter();
        let first = forward.next().expect("non-empty forward list");
        let extras: Vec<String> = forward.collect();
        if !extras.is_empty() {
            let mut input = self.input.lock().unwrap();
            for sequence in extras.into_iter().rev() {
                input
                    .negotiation
                    .push_front(InputEvent::Data(sequence));
            }
        }
        if first == data {
            Ok(ProtocolFeed::Unchanged)
        } else {
            Ok(ProtocolFeed::Replaced(NextInput::Negotiation(
                InputEvent::Data(first),
            )))
        }
    }
    /// Wait for the next decoded event, the next due reassembly flush, or the
    /// caller's timeout. A timeout of `None` waits until input or EOF.
    fn next_input_unit(&mut self, timeout: Option<Duration>) -> Result<NextInput, Error> {
        let deadline = timeout.map(|timeout| Instant::now() + timeout);
        loop {
            if process_signal() != 0 {
                return Ok(NextInput::Eof);
            }
            if let Some((width, height)) = self.current_dimensions()
                && (width, height) != (self.width, self.height)
            {
                (self.width, self.height) = (width, height);
                return Ok(NextInput::Resize);
            }
            if let Some(id) = self.dialog {
                if keyboard().covers(id) {
                    self.covered = true;
                    if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                        return Ok(NextInput::Idle);
                    }
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
                if std::mem::take(&mut self.covered) {
                    return Ok(NextInput::Resize);
                }
            }
            // An expired deadline only says nothing was read in time, not that
            // nothing arrived: a busy or stopped process finds the rest of the
            // sequence still waiting. Read it before giving up on the partial.
            let now = Self::now_micros();
            let (stale, undecoded) = {
                let input = self.input.lock().unwrap();
                let stale = !input.eof && input.stdin.deadline().is_some_and(|due| due <= now);
                (stale, input.decoded.is_empty())
            };
            let reply_due = crate::keyboard_protocol::global()
                .lock()
                .unwrap()
                .deadline()
                .is_some_and(|due| due <= Instant::now());
            let waiting = (stale || reply_due) && self.wait_input(Duration::ZERO)?;
            if stale && waiting {
                let focus = self.live_reader.then(|| FOCUS_GENERATION.lock().unwrap());
                if focus.is_some() && crate::working_indicator::open_dialogs() > 0 {
                    return Ok(NextInput::Idle);
                }
                let board = keyboard();
                if !self.dialog.is_some_and(|id| board.covers(id)) {
                    self.read_transport(now)?;
                }
                continue;
            }
            // A buffered reply prefix that never completed is ordinary input.
            // Keys already decoded or waiting may be the rest of the reply.
            let timed_out = if reply_due && undecoded && !waiting {
                let mut protocol = crate::keyboard_protocol::global().lock().unwrap();
                let timed_out = protocol.flush_due(Instant::now());
                let kitty_active = protocol.kitty_active();
                drop(protocol);
                update_keyboard_protocol(kitty_active);
                timed_out
            } else {
                None
            };
            if let Some(sequence) = timed_out {
                self.input
                    .lock()
                    .unwrap()
                    .negotiation
                    .push_back(InputEvent::Data(sequence));
            }
            let (event, due, generation) = {
                let focus = self.live_reader.then(|| FOCUS_GENERATION.lock().unwrap());
                if focus.is_some() && crate::working_indicator::open_dialogs() > 0 {
                    return Ok(NextInput::Idle);
                }
                let mut input = self.input.lock().unwrap();
                let event = input.next(now);
                let due = if event.is_none() {
                    input.deadline()
                } else {
                    None
                };
                (event, due, focus.map(|generation| *generation))
            };
            if let Some(event) = event {
                let event = match event {
                    NextInput::Raw(InputEvent::Data(data)) => {
                        match self.feed_keyboard_protocol(&data)? {
                            ProtocolFeed::Unchanged => NextInput::Raw(InputEvent::Data(data)),
                            ProtocolFeed::Consumed => continue,
                            ProtocolFeed::Replaced(event) => event,
                        }
                    }
                    event => event,
                };
                if let NextInput::Raw(InputEvent::Data(data))
                | NextInput::Negotiation(InputEvent::Data(data))
                | NextInput::Handled(InputEvent::Data(data)) = &event
                    && crate::terminal_palette::consume(data)
                {
                    return Ok(NextInput::Colors);
                }
                return Ok(event);
            }
            let mut wait = Duration::from_millis(100);
            let mut expired = false;
            if let Some(deadline) = deadline {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    expired = true;
                }
                wait = wait.min(remaining);
            }
            if let Some(at) = due {
                wait = wait.min(Duration::from_micros(at.saturating_sub(Self::now_micros())));
            }
            if let Some(at) = crate::keyboard_protocol::global()
                .lock()
                .unwrap()
                .deadline()
            {
                wait = wait.min(at.saturating_duration_since(Instant::now()));
            }
            // A zero timeout is still one non-blocking read, so `poll_key` can
            // consume already-available bytes before reporting no input.
            if self.wait_input(wait)? {
                let focus = generation.map(|_| FOCUS_GENERATION.lock().unwrap());
                if focus.as_deref().copied() != generation {
                    return Ok(NextInput::Idle);
                }
                // Held while reading, so no dialog can open in between.
                let board = keyboard();
                if self.dialog.is_some_and(|id| board.covers(id)) {
                    continue;
                }
                self.read_transport(Self::now_micros())?;
            } else if expired {
                return Ok(NextInput::Idle);
            }
        }
    }
    fn record_bytes(&mut self, bytes: &[u8]) {
        if let Some(recording) = &mut self.key_bytes {
            recording.extend_from_slice(bytes);
        }
    }
    fn decode_input_event(&mut self, event: InputEvent) -> Key {
        // What the user writes, as opposed to the arrows, Enter and Esc that answer things.
        if matches!(&event, InputEvent::Paste(_))
            || matches!(&event, InputEvent::Data(data) if !data.starts_with(['\x1b', '\r', '\n']))
        {
            *TYPED_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        }
        match event {
            InputEvent::Paste(content) => {
                self.record_bytes(b"\x1b[200~");
                self.last_raw = Some(b"\x1b[200~".to_vec());
                self.pending_paste = Some(content.into_bytes());
                Key::Paste
            }
            InputEvent::Data(data) => {
                let bytes = data.as_bytes();
                self.record_bytes(bytes);
                self.last_raw = Some(bytes.to_vec());
                let Some(&first) = bytes.first() else {
                    return Key::Ignore;
                };
                if first == 3 || first == 27 && decode_escape_sequence(bytes, Mode::InlineEditor) == Key::Interrupt {
                    crate::modal::ctrl_c_pressed();
                }
                if first == 27 {
                    return decode_escape_sequence(bytes, self.mode);
                }
                if first == 8 && is_windows_terminal_session() {
                    return if self.mode == Mode::SessionSelector {
                        Key::DeleteSessionIfQueryEmpty
                    } else {
                        Key::Ignore
                    };
                }
                if first < 32 || first == 127 {
                    return control_key(first, self.mode);
                }
                data.chars().next().map(Key::Text).unwrap_or(Key::Ignore)
            }
        }
    }
    pub(crate) fn paste_bytes(&mut self) -> Result<Vec<u8>, Error> {
        self.pending_paste
            .take()
            .ok_or_else(|| "Missing bracketed paste content".into())
    }
    pub fn paste(&mut self) -> Result<String, Error> {
        Ok(Self::normalize_paste(&self.paste_bytes()?))
    }
    /// A paste for a one-line search field. Pi's `Input` drops the line breaks.
    pub(crate) fn paste_line(&mut self) -> Result<String, Error> {
        let mut text = self.paste()?;
        text.retain(|c| c != '\n');
        Ok(text)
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
            .filter(|c| *c == '\n' || *c >= ' ')
            .collect()
    }
}

/// Decode the byte after ESC when it is not a CSI/SS3/OSC/DCS/APC introducer.
fn decode_meta_key(byte: u8, mode: Mode) -> Key {
    if crate::keyboard_protocol::is_kitty_protocol_active() {
        // With Kitty active these byte forms are not the terminal's legacy
        // Alt encoding; pinned `parseKey` only recognises the unambiguous
        // Shift+Enter / Alt+Backspace mappings and the Ctrl+Alt symbols.
        return match byte {
            29 => Key::Edit(EditKey::JumpBackward),
            8 | 127 => Key::WordErase,
            13 => Key::Edit(EditKey::Newline),
            _ => Key::Ignore,
        };
    }
    match byte {
        29 => Key::Edit(EditKey::JumpBackward),
        b'b' | b'B' => Key::Edit(EditKey::WordLeft),
        b'f' | b'F' => Key::Edit(EditKey::WordRight),
        b'd' => Key::Edit(EditKey::KillWordForward),
        b'y' => Key::Edit(EditKey::YankPop),
        b'x' | b'X' if matches!(mode, Mode::InlineEditor | Mode::FullscreenEditor) => {
            Key::Edit(EditKey::DocClose)
        }
        b'v'
            if matches!(mode, Mode::InlineEditor | Mode::FullscreenEditor)
                && crate::keybindings::use_windows_keybindings() =>
        {
            Key::Edit(EditKey::App(EditorEvent::PasteImage))
        }
        8 | 127 => Key::WordErase,
        13 if matches!(mode, Mode::InlineEditor | Mode::FullscreenEditor) => {
            Key::Edit(EditKey::FollowUp)
        }
        10 | 13 => Key::Edit(EditKey::Newline),
        _ => Key::Ignore,
    }
}

/// Normalize Kitty keyboard protocol CSI functional sequences such as
/// `1;1:1A` (Up press), `1;1:2B` (Down repeat), `1;129:1B` (NumLock+Down),
/// `1;3:1D` (Alt+Left), or `5;1:1~` (PageUp) into their standard CSI forms
/// (`A`, `B`, `1;3D`, `5~`). Release events (`:3`) are left untouched so the
/// caller maps them to `Key::Release`.
pub(crate) fn normalize_kitty_csi(sequence: &[u8]) -> Option<Vec<u8>> {
    let (&final_byte, body) = sequence.split_last()?;
    if !matches!(final_byte, b'A' | b'B' | b'C' | b'D' | b'H' | b'F' | b'~') {
        return None;
    }
    let body = std::str::from_utf8(body).ok()?;
    let (num, rest) = body.split_once(';')?;
    if rest.contains(';') {
        return None;
    }
    let (mods_str, event_str) = rest.split_once(':').unwrap_or((rest, "1"));
    if !matches!(event_str, "1" | "2") {
        return None;
    }
    let mods = if mods_str.is_empty() {
        0
    } else {
        mods_str.parse::<u32>().ok()?.checked_sub(1)?
    };
    let effective_mods = (mods & !(64 | 128)) + 1;
    if effective_mods == 1 {
        if final_byte == b'~' {
            (!num.is_empty()).then(|| format!("{num}~").into_bytes())
        } else if num.is_empty() || num == "1" {
            Some(vec![final_byte])
        } else {
            None
        }
    } else {
        let mut out = format!("{num};{effective_mods}").into_bytes();
        out.push(final_byte);
        Some(out)
    }
}

/// Decode a sequence that begins with ESC, using the same table as the live
/// reader. `bytes` is the complete (or timed-out partial) sequence.
pub(crate) fn decode_escape_sequence(bytes: &[u8], mode: Mode) -> Key {
    let Some(&kind) = bytes.get(1) else {
        return Key::Cancel;
    };
    if !matches!(kind, b'[' | b'O' | b']' | b'P' | b'_') {
        return decode_meta_key(kind, mode);
    }
    if matches!(kind, b']' | b'P' | b'_') {
        return Key::Ignore;
    }
    let csi = kind == b'[';
    // Fullscreen owns mouse input for wheel scrolling and text selection; the
    // regular renderer leaves it to the terminal emulator, like upstream.
    if csi && matches!(mode, Mode::FullscreenEditor | Mode::TreeSelector) {
        if let Some(mouse) = decode_mouse(bytes) {
            return Key::Mouse(mouse);
        }
    }
    let mut sequence = bytes.get(2..).unwrap_or_default();
    // `scan_escape` consumes the three payload bytes of old-style mouse
    // (`ESC [ M` + 3 bytes); the decoder's `M` arm only needs the marker.
    if csi && sequence.first() == Some(&b'M') {
        sequence = &sequence[..1];
    }
    // `\x1b[[A`..`\x1b[[E` are f1..f5 and `\x1b[[5~`/`\x1b[[6~` are the
    // rxvt page keys; strip the second bracket and reuse the regular
    // encodings so the trailing bytes are consumed.
    if csi && sequence.first() == Some(&b'[') {
        sequence = match &sequence[1..] {
            b"A" => b"11~",
            b"B" => b"12~",
            b"C" => b"13~",
            b"D" => b"14~",
            b"E" => b"15~",
            rest => rest,
        };
    }
    let normalized_csi = if csi {
        normalize_kitty_csi(sequence)
    } else {
        None
    };
    let sequence = match (csi, normalized_csi.as_deref(), sequence) {
        (false, _, b"d") => b"1;5D",
        (false, _, b"c") => b"1;5C",
        (true, Some(norm), _) => norm,
        (_, _, sequence) => sequence,
    };
    match sequence {
        [
            ..,
            b':',
            b'3',
            b'u' | b'~' | b'A' | b'B' | b'C' | b'D' | b'H' | b'F',
        ] if csi => Key::Release,
        b"M" if csi => Key::Ignore,
        b"M" => Key::Enter,
        b"Z" if !mode.is_selector() || mode == Mode::ModelSelector => Key::Edit(EditKey::App(EditorEvent::CycleThinking)),
        b"1;3A" if mode == Mode::ScopedModels => Key::ModelReorder(true),
        b"1;3B" if mode == Mode::ScopedModels => Key::ModelReorder(false),
        b"1;3A" if matches!(mode, Mode::InlineEditor | Mode::FullscreenEditor) => {
            Key::Edit(EditKey::App(EditorEvent::Dequeue))
        }
        b"1;2A" | b"a" if matches!(mode, Mode::InlineEditor | Mode::FullscreenEditor) => {
            Key::Edit(EditKey::DocScrollUp)
        }
        b"1;2B" | b"b" if matches!(mode, Mode::InlineEditor | Mode::FullscreenEditor) => {
            Key::Edit(EditKey::DocScrollDown)
        }
        b"A" => Key::Up,
        b"B" => Key::Down,
        b"C" => Key::Right,
        b"D" => Key::Left,
        b"1;3D" | b"1;5D" if mode == Mode::TreeSelector => Key::TreeFold(true),
        b"1;3C" | b"1;5C" if mode == Mode::TreeSelector => Key::TreeFold(false),
        b"1;3D" | b"1;5D" => Key::Edit(EditKey::WordLeft),
        b"1;3C" | b"1;5C" => Key::Edit(EditKey::WordRight),
        b"H" | b"7~" | b"1~" | b"1;5H" | b"7^" => Key::Home,
        b"F" | b"8~" | b"4~" | b"1;5F" | b"8^" => Key::End,
        b"3~" | b"3;2~" => Key::Edit(EditKey::DeleteForward),
        b"3;3~" => Key::Edit(EditKey::KillWordForward),
        b"13;2~" | b"13;2u" | b"27;2;13~" | b"106;5u" => Key::Edit(EditKey::Newline),
        b"5~" | b"5;5~" | b"5^" => Key::PageUp,
        b"6~" | b"6;5~" | b"6^" => Key::PageDown,
        _ => encoded_key(sequence, mode).unwrap_or(Key::Ignore),
    }
}
/// Decode an SGR (`ESC [ < b ; x ; y M|m`) or legacy (`ESC [ M` + 3 bytes)
/// mouse report. Coordinates become zero-based like upstream `SgrMouseEvent`.
fn decode_mouse(bytes: &[u8]) -> Option<Mouse> {
    let payload = bytes.get(2..)?;
    if payload.first() == Some(&b'<') {
        let inner = payload.get(1..)?;
        let release = match inner.last()? {
            b'm' => true,
            b'M' => false,
            _ => return None,
        };
        let mut parts = inner[..inner.len() - 1].split(|byte| *byte == b';');
        let number = |part: &[u8]| -> Option<usize> {
            (!part.is_empty())
                .then(|| std::str::from_utf8(part).ok()?.parse().ok())
                .flatten()
        };
        let button = number(parts.next()?)?;
        let x = number(parts.next()?)?;
        let y = number(parts.next()?)?;
        if parts.next().is_some() || button > u8::MAX as usize {
            return None;
        }
        return Some(Mouse {
            x: x.saturating_sub(1),
            y: y.saturating_sub(1),
            button: button as u8,
            release,
        });
    }
    // Legacy X10 report: three payload bytes biased by 32, releases use
    // button 3. Wheel events keep bits 0-1 as a direction.
    let [b'M', button, x, y, ..] = payload else {
        return None;
    };
    let button = button.checked_sub(32)?;
    Some(Mouse {
        x: usize::from(x.checked_sub(33)?),
        y: usize::from(y.checked_sub(33)?),
        button,
        release: button & 64 == 0 && button & 3 == 3,
    })
}

/// Mouse reporting only runs in the alternate screen, where Pi owns selection
/// and scrolling. tmux, zellij and screen translate button-motion reports
/// poorly, so they get button-only motion like upstream.
fn mouse_enable_sequence() -> &'static str {
    let tmux = std::env::var_os("TMUX").is_some_and(|value| !value.is_empty());
    let multiplexer = tmux
        || ["ZELLIJ", "STY"]
            .into_iter()
            .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
        || std::env::var("TERM")
            .is_ok_and(|term| term.starts_with("tmux") || term.starts_with("screen"));
    if multiplexer {
        "\x1b[?1000h\x1b[?1002h\x1b[?1006h"
    } else {
        "\x1b[?1003h\x1b[?1006h"
    }
}

/// Disable every mouse mode in the reverse order it was enabled, so a terminal
/// left in a partial state by an earlier run still ends up clean.
const MOUSE_DISABLE: &str = "\x1b[?1006l\x1b[?1003l\x1b[?1002l\x1b[?1000l";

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
        18 if !mode.is_selector() && mode != Mode::DialogInput => {
            Key::Edit(EditKey::App(EditorEvent::SessionCommand("/panel")))
        }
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
        22 if matches!(mode, Mode::InlineEditor | Mode::FullscreenEditor)
            && !crate::keybindings::use_windows_keybindings() =>
        {
            Key::Edit(EditKey::App(EditorEvent::PasteImage))
        }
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
    pub(crate) code: u32,
    pub(crate) shifted: Option<u32>,
    pub(crate) base: Option<u32>,
    pub(crate) modifiers: u32,
}

impl KittyKey {
    pub(crate) fn parse(sequence: &[u8]) -> Option<Self> {
        let value = std::str::from_utf8(sequence).ok()?.strip_suffix('u')?;
        let (keys, flags) = value.split_once(';').unwrap_or((value, "1"));
        let (flags, event) = flags.split_once(':').unwrap_or((flags, "1"));
        if !matches!(event, "1" | "2" | "3") {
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

    pub(crate) fn parse_modify_other_keys(sequence: &[u8]) -> Option<Self> {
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

    fn text_code(&self) -> u32 {
        if self.modifiers == 1 {
            self.shifted.unwrap_or_else(|| {
                if (97..=122).contains(&self.code) {
                    self.code - 32
                } else {
                    self.code
                }
            })
        } else {
            self.code
        }
    }

    fn printable(&self, kitty: bool) -> Option<char> {
        if self.modifiers > 1 {
            return None;
        }
        let code = self.text_code();
        if kitty {
            match code {
                57399..=57408 => return Some(char::from(b'0' + (code - 57399) as u8)),
                57409..=57413 => return Some(char::from(b"./*-+"[(code - 57409) as usize])),
                57415 => return Some('='),
                57416 => return Some(','),
                57417..=57426 => return None,
                _ => {}
            }
        }
        char::from_u32(code).filter(|_| code >= 32)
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

#[cfg(test)]
pub(crate) fn decode_printable_key(sequence: &[u8]) -> Option<String> {
    let sequence = sequence.strip_prefix(b"\x1b[")?;
    KittyKey::parse_shortcut(sequence)?
        .printable(sequence.ends_with(b"u"))
        .map(String::from)
}

fn encoded_key(sequence: &[u8], mode: Mode) -> Option<Key> {
    let key = KittyKey::parse_shortcut(sequence)?;
    let kitty = sequence.ends_with(b"u");
    let modifiers = key.modifiers;
    let code = if kitty && modifiers > 1 {
        key.shortcut_code()
    } else {
        key.code
    };
    if mode == Mode::FullscreenEditor && modifiers == 5 && matches!(code, 70 | 102) {
        return Some(Key::Edit(EditKey::Search));
    }
    if matches!(mode, Mode::InlineEditor | Mode::FullscreenEditor)
        && modifiers == 5
        && matches!(code, 68 | 100)
    {
        return Some(Key::Edit(EditKey::App(EditorEvent::Debug)));
    }
    if (!mode.is_selector() || mode == Mode::ModelSelector) && modifiers == 1 && code == 9 {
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
            (2, 88 | 120) if matches!(mode, Mode::InlineEditor | Mode::FullscreenEditor) => {
                Key::Edit(EditKey::DocClose)
            }
            (2, 13 | 57414) if matches!(mode, Mode::InlineEditor | Mode::FullscreenEditor) => {
                Key::Edit(EditKey::FollowUp)
            }
            (2, 13 | 57414) => Key::Edit(EditKey::Newline),
            (2, 57352 | 57419) if matches!(mode, Mode::InlineEditor | Mode::FullscreenEditor) => {
                Key::Edit(EditKey::App(EditorEvent::Dequeue))
            }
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
    Some(match key.text_code() {
        13 | 57414 if modifiers == 1 => Key::Edit(EditKey::Newline),
        13 | 57414 => Key::Enter,
        27 => Key::Cancel,
        9 => Key::Scope,
        127 => Key::Erase,
        57399..=57413 | 57415 | 57416 => Key::Text(key.printable(kitty)?),
        57350 | 57417 => Key::Left,
        57351 | 57418 => Key::Right,
        57352 | 57419 if modifiers == 1 && matches!(mode, Mode::InlineEditor | Mode::FullscreenEditor) => {
            Key::Edit(EditKey::DocScrollUp)
        }
        57353 | 57420 if modifiers == 1 && matches!(mode, Mode::InlineEditor | Mode::FullscreenEditor) => {
            Key::Edit(EditKey::DocScrollDown)
        }
        57352 | 57419 => Key::Up,
        57353 | 57420 => Key::Down,
        57354 | 57421 => Key::PageUp,
        57355 | 57422 => Key::PageDown,
        57356 | 57423 => Key::Home,
        57357 | 57424 => Key::End,
        57349 | 57426 => Key::Edit(EditKey::DeleteForward),
        57344..=63743 => return None,
        _ => Key::Text(key.printable(kitty).filter(|c| !c.is_control())?),
    })
}

impl Terminal {
    pub fn leave(&mut self) -> Result<(), Error> {
        if self.entered {
            self.entered = false;
            if let Some(id) = self.dialog.take() {
                keyboard().close(id);
            }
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
                (Some(Mode::InlineEditor), mode) if mode != Mode::InlineEditor && keyboard().others(None) => {
                    crate::modal::forget();
                    "\x1b[H\x1b[J\x1b[?2004h"
                }
                (Some(Mode::InlineEditor), mode) if mode != Mode::InlineEditor => {
                    "\x1b[?1049l\x1b[?2004h"
                }
                (Some(Mode::FullscreenEditor), _) => {
                    crate::modal::closed();
                    "\x1b[?2004h"
                }
                (Some(Mode::TreeSelector), _) => {
                    crate::modal::forget();
                    "\x1b[H\x1b[J\x1b[?2004h"
                }
                _ => "\x1b[?2004h",
            };
            if self.mode == Mode::FullscreenEditor {
                // A failed write must not skip restoring the input modes below.
                let _ = write!(self.output, "{MOUSE_DISABLE}\x1b[?7h");
            } else if self.mode == Mode::TreeSelector {
                // `wheel` may still be on when a panic unwinds through a list.
                let _ = self.wheel(false);
            }
            if parent.is_none() {
                let _ = write!(self.output, "\x1b[0m");
                // Kitty keeps a flag stack per screen: pop before leaving the
                // alternate screen, where `enter` pushed.
                let (writes, kitty_active) = {
                    let mut protocol = crate::keyboard_protocol::global().lock().unwrap();
                    let writes = protocol.stop();
                    (writes, protocol.kitty_active())
                };
                update_keyboard_protocol(kitty_active);
                for write in writes {
                    let _ = self.output.write_all(write.as_bytes());
                }
            }
            let _ = write!(self.output, "\x1b[?25h{end}");
            if parent.is_none() {
                let _ = self.output.flush();
            }
            #[cfg(windows)]
            {
                self.raw.take();
                let _ = self.output.flush();
            }
            #[cfg(unix)]
            if let Some(restore) = &self.restore {
                Self::restore_input(&self.file, restore)?;
            }
            if !matches!(self.mode, Mode::InlineEditor | Mode::FullscreenEditor) {
                dialog_focus(false)?;
            }
        }
        Ok(())
    }
}
impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.leave();
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum EditorEvent {
    Debug,
    CacheWarmed,
    IdleCompaction,
    /// A new program is installed or a newer release exists (auto-update).
    UpdateReady,
    Shortcut(usize),
    CopyMessage,
    CopyCode(bool),
    LoadTranscript,
    RefreshTranscript,
    RefreshHeader,
    ToggleThinking,
    ExpandTools,
    SessionCommand(&'static str),
    DoubleEscape,
    SelectModel,
    CycleThinking,
    #[allow(dead_code)]
    Redraw,
    CycleModel(crate::model_scope::Direction),
    /// Alt+Up: move queued messages back into the prompt.
    Dequeue,
    /// Escape while a turn is streaming: abort it, restoring the queue.
    AbortTurn,
    PasteImage,
    RoomActivity,
    DreamActivity,
    TerminalColors,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum EditKey {
    RefreshWidgets,
    Scroll(crate::editor_viewport::Scroll),
    Search,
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
    /// Shift+Up / Shift+Down: scroll the live shared document panel.
    DocScrollUp,
    DocScrollDown,
    /// Alt+X: close the live shared document panel.
    DocClose,
    /// A rebuilt executable is ready (development hot-reload).
    AutoReload,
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
    Mouse(Mouse),
    Ignore,
}

/// A mouse report from the fullscreen renderer's SGR (or legacy) protocol.
/// Columns and rows are zero-based, like upstream `SgrMouseEvent`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Mouse {
    pub x: usize,
    pub y: usize,
    /// Raw button code: bits 0-1 button, 3 Alt, 5 motion, 6 wheel.
    pub button: u8,
    pub release: bool,
}

impl Mouse {
    /// Wheel direction: negative scrolls up, positive scrolls down.
    pub fn wheel(self) -> Option<i8> {
        if self.release || self.button & 64 == 0 {
            return None;
        }
        match self.button & 3 {
            0 => Some(-1),
            1 => Some(1),
            _ => None,
        }
    }

    /// Alt (SGR modifier bit 8) multiplies wheel scrolling, like upstream.
    pub fn alt(self) -> bool {
        self.button & 8 != 0
    }

    /// A left-button press, the only button that starts a selection.
    pub fn left_press(self) -> bool {
        !self.release && self.button & (64 | 32 | 3) == 0
    }

    /// A motion report while a button is held (SGR motion bit 32).
    pub fn drag(self) -> bool {
        !self.release && self.button & 32 != 0
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_dialog_reads_keys() {
        let mut board = Keyboard { dialogs: Vec::new(), last_id: 0, foreground: false };
        let approval = board.open();
        assert!(!board.covers(approval));
        let question = board.open();
        assert!(board.covers(approval) && !board.covers(question));
        board.close(question);
        assert!(!board.covers(approval));
        board.foreground = true;
        assert!(board.covers(approval), "an external editor has the keyboard");
    }

    #[test]
    fn a_failed_terminal_write_still_restores_the_input_modes() {
        let (mut term, _master) = pty_terminal_output(Mode::FullscreenEditor, "/dev/null");
        term.output = File::open("/dev/null").expect("read-only output");
        let _ = term.leave();
        let modes = rustix::termios::tcgetattr(&term.file).expect("modes");
        assert!(modes.local_modes.contains(rustix::termios::LocalModes::ICANON));
    }

    #[test]
    fn a_stalled_extension_host_does_not_hold_the_input_host_lock() {
        let dir = std::env::temp_dir().join(format!("typo-input-host-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let busy = dir.join("busy");
        let _ = std::fs::remove_file(&busy);
        let extension = dir.join("ext.js");
        std::fs::write(
            &extension,
            format!(
                "import fs from \"node:fs\";\n\
                 export default function () {{\n\
                 setTimeout(() => {{ fs.writeFileSync({busy:?}, \"\"); const end = Date.now() + 3000; while (Date.now() < end); }}, 100);\n}}\n"
            ),
        )
        .unwrap();
        let args = typo::Args {
            extension: vec![extension.to_str().unwrap().to_owned()],
            no_extensions: true,
            project_trust_override: Some(true),
            ..Default::default()
        };
        let resources = crate::resources::Resources::for_session(&dir, &args).unwrap();
        let (host, _) = crate::extensions::Extensions::initialize(
            &resources,
            &args,
            std::iter::empty(),
            &[],
        )
        .unwrap();
        let host = host.expect("extension host");
        set_input_host(Some(host.clone()));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !busy.exists() {
            assert!(std::time::Instant::now() < deadline, "the extension never got busy");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        // Larger than the pipe, so the write blocks until the host reads again.
        let writer = std::thread::spawn(|| {
            publish_working_frame(true, "", &"x".repeat(4 << 20), false);
        });
        std::thread::sleep(std::time::Duration::from_millis(500));
        let blocked = !writer.is_finished();
        let free = INPUT_HOST.try_lock().is_ok();
        writer.join().unwrap();
        set_input_host(None);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(blocked, "the frame write did not block");
        assert!(free, "INPUT_HOST is held during the write");
    }
    use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
    use rustix::termios::{Winsize, tcsetwinsize};

    /// Build a terminal reader over a real PTY slave, the same constructor used
    /// for interactive stdin. The master end stands in for the terminal
    /// emulator, so every case exercises transport -> UTF-8 decode ->
    /// `StdinBuffer` -> key decoding instead of calling the buffer directly.
    fn pty_terminal() -> (Terminal, File) {
        pty_terminal_output(Mode::InlineEditor, "/dev/null")
    }

    fn pty_terminal_output(mode: Mode, output: &str) -> (Terminal, File) {
        // A child started by a parallel test must not keep the PTY master open.
        // Darwin supports O_CLOEXEC here but rustix does not name that bit on Darwin.
        let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY;
        let cloexec = OpenptFlags::from_bits_retain(rustix::fs::OFlags::CLOEXEC.bits() as _);
        let master = openpt(flags | cloexec)
            .or_else(|error| {
                if error != rustix::io::Errno::INVAL {
                    return Err(error);
                }
                let fd = openpt(flags)?;
                rustix::io::fcntl_setfd(&fd, rustix::io::FdFlags::CLOEXEC)?;
                Ok(fd)
            })
            .expect("open pty");
        assert!(
            rustix::io::fcntl_getfd(&master)
                .unwrap()
                .contains(rustix::io::FdFlags::CLOEXEC)
        );
        grantpt(&master).expect("grant pty");
        unlockpt(&master).expect("unlock pty");
        let name = ptsname(&master, Vec::new()).expect("pty name");
        let slave = OpenOptions::new()
            .read(true)
            .write(true)
            .open(name.to_str().expect("utf-8 pty name"))
            .expect("open pty slave");
        tcsetwinsize(
            &slave,
            Winsize {
                ws_row: 24,
                ws_col: 80,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )
        .expect("pty size");
        let restore = rustix::termios::tcgetattr(&slave).expect("slave termios");
        let output = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(output)
            .expect("terminal output");
        let mut term = Terminal::reader(slave, output, mode, restore);
        term.enter().expect("raw mode");
        // These PTYs model a local terminal even when the test runner itself
        // is on SSH, where Pi gives an ambiguous Escape 100 ms to complete.
        term.input = Arc::new(Mutex::new(TerminalInput {
            stdin: StdinBuffer::new(InputOptions::default()),
            priority_stdin: StdinBuffer::new(InputOptions::default()),
            ..TerminalInput::new()
        }));
        (term, File::from(master))
    }

    #[test]
    fn selector_keys_can_be_polled_when_a_stream_is_redirected() {
        let (term, _master) = pty_terminal();
        let null = File::open("/dev/null").expect("open /dev/null");
        let tty = term.file.as_fd();
        let name = rustix::termios::ttyname(tty, Vec::new()).expect("tty name");
        // `typo 2>file`, then `echo text | typo`.
        for (stdin, stderr) in [(tty, null.as_fd()), (null.as_fd(), tty)] {
            let input = Terminal::selector_input(stdin, [stderr, null.as_fd()]).expect("input");
            assert_eq!(rustix::termios::ttyname(&input, Vec::new()).expect("name"), name);
            let mut sources = popol::Sources::new();
            sources.register((), &input, popol::interest::READ);
            let mut events = Vec::<popol::Event<()>>::new();
            let idle = sources.wait_timeout(&mut events, Duration::from_millis(20));
            assert_eq!(idle.expect_err("nothing was typed").kind(), io::ErrorKind::TimedOut);
        }
    }

    fn send(master: &mut File, bytes: &[u8]) {
        master.write_all(bytes).expect("write pty");
        master.flush().expect("flush pty");
    }

    fn next_key(term: &mut Terminal, timeout: Duration) -> (Option<Key>, Vec<u8>) {
        term.key_bytes = Some(Vec::new());
        let key = term.wait_key(timeout).expect("wait key");
        (key, term.key_bytes.take().expect("key bytes"))
    }

    fn decode(bytes: &[u8], mode: Mode) -> Key {
        decode_escape_sequence(bytes, mode)
    }

    #[test]
    fn ctrl_shift_f_is_search_in_fullscreen() {
        assert!(matches!(
            decode(b"\x1b[102;6u", Mode::FullscreenEditor),
            Key::Edit(EditKey::Search)
        ));
        assert!(matches!(
            decode(b"\x1b[70;6u", Mode::FullscreenEditor),
            Key::Edit(EditKey::Search)
        ));
    }

    fn mouse_report(bytes: &[u8]) -> Mouse {
        let Key::Mouse(mouse) = decode(bytes, Mode::FullscreenEditor) else {
            panic!("{bytes:?} decodes as a mouse report");
        };
        mouse
    }

    fn pty_output(mode: Mode) -> String {
        let directory = std::env::temp_dir().join(format!(
            "pi-mouse-output-{}",
            crate::session::uuid().unwrap()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("output");
        let (mut term, _master) = pty_terminal_output(mode, path.to_str().unwrap());
        term.leave().expect("leave");
        drop(term);
        let written = std::fs::read(&path).unwrap();
        std::fs::remove_dir_all(&directory).ok();
        String::from_utf8_lossy(&written).into_owned()
    }

    #[test]
    fn sgr_mouse_reports_decode_only_in_the_fullscreen_editor() {
        let wheel_up = mouse_report(b"\x1b[<64;10;5M");
        assert_eq!((wheel_up.x, wheel_up.y), (9, 4));
        assert_eq!(wheel_up.wheel(), Some(-1));
        assert!(!wheel_up.alt() && !wheel_up.left_press() && !wheel_up.drag());

        let alt_wheel = mouse_report(b"\x1b[<72;1;1M");
        assert_eq!(alt_wheel.wheel(), Some(-1));
        assert!(alt_wheel.alt());
        assert_eq!(mouse_report(b"\x1b[<65;1;1M").wheel(), Some(1));

        let press = mouse_report(b"\x1b[<0;3;4M");
        assert!(press.left_press() && !press.drag() && !press.release);
        assert_eq!(press.wheel(), None);

        let drag = mouse_report(b"\x1b[<32;7;4M");
        assert!(drag.drag() && !drag.left_press());
        assert_eq!((drag.x, drag.y), (6, 3));

        assert!(mouse_report(b"\x1b[<0;3;4m").release);

        // X10 reports bias their payload by 32.
        let legacy = mouse_report(b"\x1b[M\x60\x2a\x25");
        assert_eq!(legacy.wheel(), Some(-1));
        assert_eq!((legacy.x, legacy.y), (9, 4));
        assert!(mouse_report(b"\x1b[M\x23\x21\x21").release);

        // The regular renderer keeps delegating mouse input to the terminal,
        // and a bare `ESC [ M` stays Enter.
        assert!(matches!(
            decode(b"\x1b[<64;10;5M", Mode::InlineEditor),
            Key::Ignore
        ));
        assert!(matches!(
            decode(b"\x1b[<64;10;5M", Mode::Selector),
            Key::Ignore
        ));
        assert!(matches!(
            decode(b"\x1b[M", Mode::FullscreenEditor),
            Key::Ignore
        ));
        // `ESC [ M` truncated to three bytes is still an unknown CSI, which the
        // regular renderer ignores as before.
        assert!(matches!(decode(b"\x1b[M", Mode::InlineEditor), Key::Ignore));
    }

    #[test]
    fn fullscreen_editor_enables_mouse_reporting_and_disables_it_before_leaving() {
        let written = pty_output(Mode::FullscreenEditor);
        assert!(written.contains("\x1b[?1049h"), "{written:?}");
        assert!(written.contains("\x1b[?1006h"), "{written:?}");
        // tmux, zellij and screen get button-motion reports only.
        assert!(
            written.contains("\x1b[?1003h") || written.contains("\x1b[?1000h"),
            "{written:?}"
        );
        let disable = written.find("\x1b[?1006l").expect("mouse disabled");
        let leave = written.find("\x1b[?1049l").expect("alternate screen left");
        assert!(disable < leave, "{written:?}");
        assert!(written.contains("\x1b[?1000l"), "{written:?}");
    }

    #[test]
    fn text_selection_over_fullscreen_turns_mouse_reporting_off_and_back_on() {
        let directory = std::env::temp_dir().join(format!(
            "pi-text-selection-mouse-{}",
            crate::session::uuid().unwrap()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let editor_path = directory.join("editor");
        let dialog_path = directory.join("dialog");
        let (_editor, _editor_master) =
            pty_terminal_output(Mode::FullscreenEditor, editor_path.to_str().unwrap());
        let (mut dialog, _dialog_master) =
            pty_terminal_output(Mode::DialogInput, dialog_path.to_str().unwrap());
        let during = dialog
            .with_text_selection(|_| std::fs::read(&dialog_path).unwrap().len())
            .expect("text selection");
        let written = std::fs::read(&dialog_path).unwrap();
        drop(dialog);
        std::fs::remove_dir_all(&directory).ok();
        let (before, after) = written.split_at(during);
        let (before, after) = (
            String::from_utf8_lossy(before),
            String::from_utf8_lossy(after),
        );
        assert!(before.contains(MOUSE_DISABLE), "{before:?}");
        // The dialog stays where it is instead of leaving the interface.
        assert!(!before.contains("\x1b[?1049l"), "{before:?}");
        assert!(after.contains(mouse_enable_sequence()), "{after:?}");
    }

    #[test]
    fn inline_editor_never_touches_mouse_reporting() {
        let written = pty_output(Mode::InlineEditor);
        assert!(!written.contains("\x1b[?100"), "{written:?}");
    }

    #[test]
    fn lone_escape_times_out_before_a_later_printable() {
        let (mut term, mut master) = pty_terminal();
        send(&mut master, b"\x1b");
        let (key, bytes) = next_key(&mut term, Duration::from_millis(80));
        assert!(key == Some(Key::Cancel));
        assert_eq!(bytes, b"\x1b");
        // More than the default 10ms escape timeout but less than the old
        // unconditional 100ms wait: this must be ordinary text, not Alt+x.
        send(&mut master, b"x");
        let (key, bytes) = next_key(&mut term, Duration::from_millis(80));
        assert!(key == Some(Key::Text('x')));
        assert_eq!(bytes, b"x");
    }

    #[test]
    fn poll_key_reads_available_bytes_without_a_timeout_wait() {
        let (mut term, mut master) = pty_terminal();
        send(&mut master, b"x");
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            term.key_bytes = Some(Vec::new());
            let key = term.poll_key().expect("poll key");
            let bytes = term.key_bytes.take().expect("key bytes");
            if let Some(key) = key {
                assert!(key == Key::Text('x'));
                assert_eq!(bytes, b"x");
                break;
            }
            assert!(std::time::Instant::now() < deadline, "poll never saw input");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn coalesced_escape_and_printable_is_alt_not_separate_keys() {
        let (mut term, mut master) = pty_terminal();
        send(&mut master, b"\x1bx");
        let (key, bytes) = next_key(&mut term, Duration::from_millis(80));
        // Alt+X closes the shared document panel.
        assert!(key == Some(Key::Edit(EditKey::DocClose)));
        assert_eq!(bytes, b"\x1bx");
    }

    #[test]
    fn coalesced_escape_and_kitty_release_starts_with_escape() {
        let (mut term, mut master) = pty_terminal();
        send(&mut master, b"\x1b\x1b[27;1:3u");
        let (key, bytes) = next_key(&mut term, Duration::from_millis(80));
        assert!(key == Some(Key::Cancel));
        assert_eq!(bytes, b"\x1b");
        let (key, bytes) = next_key(&mut term, Duration::from_millis(80));
        assert!(key == Some(Key::Release));
        assert_eq!(bytes, b"\x1b[27;1:3u");
    }

    #[test]
    fn kitty_printable_suppresses_the_duplicate_raw_character() {
        let (mut term, mut master) = pty_terminal();
        send(&mut master, "\x1b[224uà".as_bytes());
        let (key, bytes) = next_key(&mut term, Duration::from_millis(80));
        assert!(key == Some(Key::Text('à')));
        assert_eq!(bytes, "\x1b[224u".as_bytes());
        let (key, _) = next_key(&mut term, Duration::from_millis(150));
        assert!(key.is_none());
        send(&mut master, b"b");
        let (key, bytes) = next_key(&mut term, Duration::from_millis(80));
        assert!(key == Some(Key::Text('b')));
        assert_eq!(bytes, b"b");
    }

    /// Leave an unfinished unit buffered, let its deadline pass while the rest
    /// is already waiting in the PTY (a busy or stopped process), then read.
    #[test]
    fn an_expired_partial_sequence_is_completed_by_bytes_already_waiting() {
        let (mut term, mut master) = pty_terminal();
        send(&mut master, b"\x1b[1;");
        let (key, _) = next_key(&mut term, Duration::ZERO);
        assert!(key.is_none());
        send(&mut master, b"5D");
        std::thread::sleep(Duration::from_millis(80));
        let (key, bytes) = next_key(&mut term, Duration::from_millis(80));
        assert_eq!(bytes, b"\x1b[1;5D");
        assert!(key == Some(Key::Edit(EditKey::WordLeft)));
    }

    #[test]
    fn an_expired_partial_behind_decoded_keys_still_waits_for_its_tail() {
        let (mut term, mut master) = pty_terminal();
        send(&mut master, b"ab\x1b[1;");
        let (key, _) = next_key(&mut term, Duration::from_millis(80));
        assert!(key == Some(Key::Text('a')));
        send(&mut master, b"5D");
        std::thread::sleep(Duration::from_millis(80));
        let (key, _) = next_key(&mut term, Duration::from_millis(80));
        assert!(key == Some(Key::Text('b')));
        let (_, bytes) = next_key(&mut term, Duration::from_millis(80));
        assert_eq!(bytes, b"\x1b[1;5D");
    }

    #[test]
    fn an_expired_paste_is_completed_by_bytes_already_waiting() {
        let (mut term, mut master) = pty_terminal();
        send(&mut master, b"\x1b[200~hel");
        let (key, _) = next_key(&mut term, Duration::from_millis(20));
        assert!(key.is_none());
        send(&mut master, b"lo\x1b[201~");
        std::thread::sleep(Duration::from_millis(1600));
        let (key, _) = next_key(&mut term, Duration::from_millis(80));
        assert!(key == Some(Key::Paste));
        assert_eq!(term.paste_bytes().expect("paste content"), b"hello");
    }

    /// The Kitty negotiation state is process-wide, so a test that depends on
    /// it runs alone in a child. True in the parent, which has then finished.
    fn ran_in_child(test: &str) -> bool {
        const CHILD: &str = "PI_TEST_TERMINAL_CHILD";
        if std::env::var_os(CHILD).is_some() {
            return false;
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("terminal::tests::{test}"), "--nocapture"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.status.success() && text.contains("1 passed"), "{text}");
        true
    }

    #[test]
    fn keyboard_modes_are_popped_on_the_screen_that_pushed_them() {
        if ran_in_child("keyboard_modes_are_popped_on_the_screen_that_pushed_them") {
            return;
        }
        let written = pty_output(Mode::FullscreenEditor);
        let push = written.find("\x1b[>7u").expect("kitty flags pushed");
        let pop = written.find("\x1b[<u").expect("kitty flags popped");
        let enter = written.find("\x1b[?1049h").expect("alternate screen entered");
        let leave = written.find("\x1b[?1049l").expect("alternate screen left");
        assert!(enter < push && pop < leave, "{written:?}");
    }

    #[test]
    fn a_late_negotiation_reply_already_waiting_is_not_typed() {
        if ran_in_child("a_late_negotiation_reply_already_waiting_is_not_typed") {
            return;
        }
        let (mut term, mut master) = pty_terminal();
        send(&mut master, b"\x1b[?");
        // Past the reassembly timeout, so the negotiation buffers the prefix.
        let (key, _) = next_key(&mut term, Duration::from_millis(80));
        assert!(key.is_none());
        send(&mut master, b"7u");
        std::thread::sleep(Duration::from_millis(250));
        let (key, bytes) = next_key(&mut term, Duration::from_millis(100));
        assert!(key.is_none(), "reply was delivered as input: {bytes:?}");
        assert!(crate::keyboard_protocol::is_kitty_protocol_active());
    }

    #[test]
    fn multi_chunk_paste_arrives_as_one_event_with_its_content() {
        let (mut term, mut master) = pty_terminal();
        send(&mut master, b"\x1b[200~hel");
        let (key, _) = next_key(&mut term, Duration::from_millis(20));
        assert!(key.is_none());
        send(&mut master, b"lo");
        send(&mut master, b"\x1b[20");
        send(&mut master, b"1~");
        let (key, bytes) = next_key(&mut term, Duration::from_millis(100));
        assert!(key == Some(Key::Paste));
        assert_eq!(bytes, b"\x1b[200~");
        assert_eq!(term.paste_bytes().expect("paste content"), b"hello");
        send(&mut master, b"x");
        let (key, bytes) = next_key(&mut term, Duration::from_millis(80));
        assert!(key == Some(Key::Text('x')));
        assert_eq!(bytes, b"x");
    }

    #[test]
    fn split_utf8_code_point_is_not_replaced_at_chunk_boundaries() {
        let (mut term, mut master) = pty_terminal();
        let bytes = "\u{4e16}".as_bytes();
        send(&mut master, &bytes[..2]);
        let (key, _) = next_key(&mut term, Duration::from_millis(20));
        assert!(key.is_none());
        send(&mut master, &bytes[2..]);
        send(&mut master, b"!");
        let (key, _) = next_key(&mut term, Duration::from_millis(80));
        assert!(key == Some(Key::Text('\u{4e16}')));
        let (key, _) = next_key(&mut term, Duration::from_millis(80));
        assert!(key == Some(Key::Text('!')));
    }

    fn feed_priority(term: &mut Terminal, bytes: &[u8]) {
        let mut input = term.input.lock().unwrap();
        input.feed_priority(bytes, Terminal::now_micros());
    }

    #[test]
    fn typeahead_and_extension_bytes_use_the_same_reassembler() {
        let (mut term, master) = pty_terminal();
        term.input.lock().unwrap().feed_input(b"\x1b",Terminal::now_micros());
        let (key, _) = next_key(&mut term, Duration::from_millis(80));
        assert!(key == Some(Key::Cancel));

        feed_priority(&mut term, b"\x1b[<35");
        let (key, _) = next_key(&mut term, Duration::from_millis(20));
        assert!(key.is_none());
        feed_priority(&mut term, b";20;5m");
        let (_, bytes) = next_key(&mut term, Duration::from_millis(100));
        assert_eq!(bytes, b"\x1b[<35;20;5m");
        drop(master);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn hung_up_pty_with_eio_delivers_eof() {
        let (peer, master) = pty_terminal();
        let mode = rustix::termios::tcgetattr(&master).unwrap();
        let mut term = Terminal::reader(
            master,
            peer.output.try_clone().unwrap(),
            Mode::InlineEditor,
            mode,
        );
        term.input = Arc::new(Mutex::new(TerminalInput::new()));
        drop(peer);
        assert!(term.wait_input(Duration::from_secs(1)).unwrap());
        assert!(term.events.iter().any(|event| event.is_hangup()));
        let error = term.file.read(&mut [0]).unwrap_err();
        assert_eq!(error.raw_os_error(), Some(rustix::io::Errno::IO.raw_os_error()));
        assert!(matches!(term.wait_key(Duration::from_secs(1)).unwrap(), Some(Key::Eof)));
    }

    #[test]
    fn idle_timeout_returns_none_and_eof_flushes_the_buffer() {
        let (mut term, mut master) = pty_terminal();
        // Exercise EOF flushing while the escape sequence is still pending.
        // The scheduler can otherwise exhaust the default sequence timeout
        // before this thread gets to close the PTY master.
        term.input.lock().unwrap().stdin = StdinBuffer::new(InputOptions {
            timeout: Some(60_000),
            escape_timeout: Some(60_000),
        });
        let (key, _) = next_key(&mut term, Duration::from_millis(20));
        assert!(key.is_none());
        send(&mut master, b"\x1b[<35");
        let (key, _) = next_key(&mut term, Duration::from_millis(20));
        assert!(key.is_none());
        drop(master);
        let (key, bytes) = next_key(&mut term, Duration::from_millis(200));
        assert!(key == Some(Key::Ignore));
        assert_eq!(bytes, b"\x1b[<35");
        let (key, _) = next_key(&mut term, Duration::from_millis(80));
        assert!(key == Some(Key::Eof));
    }

    #[test]
    fn printable_kitty_and_modify_other_keys_sequences_match_upstream() {
        use super::decode_printable_key;
        assert_eq!(decode_printable_key(b"\x1b[27;2;69~").as_deref(), Some("E"));
        assert_eq!(decode_printable_key(b"\x1b[27;2;196~").as_deref(), Some("\u{c4}"));
        assert_eq!(decode_printable_key(b"\x1b[27;2;32~").as_deref(), Some(" "));
        // Shift+Return and Ctrl+Shift+E are not printable in the pinned helper.
        assert_eq!(decode_printable_key(b"\x1b[27;2;13~"), None);
        assert_eq!(decode_printable_key(b"\x1b[27;6;69~"), None);
        // Kitty forms use the shifted/base codepoint and reject other modifiers.
        assert_eq!(decode_printable_key(b"\x1b[69;2u").as_deref(), Some("E"));
        assert_eq!(decode_printable_key(b"\x1b[97;1u").as_deref(), Some("a"));
        assert_eq!(decode_printable_key(b"\x1b[97;5u"), None);
    }

    #[test]
    fn kitty_csi_arrows_and_navigation_sequences_decode_in_selectors_and_editor() {
        use super::{Key, Mode, decode_escape_sequence};
        for mode in [Mode::Selector, Mode::FullscreenEditor, Mode::InlineEditor] {
            for up in [
                &b"\x1b[A"[..],
                b"\x1bOA",
                b"\x1b[1;1A",
                b"\x1b[1;1:1A",
                b"\x1b[1;1:2A",
                b"\x1b[1;:1A",
                b"\x1b[1;65:1A",
                b"\x1b[1;129:1A",
            ] {
                assert!(decode_escape_sequence(up, mode) == Key::Up, "{up:?}");
            }
            for down in [
                &b"\x1b[B"[..],
                b"\x1bOB",
                b"\x1b[1;1B",
                b"\x1b[1;1:1B",
                b"\x1b[1;1:2B",
                b"\x1b[1;129:2B",
            ] {
                assert!(decode_escape_sequence(down, mode) == Key::Down, "{down:?}");
            }
            assert!(decode_escape_sequence(b"\x1b[1;1:1C", mode) == Key::Right);
            assert!(decode_escape_sequence(b"\x1b[1;1:1D", mode) == Key::Left);
            assert!(decode_escape_sequence(b"\x1b[1;1:1H", mode) == Key::Home);
            assert!(decode_escape_sequence(b"\x1b[1;1:1F", mode) == Key::End);
            assert!(decode_escape_sequence(b"\x1b[5;1:1~", mode) == Key::PageUp);
            assert!(decode_escape_sequence(b"\x1b[6;1:2~", mode) == Key::PageDown);
            assert!(decode_escape_sequence(b"\x1b[1;1:3A", mode) == Key::Release);
            assert!(decode_escape_sequence(b"\x1b[1;1:3B", mode) == Key::Release);
        }
    }

    #[test]
    fn doc_panel_shortcuts_decode_in_editor_modes() {
        use super::{EditKey, Key, Mode, decode_escape_sequence, decode_meta_key};
        for mode in [Mode::FullscreenEditor, Mode::InlineEditor] {
            assert!(decode_escape_sequence(b"\x1b[1;2A", mode) == Key::Edit(EditKey::DocScrollUp));
            assert!(decode_escape_sequence(b"\x1b[1;2B", mode) == Key::Edit(EditKey::DocScrollDown));
            assert!(decode_escape_sequence(b"\x1b[120;3u", mode) == Key::Edit(EditKey::DocClose));
            assert!(decode_meta_key(b'x', mode) == Key::Edit(EditKey::DocClose));
        }
    }
}

/// Fit a hint to a narrow terminal before any caller clips it: drop the
/// arrow-keys part (obvious in a list) and tighten the gaps, so the confirm
/// and cancel keys survive instead of being cut mid-word.
fn fit_hint(hint: &str, width: usize) -> String {
    let fits = |line: &str| crate::width::visible_width(line) < width.max(1);
    hint.split("\r\n")
        .map(|line| {
            if fits(line) {
                return line.to_owned();
            }
            let mut line = line.to_owned();
            if let Some((_, rest)) = line.split_once(" move   ").filter(|(nav, _)| !nav.contains(' ') || nav.contains('/')) {
                line = rest.to_owned();
            }
            if !fits(&line) {
                // Two spaces instead of three: one column back per gap.
                line = line.replace("   ", "  ");
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\r\n")
}

#[cfg(test)]
mod fit_hint_tests {
    #[test]
    fn narrow_hints_keep_confirm_and_cancel() {
        let hint = "↑↓ move   Enter confirm   Esc cancel";
        assert_eq!(super::fit_hint(hint, 80), hint);
        assert_eq!(super::fit_hint(hint, 30), "Enter confirm   Esc cancel");
        assert_eq!(super::fit_hint(hint, 26), "Enter confirm  Esc cancel");
    }
}
