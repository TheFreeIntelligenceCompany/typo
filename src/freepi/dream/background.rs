//! Background inference state for `/dream`. Workers only call the selected
//! provider and validate a proposal; the editor thread owns every prompt and
//! every filesystem write.

use super::{history, tree};
use crate::{Error, connection::Connection, events::Events, provider, stream::Stream};
use json::JsonValue as Value;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Mutex, OnceLock},
    thread::{self, JoinHandle},
};

const MAX_JOBS: usize = 4;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Binding {
    pub cwd: PathBuf,
    pub session_id: String,
    pub provider: String,
    pub model: String,
    pub base: String,
    pub credential_fingerprint: Option<[u8; 32]>,
}

impl Binding {
    fn key(&self) -> PathBuf {
        self.cwd.clone()
    }
}

pub(super) struct Task {
    pub binding: Binding,
    pub connection: Connection,
    pub messages: Value,
    pub output_limit: u64,
    pub snapshot: tree::Snapshot,
    pub agent_dir: PathBuf,
    pub dry_run: bool,
    pub session_count: usize,
}

pub(super) struct PendingProposal {
    pub binding: Binding,
    pub plan: tree::Plan,
    pub agent_dir: PathBuf,
    pub dry_run: bool,
    pub session_count: usize,
}

impl PendingProposal {
    pub(super) fn review(&self) -> String {
        self.plan.review()
    }

    pub(super) fn unchanged(&self) -> bool {
        self.plan.unchanged()
    }

    pub(super) fn apply(self) -> Result<String, Error> {
        let result = self.plan.apply()?;
        if history::complete(&self.agent_dir, &self.binding.cwd).is_err() {
            return Ok(format!(
                "{result}\nCould not save the review date. The next /dream may include these sessions."
            ));
        }
        Ok(result)
    }
}

enum Completion {
    Proposed(PendingProposal),
    Failed(String),
}

struct Job {
    binding: Binding,
    cancel: provider::Cancellation,
    handle: JoinHandle<Completion>,
}

#[derive(Default)]
struct State {
    jobs: HashMap<PathBuf, Job>,
    pending: HashMap<PathBuf, PendingProposal>,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
static STOP_GATE: OnceLock<Mutex<()>> = OnceLock::new();

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::default()))
}

pub(super) fn start(task: Task) -> Result<(), Error> {
    let key = task.binding.key();
    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    can_start(&state, &key).map_err(|message| -> Error { message.into() })?;
    let cancel = provider::Cancellation::default();
    let worker_cancel = cancel.clone();
    let binding = task.binding.clone();
    let handle = thread::Builder::new()
        .name("freepi-dream-review".into())
        .spawn(move || run_task(task, worker_cancel))?;
    state.jobs.insert(
        key,
        Job {
            binding,
            cancel,
            handle,
        },
    );
    Ok(())
}

fn can_start(state: &State, key: &PathBuf) -> Result<(), &'static str> {
    if state.jobs.contains_key(key) || state.pending.contains_key(key) {
        return Err("A /dream review is already running or waiting in this folder.");
    }
    if state.jobs.len() >= MAX_JOBS {
        return Err("Too many /dream reviews are running. Wait for one to finish.");
    }
    Ok(())
}

fn run_task(task: Task, cancel: provider::Cancellation) -> Completion {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let options = provider::RequestOptions {
            message_start: None,
            observer: None,
            output_limit: task.output_limit,
            block_images: true,
            cache_retention: Some("none"),
            cache_session: None,
            sdk_hooks: None,
            request_metadata: None,
        };
        let mut sink = Events::new(false);
        sink.cancel = cancel;
        let (response, reason) = provider::complete(
            &task.connection,
            &task.messages,
            &Value::new_array(),
            &options,
            &mut Stream::default(),
            &mut sink,
        )
        .map_err(|error| error.to_string())?;
        if !matches!(reason.as_str(), "stop" | "end") || !response["tool_calls"].is_empty() {
            return Err("FreePi did not finish the review. No files changed.".to_owned());
        }
        match task
            .snapshot
            .propose(response["content"].as_str().unwrap_or_default())
        {
            Ok(plan) => Ok(PendingProposal {
                binding: task.binding,
                plan,
                agent_dir: task.agent_dir,
                dry_run: task.dry_run,
                session_count: task.session_count,
            }),
            Err(_) => Err("The proposal failed validation. No files changed. Run /dream again to request another review; it will ask before using credits.".to_owned()),
        }
    }));

    match result {
        Ok(Ok(proposal)) => Completion::Proposed(proposal),
        Ok(Err(error)) => Completion::Failed(safe_error(&error)),
        Err(_) => Completion::Failed("The background /dream review stopped unexpectedly.".into()),
    }
}

fn safe_error(error: &str) -> String {
    let text = crate::interactive::strip_ansi_and_controls(error, false);
    let text = crate::freepi::import::redact(&text);
    let text = crate::secret_command::redact(&text).unwrap_or(text);
    text.chars().take(600).collect()
}

pub(super) fn active() -> bool {
    let state = state().lock().unwrap_or_else(|e| e.into_inner());
    !state.jobs.is_empty()
}

pub(super) fn ready() -> bool {
    let state = state().lock().unwrap_or_else(|e| e.into_inner());
    state.jobs.values().any(|job| job.handle.is_finished())
}

pub(super) fn status(binding: &Binding) -> Option<&'static str> {
    let state = state().lock().unwrap_or_else(|e| e.into_inner());
    let key = binding.key();
    if let Some(job) = state.jobs.get(&key) {
        if job.binding != *binding {
            return None;
        }
        return Some(if job.handle.is_finished() {
            "ready"
        } else {
            "running"
        });
    }
    state
        .pending
        .get(&key)
        .filter(|proposal| proposal.binding == *binding)
        .map(|_| "pending")
}

pub(super) fn invalidate_stale(binding: &Binding) {
    let key = binding.key();
    let stale = {
        let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
        if state
            .pending
            .get(&key)
            .is_some_and(|proposal| proposal.binding != *binding)
        {
            state.pending.remove(&key);
        }
        if state
            .jobs
            .get(&key)
            .is_some_and(|job| job.binding != *binding)
        {
            state.jobs.remove(&key)
        } else {
            None
        }
    };
    if let Some(job) = stale {
        job.cancel.abort();
        let _ = job.handle.join();
    }
}

pub(super) fn take_completed(binding: &Binding) -> Option<Result<PendingProposal, String>> {
    let key = binding.key();
    let detached = {
        let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
        let job = state.jobs.get(&key)?;
        if job.binding != *binding {
            let job = state.jobs.remove(&key)?;
            Some((Some(job.cancel), job.handle))
        } else if job.handle.is_finished() {
            let job = state.jobs.remove(&key)?;
            Some((None, job.handle))
        } else {
            None
        }
    }?;
    let (cancel, handle) = detached;
    if let Some(cancel) = cancel {
        cancel.abort();
        let _ = handle.join();
        return None;
    }
    let completion = handle.join().ok()?;
    match completion {
        Completion::Proposed(proposal) => Some(Ok(proposal)),
        Completion::Failed(error) => Some(Err(error)),
    }
}

pub(super) fn hold(proposal: PendingProposal) -> Result<(), Error> {
    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    let key = proposal.binding.key();
    if state.pending.contains_key(&key) || state.jobs.contains_key(&key) {
        return Err("A /dream proposal is already waiting in this folder.".into());
    }
    state.pending.insert(key, proposal);
    Ok(())
}

pub(super) fn take_pending(binding: &Binding) -> Option<PendingProposal> {
    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    let key = binding.key();
    if !state
        .pending
        .get(&key)
        .is_some_and(|proposal| proposal.binding == *binding)
    {
        return None;
    }
    state.pending.remove(&key)
}

pub(super) fn discard(binding: &Binding) -> bool {
    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    let key = binding.key();
    if !state
        .pending
        .get(&key)
        .is_some_and(|proposal| proposal.binding == *binding)
    {
        return false;
    }
    state.pending.remove(&key);
    true
}

pub(super) fn cancel(binding: &Binding) -> bool {
    let job = state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .jobs
        .remove(&binding.key());
    let Some(job) = job else {
        return false;
    };
    job.cancel.abort();
    let _ = job.handle.join();
    true
}

/// Cancel workers and clear staged or pending results. Called on account and
/// session changes as well as process shutdown.
pub(super) fn stop() {
    let _gate = STOP_GATE
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (cancellations, handles) = {
        let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
        state.pending.clear();
        let mut cancellations = Vec::new();
        let mut handles = Vec::new();
        for (_, job) in state.jobs.drain() {
            cancellations.push(job.cancel);
            handles.push(job.handle);
        }
        (cancellations, handles)
    };
    for cancel in cancellations {
        cancel.abort();
    }
    let current = thread::current().id();
    for handle in handles {
        if handle.thread().id() != current {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Binding, Completion, Job, PendingProposal, cancel, hold, invalidate_stale, state, status,
    };
    use crate::freepi::dream::tree::Snapshot;
    use json::object;
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::{Mutex, OnceLock},
        thread,
        time::{Duration, Instant},
    };

    struct TempRoot(PathBuf);

    impl TempRoot {
        fn new() -> Self {
            let path = std::env::temp_dir().join(crate::session::uuid().unwrap());
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn test_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(())).lock().unwrap()
    }

    fn proposal(root: &Path) -> (Binding, PendingProposal, PathBuf) {
        let project = root.join("project");
        let agent = root.join("agent");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&agent).unwrap();
        let snapshot = Snapshot::read(&project, &agent).unwrap();
        let raw = object! {
            keepBase: false,
            summary: "Record a repeated workflow correction.",
            changes: [{
                scope: "project",
                path: "AGENTS.md",
                action: "add",
                summary: "Record the workflow correction.",
                reason: "The user repeated this correction in recent sessions."
            }],
            edits: [{
                scope: "project",
                path: "AGENTS.md",
                action: "write",
                content: "# Project instructions\n"
            }]
        };
        let plan = snapshot.propose(&raw.dump()).unwrap();
        let binding = Binding {
            cwd: project.clone(),
            session_id: "test-session".into(),
            provider: "free-pi".into(),
            model: "model".into(),
            base: "https://freepi.ai".into(),
            credential_fingerprint: None,
        };
        let pending = PendingProposal {
            binding: binding.clone(),
            plan,
            agent_dir: agent,
            dry_run: false,
            session_count: 1,
        };
        (binding, pending, project.join("AGENTS.md"))
    }

    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    #[test]
    fn controller_stages_worker_result_until_local_apply() {
        use super::{can_start, take_completed, take_pending};

        let _guard = test_lock();
        let root = TempRoot::new();
        let (binding, pending, file) = proposal(&root.0);
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let handle = thread::spawn(move || {
            release_rx.recv().unwrap();
            Completion::Proposed(pending)
        });
        let cancel = crate::provider::Cancellation::default();
        state().lock().unwrap().jobs.insert(
            binding.key(),
            Job {
                binding: binding.clone(),
                cancel,
                handle,
            },
        );
        assert_eq!(status(&binding), Some("running"));
        assert!(super::active());
        assert!(!super::ready());
        assert!(can_start(&state().lock().unwrap(), &binding.key()).is_err());
        release_tx.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while status(&binding) != Some("ready") && Instant::now() < deadline {
            thread::park_timeout(Duration::from_millis(1));
        }
        assert_eq!(status(&binding), Some("ready"));
        assert!(super::ready());
        assert!(!file.exists());
        let Some(Ok(pending)) = take_completed(&binding) else {
            panic!("completed proposal was not collected");
        };
        hold(pending).unwrap();
        assert_eq!(status(&binding), Some("pending"));
        assert!(!super::active());
        assert!(!super::ready());
        let pending = take_pending(&binding).unwrap();
        pending.apply().unwrap();
        assert_eq!(
            fs::read_to_string(file).unwrap(),
            "# Project instructions\n"
        );
    }

    #[test]
    fn controller_rejects_duplicate_pending_proposals() {
        let _guard = test_lock();
        let root = TempRoot::new();
        let (binding, pending, file) = proposal(&root.0);
        hold(pending).unwrap();
        let (_, duplicate, _) = proposal(&root.0);
        assert!(hold(duplicate).is_err());
        assert_eq!(status(&binding), Some("pending"));
        assert!(!file.exists());
        assert!(super::discard(&binding));
        assert!(!file.exists());
    }

    #[test]
    fn controller_drops_pending_proposal_after_session_identity_changes() {
        let _guard = test_lock();
        let root = TempRoot::new();
        let (binding, pending, file) = proposal(&root.0);
        hold(pending).unwrap();
        let mut changed = binding.clone();
        changed.session_id = "new-session".into();
        invalidate_stale(&changed);
        assert_eq!(status(&changed), None);
        assert!(!file.exists());
    }

    #[test]
    fn controller_cancellation_removes_and_reaps_worker() {
        let _guard = test_lock();
        let root = TempRoot::new();
        let (binding, _pending, file) = proposal(&root.0);
        let cancellation = crate::provider::Cancellation::default();
        let worker_cancel = cancellation.clone();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (observed_tx, observed_rx) = std::sync::mpsc::channel();
        let handle = thread::spawn(move || {
            started_tx.send(()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            while !worker_cancel.aborted() && Instant::now() < deadline {
                thread::park_timeout(Duration::from_millis(1));
            }
            observed_tx.send(worker_cancel.aborted()).unwrap();
            Completion::Failed("cancelled".into())
        });
        state().lock().unwrap().jobs.insert(
            binding.key(),
            Job {
                binding: binding.clone(),
                cancel: cancellation,
                handle,
            },
        );
        started_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(cancel(&binding));
        assert!(observed_rx.recv_timeout(Duration::from_secs(1)).unwrap());
        assert_eq!(status(&binding), None);
        assert!(!file.exists());
    }
}
