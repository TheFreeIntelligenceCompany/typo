//! OAuth form transport keeps credentials in curl's stdin.
use crate::{Error, provider::config_value};
use json::JsonValue as Value;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The longest that anything waits for a renewal: a request to a provider takes 30 seconds at most.
const LONGEST_RENEWAL: Duration = Duration::from_secs(35);
/// The renewals under way in this process, by their mark.
static RENEWALS: (Mutex<Vec<PathBuf>>, Condvar) = (Mutex::new(Vec::new()), Condvar::new());

fn renewals() -> MutexGuard<'static, Vec<PathBuf>> {
    RENEWALS.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lives from before a refresh token is sent, which can use it up, until the new one is saved.
/// Meanwhile Typo does not end by itself, and a mark in the agent folder `dir` tells a Typo that
/// wants to stop this one to wait.
pub(crate) struct Renewal(PathBuf);

impl Renewal {
    pub(crate) fn begin(dir: &Path) -> Self {
        let marks = dir.join("renewing");
        let mark = marks.join(std::process::id().to_string());
        // Waits for ever when this process is ending: nothing new is sent then.
        let mut running = renewals();
        // Those of a Typo that was killed.
        for old in std::fs::read_dir(&marks).into_iter().flatten().flatten().map(|entry| entry.path()) {
            if !is_fresh(&old) {
                let _ = std::fs::remove_file(old);
            }
        }
        // Without a mark the renewal goes on: it only makes stopping it safe.
        let _ = std::fs::create_dir_all(&marks).and_then(|()| std::fs::write(&mark, ""));
        #[cfg(unix)]
        signals::keep();
        running.push(mark.clone());
        Self(mark)
    }
}

impl Drop for Renewal {
    fn drop(&mut self) {
        let mut running = renewals();
        if let Some(at) = running.iter().position(|mark| *mark == self.0) {
            running.swap_remove(at);
        }
        if !running.contains(&self.0) {
            let _ = std::fs::remove_file(&self.0);
        }
        #[cfg(unix)]
        if running.is_empty() {
            signals::give_back();
        }
        RENEWALS.1.notify_all();
    }
}

/// A command such as `typo auth print-bearer-token` handles no signals: one would end it before
/// the new token is saved. During a renewal it is kept, and does its work afterwards.
#[cfg(unix)]
pub(crate) mod signals {
    use signal_hook::{consts::{SIGHUP, SIGINT, SIGTERM}, flag, low_level::emulate_default_handler};
    use std::sync::{Arc, Mutex, OnceLock, atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst}};

    /// Signals that Typo handles by itself: those are left alone.
    static HANDLED: Mutex<Vec<i32>> = Mutex::new(Vec::new());
    static KEPT: OnceLock<[Kept; 3]> = OnceLock::new();
    /// `editor::sparing_typo` runs a program that Ctrl+C is meant for.
    static SPARED: AtomicBool = AtomicBool::new(false);

    struct Kept {
        signal: i32,
        /// It ends the process at once.
        ends: Arc<AtomicBool>,
        came: Arc<AtomicUsize>,
    }

    fn handled() -> std::sync::MutexGuard<'static, Vec<i32>> {
        HANDLED.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Typo is about to handle these itself, until it ends.
    pub(crate) fn handle(signals: &[i32]) {
        handled().extend(signals);
        for kept in KEPT.get().into_iter().flatten().filter(|kept| signals.contains(&kept.signal)) {
            kept.ends.store(false, SeqCst);
        }
    }

    pub(crate) fn spare_typo(on: bool) {
        // Not between two steps of a renewal that begins or ends.
        let running = super::renewals();
        SPARED.store(on, SeqCst);
        if let Some(kept) = KEPT.get().into_iter().flatten().find(|kept| kept.signal == SIGINT) {
            kept.came.store(0, SeqCst);
            kept.ends.store(!on && running.is_empty() && !handled().contains(&SIGINT), SeqCst);
        }
    }

    /// `nohup` and scripts start a command with signals ignored, which must stay so. A program
    /// that is started takes that over, so a shell can tell; the standard library cannot.
    fn ignored(signal: i32) -> bool {
        std::process::Command::new("/bin/sh")
            .args(["-c", &format!("kill -{signal} $$")])
            .status()
            .is_ok_and(|status| status.success())
    }

    pub(super) fn keep() {
        let kept = KEPT.get_or_init(|| [SIGTERM, SIGHUP, SIGINT].map(|signal| {
            let kept = Kept { signal, ends: Arc::default(), came: Arc::default() };
            if !handled().contains(&signal) && !ignored(signal) {
                let _ = flag::register_conditional_default(signal, kept.ends.clone());
                let _ = flag::register_usize(signal, kept.came.clone(), 1);
            }
            kept
        }));
        kept.iter().for_each(|kept| kept.ends.store(false, SeqCst));
    }

    pub(super) fn give_back() {
        let handled = handled();
        let spared = |signal: i32| signal == SIGINT && SPARED.load(SeqCst);
        for kept in KEPT.get().into_iter().flatten().filter(|kept| !handled.contains(&kept.signal) && !spared(kept.signal)) {
            kept.ends.store(true, SeqCst);
            if kept.came.swap(0, SeqCst) != 0 {
                let _ = emulate_default_handler(kept.signal);
            }
        }
    }
}

fn is_fresh(mark: &Path) -> bool {
    // Several may follow each other, each with a mark written anew.
    std::fs::metadata(mark).and_then(|meta| meta.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age < 2 * LONGEST_RENEWAL))
}

/// Wait for the renewals of this process before it ends. None begins while the answer is held.
#[must_use]
pub(crate) fn finish_renewals() -> MutexGuard<'static, Vec<PathBuf>> {
    let (running, waited) = RENEWALS.1.wait_timeout_while(renewals(), Duration::from_secs(1), |running| !running.is_empty())
        .unwrap_or_else(|e| e.into_inner());
    if !waited.timed_out() {
        return running;
    }
    // The terminal may be gone, where `eprintln!` would panic, and a full pipe that nobody reads
    // blocks: that must hold up neither the renewal nor the end.
    std::thread::spawn(|| {
        let _ = std::io::Write::write_all(&mut std::io::stderr(), b"Finishing the renewal of a sign-in, so that it is not lost.\n");
    });
    RENEWALS.1.wait_timeout_while(running, LONGEST_RENEWAL, |running| !running.is_empty())
        .unwrap_or_else(|e| e.into_inner()).0
}

/// Whether the Typo with process id `pid`, asked to stop at `asked`, is renewing a sign-in: it
/// must not be killed then.
pub(crate) fn still_renewing(pid: u32, asked: Instant) -> bool {
    asked.elapsed() < LONGEST_RENEWAL
        && crate::resources::agent_dir().is_ok_and(|dir| renews(&dir, pid))
}

/// Before ending a Typo that cannot be asked to end.
#[cfg(windows)]
pub(crate) fn let_renew(pid: u32) {
    let asked = Instant::now();
    while still_renewing(pid, asked) {
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn renews(dir: &Path, pid: u32) -> bool {
    is_fresh(&dir.join("renewing").join(pid.to_string()))
}

pub(crate) fn request(
    url: &url::Url,
    fields: &[(&str, &str)],
    cancel: impl FnMut() -> bool,
    timeout: u16,
) -> Result<(u16, Value), Error> {
    let (status, body) = form_response(url, fields, cancel, timeout)?;
    Ok((status, json::parse(&body).unwrap_or(Value::Null)))
}

pub(crate) fn form_response(
    url: &url::Url,
    fields: &[(&str, &str)],
    cancel: impl FnMut() -> bool,
    timeout: u16,
) -> Result<(u16, String), Error> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Invalid OAuth endpoint scheme".into());
    }
    let mut config = format!(
        "url = {}\nmax-time = {timeout}\n",
        config_value(url.as_str())
    );
    if !fields.is_empty() {
        let data = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(fields.iter().copied())
            .finish();
        config.push_str(&format!(
            "header = \"Content-Type: application/x-www-form-urlencoded\"\ndata-binary = {}\n",
            config_value(&data)
        ));
    }
    crate::mcp::post_cancellable(&config, cancel)
}

/// What one token exchange of a refresh is given to stop on: `cancelled` counts when it is
/// asked first, right before the exchange is sent, and never after, so an exchange that was
/// sent runs to its time limit and the token it brings back is saved. Every further attempt,
/// retry, delay or discovery request asks the request's own cancellation again.
pub(crate) fn until_sent(mut cancelled: impl FnMut() -> bool) -> impl FnMut() -> bool {
    let mut asked = false;
    move || !std::mem::replace(&mut asked, true) && cancelled()
}

pub(crate) fn wait(
    duration: std::time::Duration,
    mut cancel: impl FnMut() -> bool,
) -> Result<(), Error> {
    let start = std::time::Instant::now();
    while start.elapsed() < duration {
        if cancel() {
            return Err("Login cancelled".into());
        }
        std::thread::sleep(
            std::time::Duration::from_millis(40).min(duration.saturating_sub(start.elapsed())),
        );
    }
    Ok(())
}

/// What every sign-in says when it runs out of time.
pub(crate) fn timed_out(who: &str, command: &str) -> String {
    format!("{who} sign-in timed out. Run {command} to try again.")
}

#[cfg(any(unix, windows))]
pub(crate) fn device_timeout(provider: &str, slowed: bool) -> Error {
    let mut message = timed_out(provider, "/login");
    if slowed {
        // The usual cause after a slow_down.
        message.push_str(" In WSL or a virtual machine, sync its clock first.");
    }
    message.into()
}

/// A failed sign-in names its next step, unless it already does or the user left it.
pub(crate) fn with_next_step(error: Error) -> Error {
    let message = error.to_string();
    if message.contains("/login") || message == "Login cancelled" {
        return error;
    }
    format!("{}. Run /login to try again.", message.trim_end_matches('.')).into()
}

/// Make an accepted callback connection wait for its request. macOS and Windows
/// hand out sockets that inherit the listener's nonblocking mode, where a read
/// timeout does nothing and a request still in flight fails at once.
pub(crate) fn prepare_callback(stream: &std::net::TcpStream) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(std::time::Duration::from_millis(500)))
}

pub(crate) fn callback_request(stream: impl Read) -> Option<String> {
    let mut request = BufReader::new(stream.take(8192));
    let mut line = String::new();
    request.read_line(&mut line).ok()?;
    let mut header = Vec::new();
    loop {
        header.clear();
        if request.read_until(b'\n', &mut header).ok()? == 0 {
            return None;
        }
        if header == b"\r\n" || header == b"\n" {
            return Some(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_renewal_marks_its_process_until_it_is_saved() {
        let dir = std::env::temp_dir().join(format!("typo-renewing-{}", std::process::id()));
        let me = std::process::id();
        assert!(!renews(&dir, me));
        let first = Renewal::begin(&dir);
        let second = Renewal::begin(&dir);
        drop(first);
        assert!(renews(&dir, me), "one is still under way");
        // One that a killed Typo left behind says nothing, and goes with the next renewal.
        let old = dir.join("renewing/1");
        std::fs::File::create(&old).unwrap().set_modified(std::time::SystemTime::now() - 3 * LONGEST_RENEWAL).unwrap();
        assert!(!renews(&dir, 1));
        drop(Renewal::begin(&dir));
        assert!(!old.exists() && renews(&dir, me));
        // Ending the process waits for it.
        let started = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                drop(second);
            });
            drop(finish_renewals());
        });
        assert!(started.elapsed() >= Duration::from_millis(300));
        assert!(!renews(&dir, me));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_sent_exchange_is_never_stopped_but_one_not_yet_sent_is() {
        let mut stopped = super::until_sent(|| true);
        assert!(stopped(), "asked before sending: the cancellation counts");
        assert!(!stopped(), "after sending: it runs to its end");
        let mut running = super::until_sent(|| false);
        assert!(!running() && !running());
    }

    /// In a command that handles no signals.
    #[cfg(unix)]
    #[test]
    fn a_signal_during_a_renewal_does_its_work_after_the_save() {
        use std::os::unix::process::ExitStatusExt;
        const CHILD: &str = "TYPO_TEST_RENEWAL_SIGNAL";
        if let Some(dir) = std::env::var_os(CHILD).map(PathBuf::from) {
            let renewal = Renewal::begin(&dir);
            std::fs::write(dir.join("begun"), "").unwrap();
            std::thread::sleep(Duration::from_millis(500));
            std::fs::write(dir.join("saved"), "").unwrap();
            drop(renewal);
            std::fs::write(dir.join("went on"), "").unwrap();
            return;
        }
        for signal in [rustix::process::Signal::TERM, rustix::process::Signal::HUP, rustix::process::Signal::INT] {
            let dir = std::env::temp_dir().join(format!("typo-renewal-signal-{}-{}", std::process::id(), signal.as_raw()));
            std::fs::create_dir_all(&dir).unwrap();
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "oauth_http::tests::a_signal_during_a_renewal_does_its_work_after_the_save"])
                .env(CHILD, &dir)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            while !dir.join("begun").exists() {
                assert!(child.try_wait().unwrap().is_none());
                std::thread::sleep(Duration::from_millis(5));
            }
            rustix::process::kill_process(rustix::process::Pid::from_child(&child), signal).unwrap();
            assert_eq!(child.wait().unwrap().signal(), Some(signal.as_raw()));
            assert!(dir.join("saved").exists() && !dir.join("went on").exists());
            std::fs::remove_dir_all(dir).unwrap();
        }
        // `nohup` had it ignored, and so it stays.
        let dir = std::env::temp_dir().join(format!("typo-renewal-nohup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "trap '' HUP; exec \"$0\" --exact oauth_http::tests::a_signal_during_a_renewal_does_its_work_after_the_save"])
            .arg(std::env::current_exe().unwrap())
            .env(CHILD, &dir)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        while !dir.join("begun").exists() {
            assert!(child.try_wait().unwrap().is_none());
            std::thread::sleep(Duration::from_millis(5));
        }
        rustix::process::kill_process(rustix::process::Pid::from_child(&child), rustix::process::Signal::HUP).unwrap();
        assert!(child.wait().unwrap().success() && dir.join("went on").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    use std::io::Write;

    #[test]
    fn a_failed_sign_in_names_its_next_step_once() {
        let next = |message: &str| super::with_next_step(message.into()).to_string();
        assert_eq!(next("Kimi Code login was denied."), "Kimi Code login was denied. Run /login to try again.");
        let timeout = super::timed_out("xAI", "/login");
        assert_eq!(timeout, "xAI sign-in timed out. Run /login to try again.");
        assert_eq!(next(&timeout), timeout);
        assert_eq!(next("Login cancelled"), "Login cancelled");
    }

    #[test]
    fn a_callback_socket_waits_for_a_request_that_arrives_late() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let browser = std::thread::spawn(move || {
            let mut client = std::net::TcpStream::connect(address).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(100));
            client.write_all(b"GET").unwrap();
        });
        let (mut stream, _) = listener.accept().unwrap();
        // The mode macOS and Windows give a socket from a nonblocking listener.
        stream.set_nonblocking(true).unwrap();
        super::prepare_callback(&stream).unwrap();
        let mut request = [0; 3];
        stream.read_exact(&mut request).unwrap();
        assert_eq!(&request, b"GET");
        browser.join().unwrap();
    }
}
