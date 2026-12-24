//! A single local checkpoint opportunity after an interactive turn.
use crate::{agent::Agent, session};
use json::JsonValue as Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Window {
    due: u64,
    expires: u64,
}

impl Window {
    fn new(started: u64, ttl: u64) -> Option<Self> {
        let wait = crate::cache_warmer::delay(ttl)?;
        Some(Self {
            due: started.checked_add(wait)?,
            expires: started.checked_add(ttl)?,
        })
    }

    pub(crate) fn expired(self, now: u64) -> bool {
        now > self.expires.saturating_sub(10_000)
    }

    pub(crate) fn ready(self, now: u64, quiet_ms: u64) -> bool {
        now >= self.due && !self.expired(now) && quiet_ms >= 60_000
    }
}

#[derive(PartialEq)]
pub(crate) struct Plan {
    pub window: Window,
    path: std::path::PathBuf,
    leaf: Value,
}

impl Plan {
    pub fn for_turn(agent: &Agent) -> Option<Self> {
        if !agent.settings.idle_compaction
            || !agent.settings.auto_compaction.get()
            || agent.freehand.enabled
        {
            return None;
        }
        let session = agent.session.as_ref()?;
        if session.path.as_os_str().is_empty() {
            return None;
        }
        let conn = agent.connection.as_ref()?;
        let entry = session.branch_entries().find(|e| {
            matches!(
                e["type"].as_str(),
                Some("compaction" | "message" | "context_edit" | "branch_summary")
            )
        })?;
        let m = &entry["message"];
        if m["role"] != "assistant"
            || m["stopReason"] != "stop"
            || m["provider"] != conn.provider.as_str()
            || m["model"] != conn.model.as_str()
            || !has_cache(&m["usage"])
        {
            return None;
        }
        if agent.settings.cache_warming_mode == "idle" && !server_reports(m, &conn.descriptor) {
            return None;
        }
        let window = turn_window(m, &conn.descriptor)?;
        if window.expired(session::millis()) {
            return None;
        }
        Some(Self {
            window,
            path: session.path.clone(),
            leaf: session.leaf_id().clone(),
        })
    }
}

/// Whether the FreePi server behind this turn sends cache reports. Idle warming never runs on
/// FreePi, so it cannot conflict with the checkpoint there; everywhere else it still turns this off.
fn server_reports(message: &Value, descriptor: &Value) -> bool {
    message.has_key("cacheSeconds") || descriptor["freepiCacheReports"] == true
}

/// Counted from the attempt that was served, or from the turn's start when that is not recorded.
fn turn_window(message: &Value, descriptor: &Value) -> Option<Window> {
    let sent = message["cacheSentAt"]
        .as_u64()
        .or_else(|| message["timestamp"].as_u64())?;
    Window::new(sent, turn_lifetime(message, descriptor))
}

/// The reply's own cache report wins over the catalog: FreePi can serve one model from places
/// with different lifetimes. A report of 0 (no known expiry), or no report from a server that
/// sends them, means unknown and is not replaced by the default.
fn turn_lifetime(message: &Value, descriptor: &Value) -> u64 {
    match message["cacheSeconds"].as_u64() {
        Some(seconds) => seconds.saturating_mul(1000),
        None if descriptor["freepiCacheReports"] == true => 0,
        None => crate::cache_warmer::lifetime(descriptor),
    }
}

fn has_cache(usage: &Value) -> bool {
    ["cacheRead", "cacheWrite"]
        .iter()
        .any(|k| usage[*k].as_u64().unwrap_or(0) > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Run with a genuinely isolated agent home. The real session writer and
    // loader must agree on the projection, even after a failed save.
    #[test]
    fn idle_session_reopens_with_the_checkpoint_and_the_recent_turn() {
        use std::{env, fs, process::Command};
        const CHILD: &str = "TYPO_IDLE_SESSION_TEST_CHILD";
        if env::var_os(CHILD).is_none() {
            let root = env::temp_dir().join(session::uuid_v4().unwrap());
            fs::create_dir(&root).unwrap();
            let status = Command::new(env::current_exe().unwrap())
                .current_dir(&root)
                .env_clear()
                .env("HOME", &root)
                .env("PATH", env::var_os("PATH").unwrap_or_default())
                .env("TYPO_AGENT_DIR", &root)
                .env(CHILD, &root)
                .args(["--exact", "idle_compaction::tests::idle_session_reopens_with_the_checkpoint_and_the_recent_turn"])
                .status().unwrap();
            fs::remove_dir_all(root).unwrap();
            assert!(status.success());
            return;
        }
        let root = env::current_dir().unwrap().canonicalize().unwrap();
        assert_eq!(
            root,
            std::path::PathBuf::from(env::var_os(CHILD).unwrap())
                .canonicalize()
                .unwrap()
        );
        assert_eq!(
            root,
            crate::resources::agent_dir()
                .unwrap()
                .canonicalize()
                .unwrap()
        );
        assert!(root.read_dir().unwrap().next().is_none());
        fs::write(
            root.join("settings.json"),
            r#"{"compaction":{"keepRecentTokens":1}}"#,
        )
        .unwrap();
        let path = root.join("session.jsonl");
        let mut session = session::Session::fresh(None, &root, None, Some(path.clone())).unwrap();
        let old = "Earlier request for a detailed review. ".repeat(3500);
        session
            .record(&json::object! {role:"user", content:old})
            .unwrap();
        session
            .record(&json::object! {role:"user", content:"Keep the final request"})
            .unwrap();
        let args = crate::Args {
            offline: true,
            no_extensions: true,
            ..Default::default()
        };
        // Reloading fills the persisted history consumed by Agent::load.
        let session = session::Session::load(path.clone()).unwrap();
        let mut agent = Agent::load(&args, Some(session)).unwrap();
        assert!(agent.settings.idle_compaction);
        let sink = crate::events::Events::new(false);
        let before = agent.messages_snapshot();
        let original = fs::read(&path).unwrap();
        // A file in place of the handoffs directory blocks the real save.
        let blocker = root.join("handoffs");
        fs::write(&blocker, "occupied").unwrap();
        assert!(agent.compact_idle(&sink).is_err());
        assert_eq!(agent.messages_snapshot(), before);
        assert_eq!(fs::read(&path).unwrap(), original);
        fs::remove_file(blocker).unwrap();
        let log = agent.compact_idle(&sink).unwrap().unwrap();
        assert!(
            fs::read_to_string(&log)
                .unwrap()
                .contains("Keep the final request")
        );
        assert!(agent.messages_snapshot().dump().len() < before.dump().len());
        let reopened = session::Session::load(path).unwrap();
        let checkpoint = reopened.transcript.last().unwrap();
        assert_eq!(checkpoint["type"], "compaction");
        assert_eq!(checkpoint["details"]["workDocument"], log.as_str());
        let messages = reopened.projected_messages().unwrap();
        let filename = std::path::Path::new(&log)
            .file_name()
            .unwrap()
            .to_str()
            .unwrap();
        assert!(
            messages
                .iter()
                .any(|m| m["summary"].as_str().is_some_and(|s| s.contains(filename)))
        );
        assert_eq!(
            messages.last().unwrap()["content"],
            "Keep the final request"
        );
        assert!(agent.compact_idle(&sink).unwrap().is_none());
    }

    #[test]
    fn work_documents_are_private_and_never_replace_an_earlier_checkpoint() {
        let root = std::env::temp_dir().join(session::uuid_v4().unwrap());
        let first = save(&root, "First checkpoint").unwrap();
        let second = save(&root, "Second checkpoint").unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "First checkpoint");
        assert_eq!(
            std::fs::read_to_string(&second).unwrap(),
            "Second checkpoint"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                first.metadata().unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert!(save(&first, "Cannot write here").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_reply_cache_report_wins_over_the_catalog_default() {
        let mut descriptor = json::object! {promptCache:{short:3600}};
        let due = |message: Value, descriptor: &Value| {
            let mut message = message;
            message["timestamp"] = 0.into();
            turn_window(&message, descriptor).map(|w| w.due)
        };
        assert!(!server_reports(&json::object! {}, &descriptor));
        assert!(server_reports(&json::object! {cacheSeconds:0}, &descriptor));
        // Personal providers and older FreePi servers send no reports: the model default applies.
        assert_eq!(due(json::object! {}, &descriptor), Some(3_240_000));
        descriptor["freepiCacheReports"] = true.into();
        assert_eq!(
            due(json::object! {cacheSeconds:300}, &descriptor),
            Some(270_000)
        );
        // A retry sent a minute later starts the lifetime a minute later.
        assert_eq!(
            due(
                json::object! {cacheSeconds:300, cacheSentAt:60_000},
                &descriptor
            ),
            Some(330_000)
        );
        assert_eq!(due(json::object! {cacheSeconds:0}, &descriptor), None);
        assert_eq!(due(json::object! {}, &descriptor), None);
    }

    #[test]
    fn idle_window_requires_inactivity_and_skips_expired_or_unknown_cache() {
        let window = Window::new(1000, 300_000).unwrap();
        assert!(!window.ready(270_999, 200_000));
        assert!(!window.ready(271_000, 59_999));
        assert!(window.ready(271_000, 60_000));
        assert!(window.ready(291_000, 60_000));
        assert!(!window.ready(291_001, 60_000));
        assert!(!window.ready(301_000, 300_000));
        assert_eq!(Window::new(0, 3_600_000).unwrap().due, 3_240_000);
        assert!(Window::new(0, 0).is_none());
        assert!(Window::new(u64::MAX, 300_000).is_none());
        assert!(!has_cache(&json::object! {input:100000,cacheRead:0}));
        assert!(has_cache(&json::object! {cacheWrite:1024}));
        assert!(has_cache(&json::object! {cacheRead:1024}));
    }
}

pub(crate) fn save(
    agent_dir: &std::path::Path,
    document: &str,
) -> Result<std::path::PathBuf, crate::Error> {
    let directory = agent_dir.join("handoffs");
    std::fs::create_dir_all(&directory)?;
    let path = directory.join(format!("{}-{}.md", session::millis(), session::uuid_v4()?));
    crate::fsutil::write_private(&path, document.as_bytes())?;
    Ok(path)
}
