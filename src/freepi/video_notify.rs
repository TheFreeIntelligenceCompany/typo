//! Bounded background completion workers for accepted FreePi video jobs.

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;

    #[test]
    fn only_accepted_background_results_are_followed() {
        let accepted = object! { details: { ok: true, background: true, job_id: JOB_ID } };
        let foreground = object! { details: { ok: true, background: false, job_id: JOB_ID } };
        let unsafe_id = object! { details: { ok: true, background: true, job_id: "../file" } };
        assert!(accepted_background(&accepted));
        assert!(!accepted_background(&foreground));
        assert!(!accepted_background(&unsafe_id));
    }

    #[test]
    fn worker_and_notice_limits_are_bounded() {
        assert!(has_capacity(0, 0));
        assert!(has_capacity(MAX_WORKERS - 1, 0));
        assert!(!has_capacity(MAX_WORKERS, 0));
        assert!(has_capacity(0, MAX_OUTSTANDING - 1));
        assert!(!has_capacity(0, MAX_OUTSTANDING));
    }

    #[test]
    fn spawn_failure_keeps_a_manual_resume_action() {
        let mut result = object! {
            content: [{ type: "text", text: "Video render started." }],
            details: { ok: true, background: true, pending: true, job_id: JOB_ID }
        };
        clear_background(&mut result, JOB_ID, "No worker slot is available.");
        assert_eq!(result["details"]["background"], false);
        assert_eq!(result["details"]["job_id"], JOB_ID);
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains(JOB_ID)
        );
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("resume_video")
        );
    }

    #[test]
    fn stopping_workers_says_which_paid_jobs_are_unfinished() {
        state().lock().unwrap().workers.push(Worker {
            id: u64::MAX,
            cancel: Default::default(),
            handle: None,
            completed: false,
            cwd: PathBuf::from("project"),
            job_id: JOB_ID.into(),
            base: "https://example.invalid".into(),
            token_fingerprint: [0; 32],
        });
        stop();
        let notices = std::mem::take(&mut state().lock().unwrap().notices);
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].job_id, JOB_ID);
        assert!(notices[0].result["content"][0]["text"].as_str().unwrap().contains("resume_video"));
    }

    const JOB_ID: &str = "f47ac10b-58cc-4372-a567-0e02b2c3d479";
}

use json::{JsonValue as Value, object};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    thread::{self, JoinHandle},
};

const MAX_WORKERS: usize = 2;
const MAX_OUTSTANDING: usize = 32;

struct Notice {
    cwd: PathBuf,
    job_id: String,
    result: Value,
    base: String,
    token_fingerprint: [u8; 32],
}

struct Worker {
    id: u64,
    cancel: crate::provider::Cancellation,
    handle: Option<JoinHandle<()>>,
    completed: bool,
    cwd: PathBuf,
    job_id: String,
    base: String,
    token_fingerprint: [u8; 32],
}

#[derive(Default)]
struct State {
    epoch: u64,
    next_worker_id: u64,
    stopping: bool,
    workers: Vec<Worker>,
    notices: VecDeque<Notice>,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
static STOP_GATE: OnceLock<Mutex<()>> = OnceLock::new();

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::default()))
}

/// Attach a worker to an accepted background create_video result. If no bounded
/// slot is available, keep the paid job id in the visible result for manual resume.
pub(crate) fn follow(cwd: &Path, base: String, jwt: String, args: &Value, result: &mut Value) {
    if !accepted_background(result) {
        return;
    }
    let job_id = result["details"]["job_id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    if !credential_matches(&base, &jwt) {
        clear_background(
            result,
            &job_id,
            "The FreePi account changed before the resume worker started.",
        );
        return;
    }

    let mut resume_args = object! { job_id: job_id.as_str(), wait: true };
    if let Some(name) = args["name"].as_str().or_else(|| args["subject"].as_str()) {
        if name.chars().count() <= 60 {
            resume_args["name"] = name.into();
        }
    }
    let cwd = cwd.to_path_buf();
    let fingerprint = fingerprint(&jwt);
    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    reap_finished(&mut state);
    // Count join handles until they are reaped so the per-process list stays
    // bounded even during rapid completions.
    let active_workers = state.workers.len();
    if state.stopping || !has_capacity(active_workers, state.notices.len()) {
        clear_background(
            result,
            &job_id,
            if state.stopping {
                "Video background workers are stopping."
            } else {
                "No FreePi video background slot is available."
            },
        );
        return;
    }
    let id = state.next_worker_id;
    state.next_worker_id = state.next_worker_id.wrapping_add(1);
    let epoch = state.epoch;
    let cancel = crate::provider::Cancellation::default();
    let worker_cancel = cancel.clone();
    let worker_base = base.clone();
    let worker_jwt = jwt.clone();
    let worker_args = resume_args.clone();
    let worker_cwd = cwd.clone();
    let worker_fingerprint = fingerprint;
    let handle = match thread::Builder::new()
        .name("freepi-video-resume".into())
        .spawn(move || {
            background_worker(
                id,
                epoch,
                worker_cwd,
                worker_base,
                worker_jwt,
                worker_fingerprint,
                worker_args,
                worker_cancel,
            );
        }) {
        Ok(handle) => handle,
        Err(error) => {
            clear_background(
                result,
                &job_id,
                &format!("Could not start the video background worker: {error}."),
            );
            return;
        }
    };
    state.workers.push(Worker {
        id,
        cancel,
        handle: Some(handle),
        completed: false,
        cwd,
        job_id,
        base,
        token_fingerprint: fingerprint,
    });
}

/// Whether a video worker is running or an undelivered completion is staged.
pub(crate) fn active() -> bool {
    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    reap_finished(&mut state);
    state.workers.iter().any(|w| !w.completed) || !state.notices.is_empty()
}

/// Drain saved video results for the editor's user-facing renderer.
/// Notices are filtered against the currently signed-in token to prevent a
/// completed job from one account appearing after credentials switch.
pub(crate) fn drain() -> Vec<(PathBuf, String, Value)> {
    let notices = {
        let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
        reap_finished(&mut state);
        std::mem::take(&mut state.notices)
    };
    notices
        .into_iter()
        .filter(|notice| credential_fingerprint(&notice.base) == Some(notice.token_fingerprint))
        .map(|notice| (notice.cwd, notice.job_id, notice.result))
        .collect()
}

/// Cancel and join all video workers. Each unfinished paid job leaves a notice
/// naming it; `drain` drops that notice if the account has changed, as on logout.
pub(crate) fn stop() {
    let _stop_guard = STOP_GATE
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (cancellations, handles) = {
        let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
        state.stopping = true;
        state.epoch = state.epoch.wrapping_add(1);
        let unfinished = state
            .workers
            .iter()
            .filter(|w| !w.completed)
            .map(|w| Notice {
                cwd: w.cwd.clone(),
                job_id: w.job_id.clone(),
                result: failure_result(
                    "Typo stopped following this video.",
                    &w.job_id.as_str().into(),
                ),
                base: w.base.clone(),
                token_fingerprint: w.token_fingerprint,
            })
            .collect::<Vec<_>>();
        state.notices.extend(unfinished);
        let cancellations = state
            .workers
            .iter()
            .map(|w| w.cancel.clone())
            .collect::<Vec<_>>();
        let handles = state
            .workers
            .iter_mut()
            .filter_map(|w| w.handle.take())
            .collect::<Vec<_>>();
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
    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    state.workers.clear();
    state.stopping = false;
    drop(state);
    crate::freepi::bump_ui_revision();
}

fn background_worker(
    id: u64,
    epoch: u64,
    cwd: PathBuf,
    base: String,
    jwt: String,
    token_fingerprint: [u8; 32],
    args: Value,
    cancel: crate::provider::Cancellation,
) {
    if cancel.aborted() || credential_fingerprint(&base) != Some(token_fingerprint) {
        finish_worker(id, epoch, None);
        return;
    }
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::freepi::video::execute("resume_video", &args, &cwd, &base, &jwt, &cancel, None)
    }));
    let mut result = match outcome {
        Ok(Ok(result)) => result,
        Ok(Err(error)) => failure_result(&error.to_string(), &args["job_id"]),
        Err(_) => failure_result(
            "Background video resume failed unexpectedly.",
            &args["job_id"],
        ),
    };
    if cancel.aborted() || credential_fingerprint(&base) != Some(token_fingerprint) {
        finish_worker(id, epoch, None);
        return;
    }
    if result["details"]["job_id"].is_null() {
        result["details"]["job_id"] = args["job_id"].clone();
    }
    finish_worker(
        id,
        epoch,
        Some(Notice {
            cwd,
            job_id: args["job_id"].as_str().unwrap_or_default().to_owned(),
            result,
            base,
            token_fingerprint,
        }),
    );
}

fn finish_worker(id: u64, epoch: u64, notice: Option<Notice>) {
    let staged = {
        let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
        let same_epoch = state.epoch == epoch && !state.stopping;
        if let Some(worker) = state.workers.iter_mut().find(|w| w.id == id) {
            worker.completed = true;
        }
        if same_epoch
            && let Some(notice) = notice
            && state.notices.len() < MAX_OUTSTANDING
        {
            state.notices.push_back(notice);
            true
        } else {
            false
        }
    };
    if staged {
        crate::freepi::bump_ui_revision();
    }
}

fn reap_finished(state: &mut State) {
    let mut index = 0;
    while index < state.workers.len() {
        let finished = state.workers[index]
            .handle
            .as_ref()
            .is_some_and(JoinHandle::is_finished);
        if finished {
            let mut worker = state.workers.remove(index);
            if let Some(handle) = worker.handle.take() {
                let _ = handle.join();
            }
        } else {
            index += 1;
        }
    }
}

fn credential_matches(base: &str, jwt: &str) -> bool {
    credential_fingerprint(base) == Some(fingerprint(jwt))
}

pub(super) fn credential_fingerprint(base: &str) -> Option<[u8; 32]> {
    if crate::freepi::base_url() != base {
        return None;
    }
    let dir = crate::resources::agent_dir().ok()?;
    let credential = crate::freepi::credentials::load_credential(&dir, base)?;
    Some(fingerprint(&credential.token))
}

fn fingerprint(jwt: &str) -> [u8; 32] {
    Sha256::digest(jwt.as_bytes()).into()
}

fn accepted_background(result: &Value) -> bool {
    result["details"]["ok"] == true
        && result["details"]["background"] == true
        && result["details"]["job_id"]
            .as_str()
            .is_some_and(safe_job_id)
}

fn safe_job_id(id: &str) -> bool {
    if id.len() != 36 {
        return false;
    }
    id.bytes().enumerate().all(|(index, byte)| match index {
        8 | 13 | 18 | 23 => byte == b'-',
        _ => byte.is_ascii_hexdigit(),
    })
}

fn has_capacity(active_workers: usize, staged_notices: usize) -> bool {
    active_workers < MAX_WORKERS && active_workers.saturating_add(staged_notices) < MAX_OUTSTANDING
}

fn clear_background(result: &mut Value, job_id: &str, reason: &str) {
    result["details"]["background"] = false.into();
    result["details"]["pending"] = true.into();
    if !job_id.is_empty() {
        result["details"]["job_id"] = job_id.into();
    }
    let existing = result["content"][0]["text"].as_str().unwrap_or_default();
    result["content"][0]["text"] = format!(
        "{existing}\n{reason} The paid job is {job_id}; call resume_video with this job_id later."
    )
    .into();
}

fn failure_result(message: &str, job_id: &Value) -> Value {
    let id = job_id.as_str().unwrap_or_default();
    let text = if id.is_empty() {
        format!("{message} Call resume_video with the paid job id if you have it.")
    } else {
        format!("{message} The paid job is {id}; call resume_video with this job_id later.")
    };
    let mut details = object! { ok: false, pending: true };
    if !id.is_empty() {
        details["job_id"] = id.into();
    }
    object! { content: [{ type: "text", text: text.as_str() }], details: details }
}
