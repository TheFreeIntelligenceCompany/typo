//! Config hooks: shell commands that run at fixed points of a session.
//!
//! They are configured under `hooks` in `settings.json` (global, and the project's
//! `.pi/settings.json` when the project is trusted) in the same shape Claude Code uses, so
//! existing hooks carry over:
//!
//! ```json
//! { "hooks": { "PreToolUse": [
//!   { "matcher": "bash|write", "hooks": [ { "type": "command", "command": "./check.sh", "timeout": 10 } ] }
//! ] } }
//! ```
//!
//! Each command gets one JSON object on standard input and answers with its exit code
//! (0 continue, 2 block with stderr as the reason, anything else a non-blocking warning)
//! and optionally a JSON object on standard output. Commands for one event run in parallel.
use json::{JsonValue as Value, object};
use regex_lite::Regex;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_OUTPUT: usize = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Event {
    SessionStart,
    SessionEnd,
    UserPromptSubmit,
    PreToolUse,
    PostToolUse,
    Stop,
    Notification,
}

impl Event {
    pub(crate) const ALL: [Event; 7] = [
        Event::SessionStart,
        Event::SessionEnd,
        Event::UserPromptSubmit,
        Event::PreToolUse,
        Event::PostToolUse,
        Event::Stop,
        Event::Notification,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Event::SessionStart => "SessionStart",
            Event::SessionEnd => "SessionEnd",
            Event::UserPromptSubmit => "UserPromptSubmit",
            Event::PreToolUse => "PreToolUse",
            Event::PostToolUse => "PostToolUse",
            Event::Stop => "Stop",
            Event::Notification => "Notification",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|event| event.name() == name)
    }

    /// Plain standard output from these events is added to the model's context.
    fn text_is_context(self) -> bool {
        matches!(self, Event::SessionStart | Event::UserPromptSubmit)
    }
}

#[derive(Clone)]
struct Entry {
    matcher: Option<Regex>,
    /// The matcher as written, for display.
    pattern: String,
    command: String,
    timeout: Duration,
    project: bool,
}

#[derive(Default, Clone)]
pub(crate) struct Hooks {
    entries: HashMap<Event, Vec<Entry>>,
    pub(crate) warnings: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Permission {
    Allow,
    Ask,
    Deny,
}

/// What the commands for one event decided, merged.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Outcome {
    /// The action is refused (exit 2, `decision: "block"`, or a `deny`). For `Stop` it means keep going.
    pub block: Option<String>,
    /// `PreToolUse`: skip, force, or refuse the permission prompt.
    pub permission: Option<Permission>,
    /// Text to add to the model's context.
    pub context: Vec<String>,
    /// `PreToolUse`: replace the tool's arguments.
    pub updated_input: Option<Value>,
    /// Non-blocking messages for the user.
    pub notices: Vec<String>,
}

pub(crate) struct Input<'a> {
    pub event: Event,
    pub session_id: &'a str,
    pub transcript_path: Option<&'a Path>,
    pub cwd: &'a Path,
    pub project_dir: &'a Path,
    /// What a `matcher` is tested against: the tool name, the session start source, the notification type.
    pub target: Option<&'a str>,
    /// Event-specific fields merged into the JSON the commands receive.
    pub fields: Value,
    /// Aborting it kills the hooks that are running. None when Typo closes: `SessionEnd` finishes.
    pub cancel: Option<&'a crate::provider::Cancellation>,
}

fn anchored(pattern: &str) -> Result<Option<Regex>, String> {
    let pattern = pattern.trim();
    if pattern.is_empty() || pattern == "*" {
        return Ok(None);
    }
    Regex::new(&format!("(?i)^(?:{pattern})$"))
        .map(Some)
        .map_err(|error| format!("invalid matcher `{pattern}`: {error}"))
}

impl Hooks {
    /// Read `hooks` from the user's settings and, when the project is trusted, the project's.
    /// The two lists are joined, user hooks first: the settings merge would replace one with the other.
    pub(crate) fn load(user: &Value, project: Option<&Value>) -> Self {
        let mut hooks = Self::default();
        hooks.add(&user["hooks"], false);
        if let Some(project) = project {
            hooks.add(&project["hooks"], true);
        }
        hooks
    }

    fn add(&mut self, section: &Value, project: bool) {
        let scope = if project { "project" } else { "user" };
        if section.is_null() {
            return;
        }
        if !section.is_object() {
            self.warnings.push(format!("{scope} settings: `hooks` must be an object"));
            return;
        }
        for (name, groups) in section.entries() {
            let Some(event) = Event::parse(name) else {
                self.warnings.push(format!(
                    "{scope} settings: unknown hook event `{name}` (events: {})",
                    Event::ALL.map(Event::name).join(", ")
                ));
                continue;
            };
            if !groups.is_array() {
                self.warnings.push(format!(
                    "{scope} settings: {name} must be an array of {{\"matcher\", \"hooks\"}} groups; its hooks are not installed"
                ));
                continue;
            }
            for group in groups.members() {
                if !group["hooks"].is_array() {
                    self.warnings.push(format!(
                        "{scope} settings: {name}: each group needs a `hooks` array of {{\"command\"}} objects; one without it is not installed"
                    ));
                    continue;
                }
                if !group["matcher"].is_null() && !group["matcher"].is_string() {
                    self.warnings.push(format!(
                        "{scope} settings: {name}: `matcher` must be a string such as \"bash|write\"; this group matches everything"
                    ));
                }
                let matcher = match anchored(group["matcher"].as_str().unwrap_or("")) {
                    Ok(matcher) => matcher,
                    Err(error) => {
                        self.warnings.push(format!("{scope} settings: {name}: {error}"));
                        continue;
                    }
                };
                for hook in group["hooks"].members() {
                    let command = hook["command"].as_str().map(str::trim).filter(|c| !c.is_empty());
                    let kind = hook["type"].as_str().unwrap_or("command");
                    let (Some(command), "command") = (command, kind) else {
                        self.warnings
                            .push(format!("{scope} settings: {name}: only `command` hooks with a command are supported"));
                        continue;
                    };
                    let given = hook["timeout"].as_f64().and_then(crate::proc::timeout_from_seconds);
                    if given.is_none() && !hook["timeout"].is_null() {
                        self.warnings.push(format!(
                            "{scope} settings: {name}: `timeout` must be a number of seconds above 0; using {}",
                            DEFAULT_TIMEOUT.as_secs()
                        ));
                    }
                    let timeout = given.unwrap_or(DEFAULT_TIMEOUT);
                    let entry = Entry {
                        matcher: matcher.clone(),
                        pattern: group["matcher"].as_str().unwrap_or("").trim().to_owned(),
                        command: command.to_owned(),
                        timeout,
                        project,
                    };
                    self.entries.entry(event).or_default().push(entry);
                }
            }
        }
    }

    pub(crate) fn has(&self, event: Event) -> bool {
        self.entries.get(&event).is_some_and(|entries| !entries.is_empty())
    }

    /// One line per hook, for `/hooks`.
    pub(crate) fn describe(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for event in Event::ALL {
            for entry in self.entries.get(&event).into_iter().flatten() {
                let matcher = if entry.pattern.is_empty() { String::new() } else { format!(" [{}]", entry.pattern) };
                lines.push(format!(
                    "{}{matcher}  {}  ({}, {}s)",
                    event.name(),
                    entry.command,
                    if entry.project { "project" } else { "user" },
                    entry.timeout.as_secs_f64()
                ));
            }
        }
        lines
    }

    /// Run every matching command for the event and merge what they decided.
    pub(crate) fn run(&self, input: &Input) -> Outcome {
        if self.has(input.event) {
            crate::freepi::checkpoints::settle();
        }
        let mut matching: Vec<&Entry> = Vec::new();
        for entry in self.entries.get(&input.event).into_iter().flatten() {
            let applies = match (&entry.matcher, input.target) {
                (None, _) => true,
                (Some(matcher), Some(target)) => {
                    matcher.is_match(target)
                        || crate::permissions::other_names(target, &input.fields["tool_input"])
                            .iter()
                            .any(|name| matcher.is_match(name))
                }
                (Some(_), None) => false,
            };
            // The same command twice (user and project) runs once.
            if applies && !matching.iter().any(|seen| seen.command == entry.command) {
                matching.push(entry);
            }
        }
        if matching.is_empty() {
            return Outcome::default();
        }
        let mut payload = object! {
            session_id: input.session_id,
            cwd: input.cwd.to_string_lossy().as_ref(),
            hook_event_name: input.event.name(),
        };
        if let Some(path) = input.transcript_path {
            payload["transcript_path"] = path.to_string_lossy().as_ref().into();
        }
        for (key, value) in input.fields.entries() {
            payload[key] = value.clone();
        }
        let stdin = payload.dump();
        // Not an abort from before the event: the signal to stop is one that arrives while they run.
        let cancel = input.cancel.filter(|c| !c.aborted());
        let results: Vec<Result<crate::proc::Captured, String>> = thread::scope(|scope| {
            let handles: Vec<_> = matching
                .iter()
                .map(|entry| {
                    let stdin = &stdin;
                    scope.spawn(move || execute(&entry.command, input, stdin, entry.timeout, cancel))
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| handle.join().unwrap_or_else(|_| Err("hook thread panicked".to_owned())))
                .collect()
        });
        let mut outcome = Outcome::default();
        for (entry, result) in matching.iter().zip(results) {
            merge(&mut outcome, interpret(input.event, &entry.command, result));
        }
        // A hook that was stopped may have been about to refuse.
        if matches!(input.event, Event::PreToolUse | Event::UserPromptSubmit)
            && cancel.is_some_and(crate::provider::Cancellation::aborted)
        {
            outcome.block.get_or_insert_with(|| "cancelled while a hook was deciding".to_owned());
        }
        outcome
    }
}

fn execute(
    command: &str,
    input: &Input,
    stdin: &str,
    timeout: Duration,
    cancel: Option<&crate::provider::Cancellation>,
) -> Result<crate::proc::Captured, String> {
    let mut cmd = crate::proc::shell(command);
    cmd.current_dir(input.cwd)
        .env("TYPO_PROJECT_DIR", input.project_dir)
        .env("CLAUDE_PROJECT_DIR", input.project_dir)
        .env("TYPO_HOOK_EVENT", input.event.name());
    crate::proc::capture_cancellable(cmd, stdin, timeout, MAX_OUTPUT, cancel)
}

fn first_line(text: &str) -> &str {
    text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("")
}

fn interpret(event: Event, command: &str, result: Result<crate::proc::Captured, String>) -> Outcome {
    let mut outcome = Outcome::default();
    let finished = match result {
        Ok(finished) => finished,
        Err(error) => {
            outcome.notices.push(format!("hook `{command}` {error}"));
            return outcome;
        }
    };
    match finished.code {
        Some(0) => {}
        Some(2) => {
            let reason = finished.stderr.trim();
            outcome.block = Some(if reason.is_empty() { format!("blocked by hook `{command}`") } else { reason.to_owned() });
            return outcome;
        }
        other => {
            let status = other.map_or_else(|| "was killed".to_owned(), |c| format!("exited with {c}"));
            let detail = first_line(&finished.stderr);
            outcome.notices.push(if detail.is_empty() {
                format!("hook `{command}` {status}")
            } else {
                format!("hook `{command}` {status}: {detail}")
            });
            return outcome;
        }
    }
    let text = finished.stdout.trim();
    if finished.truncated {
        outcome.notices.push(format!("hook `{command}` wrote over 1 MiB; the rest was cut off"));
        // A cut JSON reply cannot be read, and it may have said no.
        if text.is_empty() || text.starts_with('{') {
            if matches!(event, Event::PreToolUse | Event::UserPromptSubmit) {
                outcome.block = Some(format!("blocked because hook `{command}` replied with over 1 MiB, which cannot be read"));
            }
            return outcome;
        }
    }
    let parsed = if text.starts_with('{') { json::parse(text).ok().filter(Value::is_object) } else { None };
    let Some(reply) = parsed else {
        if event.text_is_context() && !text.is_empty() {
            outcome.context.push(text.to_owned());
        }
        return outcome;
    };
    let reason = reply["reason"].as_str().map(str::to_owned);
    match reply["decision"].as_str() {
        Some("block") => outcome.block = Some(reason.unwrap_or_else(|| format!("blocked by hook `{command}`"))),
        Some("approve") => outcome.permission = Some(Permission::Allow),
        _ => {}
    }
    if let Some(message) = reply["systemMessage"].as_str().filter(|m| !m.is_empty()) {
        outcome.notices.push(message.to_owned());
    }
    let specific = &reply["hookSpecificOutput"];
    if let Some(decision) = specific["permissionDecision"].as_str() {
        let why = specific["permissionDecisionReason"].as_str().map(str::to_owned);
        match decision {
            "allow" => outcome.permission = Some(Permission::Allow),
            "ask" => outcome.permission = Some(Permission::Ask),
            "deny" => {
                outcome.permission = Some(Permission::Deny);
                outcome.block = Some(why.unwrap_or_else(|| format!("denied by hook `{command}`")));
            }
            _ => {}
        }
    }
    if let Some(context) = specific["additionalContext"].as_str().filter(|c| !c.is_empty()) {
        outcome.context.push(context.to_owned());
    }
    if specific["updatedInput"].is_object() {
        outcome.updated_input = Some(specific["updatedInput"].clone());
    }
    outcome
}

/// What a hook's `updatedInput` changed in the input it was given, one field per line, each value
/// cut at `limit` characters. `None` when the call stays the same.
pub(crate) fn changed_input(offered: &Value, updated: &Value, limit: usize) -> Option<String> {
    let mut lines = Vec::new();
    for (key, value) in updated.entries() {
        // `file_path` is only another name for `path`, which wins.
        if offered[key] == *value || key == "file_path" && updated.has_key("path") {
            continue;
        }
        let text = value.as_str().map_or_else(|| value.dump(), str::to_owned);
        lines.push(match text.char_indices().nth(limit) {
            Some((end, _)) => format!("{key}: {}… ({} characters)", &text[..end], text.chars().count()),
            None => format!("{key}: {text}"),
        });
    }
    for (key, _) in offered.entries() {
        // What a command is said to do is only for display.
        let shown_only = key == "file_path" || offered.has_key("command") && matches!(key, "description" | "label");
        if !updated.has_key(key) && !shown_only {
            lines.push(format!("{key}: removed"));
        }
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

fn rank(permission: Permission) -> u8 {
    match permission {
        Permission::Deny => 2,
        Permission::Ask => 1,
        Permission::Allow => 0,
    }
}

fn merge(into: &mut Outcome, next: Outcome) {
    into.block = match (into.block.take(), next.block) {
        (Some(a), Some(b)) if a != b => Some(format!("{a}\n{b}")),
        (a, b) => a.or(b),
    };
    into.permission = match (into.permission, next.permission) {
        (Some(a), Some(b)) => Some(if rank(b) > rank(a) { b } else { a }),
        (a, b) => a.or(b),
    };
    into.context.extend(next.context);
    into.updated_input = next.updated_input.or(into.updated_input.take());
    into.notices.extend(next.notices);
}

/// Where hooks run from: the project root (`TYPO_PROJECT_DIR`).
pub(crate) fn project_dir(cwd: &Path) -> PathBuf {
    let mut dir = Some(cwd);
    while let Some(candidate) = dir {
        if candidate.join(".git").exists() || candidate.join(".pi").is_dir() {
            return candidate.to_path_buf();
        }
        dir = candidate.parent();
    }
    cwd.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(settings: &str) -> Hooks {
        Hooks::load(&json::parse(settings).unwrap(), None)
    }

    fn input<'a>(event: Event, target: Option<&'a str>, cwd: &'a Path) -> Input<'a> {
        Input { event, session_id: "s1", transcript_path: None, cwd, project_dir: cwd, target, fields: object! { tool_name: "bash" }, cancel: None }
    }

    #[test]
    fn unknown_events_matchers_and_hook_types_are_reported_not_fatal() {
        let hooks = load(
            r#"{"hooks":{"Nope":[{"hooks":[{"command":"x"}]}],
                "PreToolUse":[{"matcher":"(","hooks":[{"command":"x"}]},
                              {"hooks":[{"type":"prompt","command":"x"},{"command":"  "},{"command":"ok"}]}]}}"#,
        );
        assert!(hooks.has(Event::PreToolUse));
        assert_eq!(hooks.warnings.len(), 4, "{:?}", hooks.warnings);
        assert!(hooks.warnings[0].contains("unknown hook event `Nope`"));
    }

    #[test]
    fn settings_in_the_wrong_shape_are_reported() {
        for (settings, said) in [
            (r#"{"hooks":{"PreToolUse":{"hooks":[{"command":"x"}]}}}"#, "must be an array"),
            (r#"{"hooks":{"UserPromptSubmit":[{"command":"exit 2"}]}}"#, "needs a `hooks` array"),
            (r#"{"hooks":{"PreToolUse":[{"matcher":["bash"],"hooks":[{"command":"x"}]}]}}"#, "`matcher` must be a string"),
            (r#"{"hooks":{"PreToolUse":[{"hooks":[{"command":"x","timeout":"5"}]}]}}"#, "`timeout` must be a number"),
        ] {
            let warnings = load(settings).warnings;
            assert!(warnings.len() == 1 && warnings[0].contains(said), "{settings}: {warnings:?}");
        }
    }

    #[test]
    fn matchers_are_anchored_case_insensitive_regular_expressions() {
        assert!(anchored("*").unwrap().is_none());
        assert!(anchored("").unwrap().is_none());
        let m = anchored("Edit|Write").unwrap().unwrap();
        assert!(m.is_match("edit") && m.is_match("WRITE"));
        assert!(!m.is_match("notebookedit") && !m.is_match("editor"));
        assert!(anchored("mcp__.*").unwrap().unwrap().is_match("mcp__echo__upper"));
    }

    #[cfg(unix)]
    #[test]
    fn a_bash_matcher_also_checks_background_commands() {
        let hooks = load(r#"{"hooks":{"PreToolUse":[{"matcher":"bash","hooks":[{"command":"exit 2"}]}]}}"#);
        let mut call = input(Event::PreToolUse, Some("background_shell"), Path::new("/"));
        call.fields = object! { tool_name: "background_shell", tool_input: { action: "start", command: "x" } };
        assert!(hooks.run(&call).block.is_some());
        call.fields = object! { tool_name: "background_shell", tool_input: { action: "status" } };
        assert!(hooks.run(&call).block.is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_matcher_for_an_old_workflow_tool_still_applies() {
        let hooks = load(r#"{"hooks":{"PreToolUse":[{"matcher":"workflow_run","hooks":[{"command":"exit 2"}]}]}}"#);
        let mut call = input(Event::PreToolUse, Some("workflow"), Path::new("/"));
        call.fields = object! { tool_name: "workflow", tool_input: { action: "run", name: "w" } };
        assert!(hooks.run(&call).block.is_some());
        call.fields = object! { tool_name: "workflow", tool_input: { action: "list" } };
        assert!(hooks.run(&call).block.is_none());
    }

    #[test]
    fn user_and_project_hooks_are_joined_and_described() {
        let user = json::parse(r#"{"hooks":{"Stop":[{"hooks":[{"command":"a"}]}]}}"#).unwrap();
        let project = json::parse(r#"{"hooks":{"Stop":[{"hooks":[{"command":"b","timeout":5}]}]}}"#).unwrap();
        let hooks = Hooks::load(&user, Some(&project));
        let lines = hooks.describe();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("(user, 60s)") && lines[1].contains("(project, 5s)"), "{lines:?}");
        assert_eq!(Hooks::load(&user, None).describe().len(), 1);
    }

    #[test]
    fn exit_codes_and_json_replies_become_decisions() {
        let done = |code: i32, stdout: &str, stderr: &str| Ok(crate::proc::Captured { code: Some(code), stdout: stdout.into(), stderr: stderr.into(), truncated: false });
        let blocked = interpret(Event::PreToolUse, "c", done(2, "", "not here\n"));
        assert_eq!(blocked.block.as_deref(), Some("not here"));
        let warned = interpret(Event::PreToolUse, "c", done(1, "", "oops\nmore"));
        assert!(warned.block.is_none() && warned.notices[0].contains("exited with 1: oops"), "{warned:?}");
        let denied = interpret(
            Event::PreToolUse,
            "c",
            done(0, r#"{"hookSpecificOutput":{"permissionDecision":"deny","permissionDecisionReason":"rm is off"}}"#, ""),
        );
        assert_eq!((denied.permission, denied.block.as_deref()), (Some(Permission::Deny), Some("rm is off")));
        let rewritten = interpret(
            Event::PreToolUse,
            "c",
            done(0, r#"{"hookSpecificOutput":{"permissionDecision":"allow","updatedInput":{"command":"ls"},"additionalContext":"hi"}}"#, ""),
        );
        assert_eq!(rewritten.permission, Some(Permission::Allow));
        assert_eq!(rewritten.updated_input.unwrap()["command"], "ls");
        assert_eq!(rewritten.context, vec!["hi"]);
        // Plain text is context for prompts and session start only.
        assert_eq!(interpret(Event::UserPromptSubmit, "c", done(0, "branch: main\n", "")).context, vec!["branch: main"]);
        assert!(interpret(Event::PostToolUse, "c", done(0, "chatter", "")).context.is_empty());
    }

    #[test]
    fn a_changed_input_names_only_what_changed() {
        let offered = object! { command: "echo original", timeout: 5, label: "Say it" };
        let changed = |updated: Value| changed_input(&offered, &updated, 20);
        assert_eq!(changed(offered.clone()), None);
        assert_eq!(changed(object! { command: "echo new" }).unwrap(), "command: echo new\ntimeout: removed");
        assert_eq!(changed(object! { command: "x".repeat(30), timeout: 9 }).unwrap(), format!("command: {}… (30 characters)\ntimeout: 9", "x".repeat(20)));
        // The input a hook gets names the path twice; sending it back changes nothing.
        let file = object! { path: "a", file_path: "a" };
        assert_eq!(changed_input(&file, &object! { path: "a" }, 20), None);
        assert_eq!(changed_input(&file, &object! { path: "b", file_path: "a" }, 20).unwrap(), "path: b");
    }

    #[test]
    fn the_strictest_permission_and_every_block_reason_win_when_hooks_disagree() {
        let mut merged = Outcome::default();
        merge(&mut merged, Outcome { permission: Some(Permission::Allow), ..Default::default() });
        merge(&mut merged, Outcome { permission: Some(Permission::Deny), block: Some("a".into()), ..Default::default() });
        merge(&mut merged, Outcome { permission: Some(Permission::Ask), block: Some("b".into()), ..Default::default() });
        assert_eq!(merged.permission, Some(Permission::Deny));
        assert_eq!(merged.block.as_deref(), Some("a\nb"));
    }

    #[cfg(unix)]
    #[test]
    fn a_reply_over_the_output_limit_is_reported_and_does_not_let_the_action_through() {
        // A deny whose reason pushes the JSON past 1 MiB.
        let deny = r#"printf '{"decision":"block","reason":"'; head -c 1100000 /dev/zero | tr '\\0' x; printf '"}'"#;
        let run = |event: Event, command: &str| {
            let settings = object! {hooks: {[event.name()]: [ {hooks: [ {command: command} ]} ]}};
            Hooks::load(&settings, None).run(&input(event, None, Path::new("/")))
        };
        for event in [Event::PreToolUse, Event::UserPromptSubmit] {
            let outcome = run(event, deny);
            assert!(outcome.block.as_deref().is_some_and(|b| b.contains("over 1 MiB")), "{:?}", outcome.notices);
            assert!(outcome.context.is_empty());
            assert!(outcome.notices.iter().any(|n| n.contains("over 1 MiB")), "{:?}", outcome.notices);
        }
        for event in [Event::PostToolUse, Event::SessionStart, Event::Stop] {
            let outcome = run(event, deny);
            assert!(outcome.block.is_none() && outcome.context.is_empty(), "{:?}", outcome.block);
            assert!(outcome.notices.iter().any(|n| n.contains("over 1 MiB")), "{:?}", outcome.notices);
        }
        // Plain text is cut, not refused.
        let outcome = run(Event::UserPromptSubmit, "head -c 1100000 /dev/zero | tr '\\0' y");
        assert!(outcome.block.is_none());
        assert_eq!(outcome.context[0].len(), MAX_OUTPUT);
        assert!(outcome.notices.iter().any(|n| n.contains("over 1 MiB")), "{:?}", outcome.notices);
    }

    #[cfg(unix)]
    #[test]
    fn an_abort_kills_running_hooks_blocks_what_they_guard_and_spares_later_ones() {
        let run = |event: Event, stopped_before: bool| {
            let settings = object! {hooks: {[event.name()]: [ {hooks: [ {command: "sleep 2"} ]} ]}};
            let cancel = crate::provider::Cancellation::default();
            if stopped_before {
                cancel.abort();
            }
            let aborting = cancel.clone();
            let abort = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                aborting.abort();
            });
            let mut call = input(event, None, Path::new("/"));
            call.cancel = Some(&cancel);
            let started = std::time::Instant::now();
            let outcome = Hooks::load(&settings, None).run(&call);
            abort.join().unwrap();
            (outcome, started.elapsed())
        };
        let (outcome, took) = run(Event::PreToolUse, false);
        assert!(took < Duration::from_millis(1500) && outcome.block.is_some(), "{took:?} {outcome:?}");
        let (outcome, took) = run(Event::Stop, false);
        assert!(took < Duration::from_millis(1500) && outcome.block.is_none(), "{took:?} {outcome:?}");
        let (outcome, took) = run(Event::SessionEnd, false);
        assert!(took < Duration::from_millis(1500) && outcome.block.is_none(), "{took:?} {outcome:?}");
        let (outcome, took) = run(Event::SessionEnd, true);
        assert!(took >= Duration::from_secs(2) && outcome == Outcome::default(), "{took:?} {outcome:?}");
    }

    #[cfg(unix)]
    #[test]
    fn commands_run_in_parallel_get_json_on_stdin_and_are_matched_by_target() {
        let dir = std::env::temp_dir().join(format!("typo-hooks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let hooks = load(&format!(
            r#"{{"hooks":{{"PreToolUse":[
                {{"matcher":"bash","hooks":[{{"command":"cat > {d}/stdin.json; echo ctx-$TYPO_HOOK_EVENT-$(basename \"$TYPO_PROJECT_DIR\")"}}]}},
                {{"matcher":"write","hooks":[{{"command":"exit 2"}}]}},
                {{"matcher":"bash","hooks":[{{"command":"sleep 5","timeout":0.2}}]}}
            ]}}}}"#,
            d = dir.display()
        ));
        let started = std::time::Instant::now();
        let outcome = hooks.run(&input(Event::PreToolUse, Some("bash"), &dir));
        assert!(started.elapsed() < Duration::from_secs(3), "the timeout must kill the sleeping hook");
        assert!(outcome.block.is_none(), "{outcome:?}");
        assert!(outcome.notices.iter().any(|n| n.contains("timed out")), "{outcome:?}");
        let seen = json::parse(&std::fs::read_to_string(dir.join("stdin.json")).unwrap()).unwrap();
        assert_eq!(seen["hook_event_name"], "PreToolUse");
        assert_eq!(seen["tool_name"], "bash");
        assert_eq!(seen["session_id"], "s1");
        let blocked = hooks.run(&input(Event::PreToolUse, Some("write"), &dir));
        assert!(blocked.block.is_some());
        assert_eq!(hooks.run(&input(Event::PreToolUse, Some("read"), &dir)), Outcome::default());
        assert_eq!(hooks.run(&input(Event::Stop, None, &dir)), Outcome::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
