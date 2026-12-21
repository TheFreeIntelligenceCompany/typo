use json::JsonValue;
use std::{
    fs::OpenOptions,
    io,
    path::{Path, PathBuf},
};

pub(crate) const SECOND_TASK_HINT_TEXT: &str = "Nice start — try a multi-step follow-up next (e.g. fix a bug, add a test, or refactor a file).";
const MARKER_NAME: &str = "second-task-hint-shown";

pub(crate) struct SecondTaskHint {
    agent_dir: PathBuf,
    enabled: bool,
    intro_skipped: bool,
    shown: bool,
}

impl SecondTaskHint {
    pub(crate) fn new(agent_dir: PathBuf, enabled: bool) -> Self {
        let skipped = std::env::var("FREEPI_NO_INTRO").ok();
        Self::with_intro_skipped(agent_dir, enabled, intro_suppressed(skipped.as_deref()))
    }

    fn with_intro_skipped(agent_dir: PathBuf, enabled: bool, intro_skipped: bool) -> Self {
        Self {
            agent_dir,
            enabled,
            intro_skipped,
            shown: false,
        }
    }

    pub(crate) fn after_agent_end(
        &mut self,
        messages: &JsonValue,
        is_freepi: bool,
        terminal: bool,
    ) -> Option<&'static str> {
        if self.shown
            || !eligible(
                messages,
                self.enabled,
                is_freepi,
                terminal,
                self.intro_skipped,
            )
        {
            return None;
        }
        self.shown = true;
        match create_marker(&self.agent_dir) {
            Ok(false) => None,
            Ok(true) | Err(_) => Some(SECOND_TASK_HINT_TEXT),
        }
    }
}

fn eligible(
    messages: &JsonValue,
    enabled: bool,
    is_freepi: bool,
    terminal: bool,
    intro_skipped: bool,
) -> bool {
    enabled
        && is_freepi
        && terminal
        && !intro_skipped
        && messages
            .members()
            .rev()
            .find(|message| message["role"] == "assistant")
            .is_some_and(|message| {
                message["stopReason"] == "stop"
                    && crate::freepi::recovery::silent_reply(message).is_none()
                    && has_visible_content(&message["content"])
            })
}

fn has_visible_content(content: &JsonValue) -> bool {
    let visible = |value: &JsonValue| value.as_str().is_some_and(|text| !text.trim().is_empty());
    if visible(content) {
        return true;
    }
    match content {
        JsonValue::Array(parts) => parts
            .iter()
            .any(|part| part["type"] == "text" && visible(&part["text"])),
        JsonValue::Object(_) => {
            (content["type"] == "text" || content["type"].is_null()) && visible(&content["text"])
        }
        _ => false,
    }
}

fn intro_suppressed(value: Option<&str>) -> bool {
    matches!(value, Some("1" | "true"))
}

fn marker_path(agent_dir: &Path) -> PathBuf {
    agent_dir.join(MARKER_NAME)
}

fn create_marker(agent_dir: &Path) -> io::Result<bool> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(marker_path(agent_dir)) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;
    use std::{
        fs,
        path::PathBuf,
        sync::{Arc, Barrier},
    };

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "typo-second-task-hint-{}",
                crate::session::uuid_v4().unwrap()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn stopped_turn() -> json::JsonValue {
        json::array![object! {role:"assistant", stopReason:"stop", content:"Visible answer"}]
    }

    #[test]
    fn only_a_final_successful_assistant_message_is_eligible() {
        assert!(eligible(&stopped_turn(), true, true, true, false));
        assert!(!eligible(
            &json::array![object! {role:"assistant",stopReason:"toolUse"}],
            true,
            true,
            true,
            false
        ));
        assert!(!eligible(
            &json::array![object! {role:"assistant",stopReason:"aborted"}],
            true,
            true,
            true,
            false
        ));
        assert!(!eligible(
            &json::array![object! {role:"assistant",stopReason:"error"}],
            true,
            true,
            true,
            false
        ));
        assert!(!eligible(
            &json::array![object! {role:"user",stopReason:"stop"}],
            true,
            true,
            true,
            false
        ));
        assert!(!eligible(
            &json::array![
                object! {role:"assistant",stopReason:"stop"},
                object! {role:"assistant",stopReason:"toolUse"}
            ],
            true,
            true,
            true,
            false
        ));
    }

    #[test]
    fn startup_mode_provider_and_intro_gates_are_respected() {
        let turn = stopped_turn();
        assert!(!eligible(&turn, false, true, true, false));
        assert!(!eligible(&turn, true, false, true, false));
        assert!(!eligible(&turn, true, true, false, false));
        assert!(!eligible(&turn, true, true, true, true));
        assert!(intro_suppressed(Some("1")));
        assert!(intro_suppressed(Some("true")));
        assert!(!intro_suppressed(Some("TRUE")));
        assert!(!intro_suppressed(Some("0")));
        assert!(!intro_suppressed(None));
    }

    #[test]
    fn eligibility_requires_nonempty_user_visible_content() {
        let cases = [
            (
                json::object! {role:"assistant",stopReason:"stop",content:""},
                false,
            ),
            (
                json::object! {role:"assistant",stopReason:"stop",content:" \t\n "},
                false,
            ),
            (
                json::object! {role:"assistant",stopReason:"stop",content:[]},
                false,
            ),
            (
                json::object! {role:"assistant",stopReason:"stop",content:[{type:"text",text:"  "}]},
                false,
            ),
            (
                json::object! {role:"assistant",stopReason:"stop",content:[{type:"thinking",thinking:"internal reasoning"}]},
                false,
            ),
            (
                json::object! {role:"assistant",stopReason:"stop",content:"Visible answer"},
                true,
            ),
            (
                json::object! {role:"assistant",stopReason:"stop",content:{type:"text",text:"Visible answer"}},
                true,
            ),
            (
                json::object! {role:"assistant",stopReason:"stop",content:[{type:"thinking",thinking:"reasoning"},{type:"text",text:"Visible answer"}]},
                true,
            ),
        ];

        for (message, expected) in cases {
            assert_eq!(
                eligible(&json::array![message.clone()], true, true, true, false),
                expected,
                "unexpected hint eligibility for assistant content shape: {}",
                message["content"]
            );
        }
    }

    #[test]
    fn empty_turn_does_not_consume_the_hint_before_a_visible_answer() {
        let dir = TempDir::new();
        let mut hint = SecondTaskHint::with_intro_skipped(dir.0.clone(), true, false);

        assert_eq!(
            hint.after_agent_end(
                &json::array![json::object! {role:"assistant",stopReason:"stop",content:[{type:"text",text:" \n "}]}],
                true,
                true
            ),
            None
        );
        assert!(!marker_path(&dir.0).exists());
        assert_eq!(
            hint.after_agent_end(
                &json::array![json::object! {role:"assistant",stopReason:"stop",content:[{type:"text",text:"Visible answer"}]}],
                true,
                true
            ),
            Some(SECOND_TASK_HINT_TEXT)
        );
        assert!(marker_path(&dir.0).is_file());
    }

    #[test]
    fn marker_is_atomic_private_and_never_overwrites_an_existing_file() {
        let dir = TempDir::new();
        assert!(create_marker(&dir.0).unwrap());
        let marker = marker_path(&dir.0);
        #[cfg(unix)]
        assert_eq!(
            std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&marker).unwrap().permissions())
                & 0o777,
            0o600
        );

        fs::write(&marker, "preserve existing marker").unwrap();
        assert!(!create_marker(&dir.0).unwrap());
        assert_eq!(
            fs::read_to_string(marker).unwrap(),
            "preserve existing marker"
        );

        let mut later_process = SecondTaskHint::with_intro_skipped(dir.0.clone(), true, false);
        assert_eq!(
            later_process.after_agent_end(&stopped_turn(), true, true),
            None
        );
    }

    #[cfg(unix)]
    #[test]
    fn marker_symlink_is_not_followed_or_replaced() {
        use std::os::unix::fs::symlink;

        let dir = TempDir::new();
        let target = dir.0.join("target");
        let marker = marker_path(&dir.0);
        fs::write(&target, "untouched").unwrap();
        symlink(&target, &marker).unwrap();

        assert!(!create_marker(&dir.0).unwrap());
        assert!(
            fs::symlink_metadata(&marker)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read_to_string(target).unwrap(), "untouched");
    }

    #[test]
    fn filesystem_failure_does_not_interrupt_or_repeat_the_notice() {
        let dir = TempDir::new();
        let not_a_directory = dir.0.join("file");
        fs::write(&not_a_directory, "existing data").unwrap();
        let mut hint = SecondTaskHint::with_intro_skipped(not_a_directory.clone(), true, false);

        assert_eq!(
            hint.after_agent_end(&stopped_turn(), true, true),
            Some(SECOND_TASK_HINT_TEXT)
        );
        assert_eq!(hint.after_agent_end(&stopped_turn(), true, true), None);
        assert_eq!(
            fs::read_to_string(not_a_directory).unwrap(),
            "existing data"
        );
    }

    #[test]
    fn hint_marks_and_notifies_only_the_first_completed_turn() {
        let dir = TempDir::new();
        let mut hint = SecondTaskHint::with_intro_skipped(dir.0.clone(), true, false);

        assert_eq!(
            hint.after_agent_end(
                &json::array![object! {role:"assistant",stopReason:"toolUse"}],
                true,
                true
            ),
            None
        );
        assert_eq!(
            hint.after_agent_end(&stopped_turn(), true, true),
            Some(SECOND_TASK_HINT_TEXT)
        );
        assert!(marker_path(&dir.0).is_file());
        assert_eq!(hint.after_agent_end(&stopped_turn(), true, true), None);
    }

    #[test]
    fn concurrent_first_turns_create_only_one_marker_and_notice() {
        let dir = TempDir::new();
        let barrier = Arc::new(Barrier::new(2));
        let notices = std::thread::scope(|scope| {
            let threads = (0..2)
                .map(|_| {
                    let barrier = barrier.clone();
                    let path = dir.0.clone();
                    scope.spawn(move || {
                        let mut hint = SecondTaskHint::with_intro_skipped(path, true, false);
                        barrier.wait();
                        hint.after_agent_end(&stopped_turn(), true, true).is_some()
                    })
                })
                .collect::<Vec<_>>();
            threads
                .into_iter()
                .map(|thread| thread.join().unwrap())
                .filter(|shown| *shown)
                .count()
        });
        assert_eq!(notices, 1);
    }
}
