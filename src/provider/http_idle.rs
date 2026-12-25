//! One process-wide timer monitors outstanding curl requests, including blocked response reads.
use crate::Error;
use json::JsonValue as Value;
use std::{
    io::{self, Read},
    process::{Child, ChildStdout},
    sync::{Arc, Condvar, Mutex, OnceLock, Weak},
    time::{Duration, Instant},
};

pub(crate) const DEFAULT: u64 = 300_000;
pub(crate) const LABELS: &[&str] = &["30 sec", "1 min", "2 min", "5 min", "disabled"];
const VALUES: [u64; 5] = [30000, 60000, 120000, 300000, 0];
pub(crate) fn parse(value: &Value) -> Option<u64> {
    let ms = if let Some(s) = value.as_str() {
        let s = s.trim();
        if s.eq_ignore_ascii_case("disabled") {
            return Some(0);
        }
        s.parse::<f64>().ok()?
    } else {
        value.as_f64()?
    };
    (ms.is_finite() && ms >= 0.).then_some(ms as u64)
}
pub(crate) fn label(ms: u64) -> String {
    VALUES
        .iter()
        .position(|n| *n == ms)
        .map(|i| LABELS[i].to_owned())
        .unwrap_or_else(|| format!("{} sec", ms as f64 / 1000.))
}
pub(crate) fn choice(label: &str) -> u64 {
    VALUES[LABELS
        .iter()
        .position(|item| *item == label)
        .expect("known HTTP timeout choice")]
}

#[derive(Copy, Clone)]
pub(crate) struct Timeouts {
    pub(crate) idle: u64,
    pub(crate) provider: Option<u64>,
}
impl Timeouts {
    pub(crate) fn load(settings: &Value) -> Result<Self, Error> {
        let idle = if settings.has_key("httpIdleTimeoutMs") {
            let value = &settings["httpIdleTimeoutMs"];
            parse(value).ok_or_else(|| format!("Invalid httpIdleTimeoutMs setting: {value}"))?
        } else {
            DEFAULT
        };
        Ok(Self {
            idle,
            provider: settings["retry"]["provider"]["timeoutMs"].as_u64(),
        })
    }
    pub(crate) fn for_provider(mut self, provider: &str) -> Self {
        if provider == crate::freepi::PRIVATE_PROVIDER_ID {
            // A one-piece answer is silent until it is finished, and the request is paid then.
            if self.idle != 0 {
                self.idle = self.idle.max(900_000);
            }
            self.provider = self.provider.map(|ms| ms.max(900_000));
        } else if crate::freepi::is_freepi_provider(provider) && self.idle == DEFAULT {
            // Freepi CLI 0.6.33: 15-minute idle timeout so multi-million-token Savant 1.4
            // prompts do not time out waiting for their first token.
            self.idle = 900_000;
        } else if provider == crate::timp::ID && self.idle != 0 {
            // `timp` may pay on the blockchain before the first word, and the request is paid then.
            self.idle = self.idle.max(DEFAULT);
        }
        self
    }
    pub(crate) fn request_ms(self) -> u64 {
        self.provider.unwrap_or(if self.idle == 0 {
            2147483647
        } else {
            self.idle
        })
    }
}

#[derive(Clone, Copy)]
enum Phase {
    Idle,
    Headers,
    Request,
}
#[derive(Clone, Copy)]
struct Deadline {
    at: Instant,
    ms: u64,
    kind: Phase,
}
struct State {
    child: Arc<Mutex<Child>>,
    idle: u64,
    last: Instant,
    awaiting_headers: bool,
    reading: bool,
    wake_on_read: bool,
    absolute: Option<Deadline>,
    failure: Option<String>,
    /// The transport closed its output.
    eof: bool,
}
impl State {
    fn deadline(&self) -> Option<Deadline> {
        let idle = (self.idle > 0 && (self.reading || self.awaiting_headers))
            .then(|| self.last.checked_add(Duration::from_millis(self.idle)))
            .flatten()
            .map(|at| Deadline {
                at,
                ms: self.idle,
                kind: Phase::Idle,
            });
        if let Some(d) = &self.absolute
            && idle.as_ref().is_none_or(|i| d.at <= i.at)
        {
            return Some(*d);
        }
        idle
    }
}
type TimerQueue = (Mutex<Vec<Weak<Mutex<State>>>>, Condvar);
fn queue() -> &'static TimerQueue {
    static TIMER: OnceLock<TimerQueue> = OnceLock::new();
    TIMER.get_or_init(|| (Mutex::new(Vec::new()), Condvar::new()))
}
fn register(state: &Arc<Mutex<State>>) -> Result<(), Error> {
    static STARTED: Mutex<bool> = Mutex::new(false);
    let mut started = STARTED.lock().unwrap();
    if !*started {
        std::thread::Builder::new()
            .name("provider-http-timer".into())
            .spawn(run)?;
        *started = true;
    }
    let queue = queue();
    queue.0.lock().unwrap().push(Arc::downgrade(state));
    queue.1.notify_one();
    Ok(())
}
fn run() {
    let (list, signal) = queue();
    let mut entries = list.lock().unwrap();
    loop {
        let mut next = None;
        entries.retain(|handle| {
            let Some(state) = handle.upgrade() else {
                return false;
            };
            let mut state = state.lock().unwrap();
            state.wake_on_read = !state.reading && !state.awaiting_headers && state.idle > 0;
            let Some(deadline) = state.deadline() else {
                return true;
            };
            if deadline.at <= Instant::now() {
                let kind = match deadline.kind {
                    Phase::Idle => "HTTP provider idle timeout",
                    Phase::Headers => "HTTP response headers timed out",
                    Phase::Request => "Provider request timed out",
                };
                state.failure = Some(format!("{kind} after {}ms", deadline.ms));
                let _ = state.child.lock().unwrap().kill();
                return false;
            }
            next = Some(next.map_or(deadline.at, |n: Instant| n.min(deadline.at)));
            true
        });
        entries = match next {
            Some(next) => {
                signal
                    .wait_timeout(entries, next.saturating_duration_since(Instant::now()))
                    .unwrap()
                    .0
            }
            None => signal.wait(entries).unwrap(),
        };
    }
}
pub(super) struct Watch(Arc<Mutex<State>>);
impl Watch {
    pub(super) fn new(
        child: Arc<Mutex<Child>>,
        settings: Timeouts,
        api: &str,
    ) -> Result<Self, Error> {
        let start = Instant::now();
        let deadline = settings.request_ms();
        let kind = match api {
            // One answer rather than a stream: the limit covers the whole request.
            "mistral-conversations"
            | "llama-cpp-classify"
            | "typesafe-system-one"
            | "cloudflare-workers-ai-system-one" => Some(Phase::Request),
            "openrouter-images" if settings.provider.is_some() => Some(Phase::Request),
            "openai-completions"
            | "openai-responses"
            | "azure-openai-responses"
            | "openai-codex-responses"
            | "anthropic-messages" => Some(Phase::Headers),
            // Every other chat API keeps a limit the user set; without one, only the idle limit.
            _ if settings.provider.is_some() => Some(Phase::Headers),
            _ => None,
        };
        let absolute = kind
            .filter(|k| deadline > 0 || matches!(k, Phase::Request))
            .and_then(|kind| {
                Some(Deadline {
                    at: start.checked_add(Duration::from_millis(deadline))?,
                    kind,
                    ms: deadline,
                })
            });
        let state = Arc::new(Mutex::new(State {
            child,
            idle: settings.idle,
            last: start,
            awaiting_headers: true,
            reading: false,
            wake_on_read: false,
            absolute,
            failure: None,
            eof: false,
        }));
        if state.lock().unwrap().deadline().is_some() {
            register(&state)?
        }
        Ok(Self(state))
    }
    pub(super) fn headers_received(&self) {
        let mut state = self.0.lock().unwrap();
        state.awaiting_headers = false;
        state.last = Instant::now();
        if state
            .absolute
            .as_ref()
            .is_some_and(|d| matches!(d.kind, Phase::Headers))
        {
            state.absolute = None;
        }
    }
    pub(super) fn failure(&self) -> Option<String> {
        self.0.lock().unwrap().failure.clone()
    }
    pub(super) fn reached_eof(&self) -> bool {
        self.0.lock().unwrap().eof
    }
    pub(super) fn reader(&self, stdout: ChildStdout) -> io::BufReader<Reader> {
        io::BufReader::new(Reader {
            stdout,
            state: self.0.clone(),
            left: MAX_ANSWER,
        })
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        let mut state = self.0.lock().unwrap();
        state.absolute = None;
        state.idle = 0;
        drop(state);
        queue().1.notify_one();
    }
}
/// Far above any real answer; stops a broken server from filling the memory.
const MAX_ANSWER: usize = 512 << 20;

pub(crate) struct Reader {
    stdout: ChildStdout,
    left: usize,
    state: Arc<Mutex<State>>,
}
impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        {
            let mut state = self.state.lock().unwrap();
            state.reading = true;
            if !state.awaiting_headers {
                state.last = Instant::now();
            }
            let wake = std::mem::take(&mut state.wake_on_read);
            drop(state);
            if wake {
                // Synchronize with the timer as it transitions into its wait.
                let queue = queue();
                let guard = queue.0.lock().unwrap();
                queue.1.notify_one();
                drop(guard);
            }
        }
        let n = self.stdout.read(buf)?;
        self.left = self.left.checked_sub(n).ok_or_else(|| {
            io::Error::other(format!("The provider's answer is larger than {} MB, so Typo stopped reading it.", MAX_ANSWER >> 20))
        })?;
        let mut state = self.state.lock().unwrap();
        // Parsing, extension callbacks, and a blocked consumer do not represent network inactivity.
        // Keep the timer armed at EOF until the child is reaped.
        state.reading = n == 0;
        state.eof |= n == 0;
        if !state.awaiting_headers {
            state.last = Instant::now();
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;

    #[cfg(unix)]
    #[test]
    fn progress_extends_only_the_body_deadline() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut child = std::process::Command::new("/usr/bin/true").spawn().unwrap();
        child.wait().unwrap();
        let mut state = State {
            child: Arc::new(Mutex::new(child)),
            idle: 100,
            last: start,
            awaiting_headers: true,
            reading: true,
            wake_on_read: false,
            absolute: Some(Deadline {
                at: at(80),
                ms: 80,
                kind: Phase::Headers,
            }),
            failure: None,
            eof: false,
        };
        assert_eq!(state.deadline().unwrap().at, at(80));
        state.awaiting_headers = false;
        state.absolute = None;
        for now in [50, 120, 180, 250] {
            state.last = at(now);
            assert_eq!(state.deadline().unwrap().at, at(now + 100));
        }
        state.absolute = Some(Deadline {
            at: at(300),
            ms: 300,
            kind: Phase::Request,
        });
        assert_eq!(state.deadline().unwrap().at, at(300));
        state.absolute = None;
        state.reading = false;
        assert!(state.deadline().is_none());
        state.idle = 0;
        state.reading = true;
        assert!(state.deadline().is_none());
    }

    #[cfg(unix)]
    #[test]
    fn an_endless_answer_is_cut_off() {
        let mut child = std::process::Command::new("/usr/bin/yes")
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let state = State {
            child: Arc::new(Mutex::new(child)),
            idle: 0,
            last: Instant::now(),
            awaiting_headers: false,
            reading: true,
            wake_on_read: false,
            absolute: None,
            failure: None,
            eof: false,
        };
        let state = Arc::new(Mutex::new(state));
        let mut reader = Reader { stdout, state: state.clone(), left: 100_000 };
        let mut body = Vec::new();
        let error = reader.read_to_end(&mut body).unwrap_err().to_string();
        assert!(error.contains("larger than") && body.len() <= 100_000, "{error}");
        let state = state.lock().unwrap();
        let mut child = state.child.lock().unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
    }

    /// The configured request limit, against a real process that never answers.
    #[cfg(unix)]
    #[test]
    fn every_provider_kind_keeps_a_configured_time_limit() {
        for api in [
            "typesafe-system-one",
            "cloudflare-workers-ai-system-one",
            "llama-cpp-classify",
            "openrouter-images",
            "openai-completions",
            "openai-responses",
            "azure-openai-responses",
            "openai-codex-responses",
            "anthropic-messages",
            "mistral-conversations",
            "google-generative-ai",
            "google-vertex",
            "bedrock-converse-stream",
            "pi-messages",
        ] {
            let child = Arc::new(Mutex::new(
                std::process::Command::new("/bin/sleep").arg("20").spawn().unwrap(),
            ));
            let limit = Timeouts { idle: 0, provider: Some(20) };
            let watch = Watch::new(child.clone(), limit, api).unwrap();
            let started = Instant::now();
            while watch.failure().is_none() && started.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(5));
            }
            let failure = watch.failure();
            let _ = child.lock().unwrap().kill();
            let _ = child.lock().unwrap().wait();
            assert!(failure.is_some_and(|f| f.contains("20ms")), "{api}");
        }
    }

    #[test]
    fn timp_waits_at_least_five_minutes() {
        let idle = |provider: &str, ms: u64| Timeouts { idle: ms, provider: None }.for_provider(provider).idle;
        for (ms, expected) in [(30_000, 300_000), (300_000, 300_000), (600_000, 600_000), (0, 0)] {
            assert_eq!(idle(crate::timp::ID, ms), expected);
        }
        assert_eq!((idle("openai", 30_000), idle(crate::freepi::PROVIDER_ID, DEFAULT)), (30_000, 900_000));
    }

    #[test]
    fn a_private_answer_gets_fifteen_minutes() {
        let private = |idle, provider| {
            let limits =
                Timeouts { idle, provider }.for_provider(crate::freepi::PRIVATE_PROVIDER_ID);
            (limits.idle, limits.request_ms())
        };
        assert_eq!(private(30_000, None), (900_000, 900_000));
        assert_eq!(private(30_000, Some(500)), (900_000, 900_000));
        assert_eq!(private(1_200_000, Some(1_800_000)), (1_200_000, 1_800_000));
        assert_eq!(private(0, None), (0, 2147483647));
    }

    #[test]
    fn validates_defaults_custom_values_and_provider_overrides() {
        assert_eq!(Timeouts::load(&object! {}).unwrap().request_ms(), 300000);
        let settings =
            Timeouts::load(&object! {httpIdleTimeoutMs:" 12.9 ",retry:{provider:{timeoutMs:500}}})
                .unwrap();
        assert_eq!(settings.idle, 12);
        assert_eq!(settings.request_ms(), 500);
        assert_eq!(label(1250), "1.25 sec");
        assert_eq!(
            Timeouts::load(&object! {httpIdleTimeoutMs:"DiSaBlEd"})
                .unwrap()
                .request_ms(),
            2147483647
        );
        for invalid in [
            Value::Null,
            Value::from(""),
            Value::from(true),
            Value::from("-1"),
            Value::from("NaN"),
        ] {
            assert!(Timeouts::load(&object! {httpIdleTimeoutMs:invalid}).is_err());
        }
    }
}
