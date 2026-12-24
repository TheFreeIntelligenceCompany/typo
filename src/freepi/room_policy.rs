//! Persisted trust markers and fail-closed local tool policy for shared rooms.
use crate::{Error, session::Session};
use json::{JsonValue as Value, object};
use std::path::{Path, PathBuf};

const HIVE_MARKER: &str = "hive_tainted";
const REMOTE_MARKER: &str = "remote_control";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomTrust {
    Hive,
    Remote,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicyAction {
    AllowNormal,
    AskLocally,
    Deny,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyDecision {
    pub action: PolicyAction,
    pub reason: &'static str,
    /// Local-only, bounded preview. Never send it to relay output.
    pub preview: String,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ToolContext {
    pub nested: bool,
    pub inside_project: bool,
    pub local_interactive: bool,
}

/// Append a durable custom session entry before acknowledging/injecting an
/// inbound prompt. Existing markers are retained across branch/compaction.
pub fn mark_tainted(session: &mut Session, trust: RoomTrust) -> Result<(), Error> {
    let marker = match trust {
        RoomTrust::Hive => HIVE_MARKER,
        RoomTrust::Remote => REMOTE_MARKER,
    };
    if session
        .transcript
        .iter()
        .any(|e| e["type"] == "custom" && e["customType"] == marker && e["data"]["version"] == 1)
    {
        return Ok(());
    }
    session.append_custom(marker, object! {"version":1})
}

/// Scan stored raw entries, not model-projected history. This intentionally
/// retains taint from any stored branch and from entries before compaction.
pub fn trust_for_session(session: &Session) -> Option<RoomTrust> {
    trust_for_entries(&session.transcript)
}

fn trust_for_entries(entries: &[Value]) -> Option<RoomTrust> {
    let mut remote = false;
    for entry in entries {
        if entry["type"] != "custom" || entry["data"]["version"] != 1 {
            continue;
        }
        match entry["customType"].as_str() {
            Some(HIVE_MARKER) => return Some(RoomTrust::Hive),
            Some(REMOTE_MARKER) => remote = true,
            _ => {}
        }
    }
    remote.then_some(RoomTrust::Remote)
}

/// A guide lookup uses the host's account even before the first guest
/// prompt places a durable trust marker in the transcript.
pub(crate) fn trust_for_tool(
    tool: &str,
    stored: Option<RoomTrust>,
    connected: Option<RoomTrust>,
) -> Option<RoomTrust> {
    stored.or(connected.filter(|_| tool == super::skill_lookup::NAME))
}

pub(crate) fn blocks_input_rewrite(
    at_approval: Option<RoomTrust>,
    current: Option<RoomTrust>,
    input: &Value,
    updated: &Value,
) -> bool {
    input != updated && (at_approval.is_some() || current.is_some())
}

/// Apply before the ordinary local policy gate. `AllowNormal` never means
/// bypass the standard permissions or approval system.
pub fn decide_tool(
    tool: &str,
    args: &Value,
    context: ToolContext,
    _trust: RoomTrust,
) -> PolicyDecision {
    let preview = local_preview(tool, args);
    let decide = |action, reason| PolicyDecision {
        action,
        reason,
        preview: preview.clone(),
    };
    let name = tool.to_ascii_lowercase();
    if context.nested || is_delegation(&name) {
        return decide(
            PolicyAction::Deny,
            "delegated and nested calls are disabled in shared rooms",
        );
    }
    if is_sensitive_freepi(&name) {
        return decide(
            PolicyAction::Deny,
            "account, spending, device, and Drive tools are disabled in shared rooms",
        );
    }
    if !known_tool(&name) {
        return decide(
            PolicyAction::Deny,
            "unknown tools are disabled in shared rooms",
        );
    }
    if name == "find_skill" {
        return if context.local_interactive {
            decide(PolicyAction::AskLocally, "hosted guide lookup requires local approval")
        } else {
            decide(PolicyAction::Deny, "hosted guide lookup requires interactive local approval")
        };
    }
    if name == "bash" || name == "powershell" {
        if privileged_shell(args["command"].as_str().unwrap_or_default()) {
            return decide(
                PolicyAction::Deny,
                "privileged shell commands are disabled in shared rooms",
            );
        }
        return if context.local_interactive {
            decide(
                PolicyAction::AskLocally,
                "shell commands require local approval",
            )
        } else {
            decide(
                PolicyAction::Deny,
                "shell requires an interactive local approval",
            )
        };
    }
    if matches!(
        name.as_str(),
        "read" | "grep" | "find" | "ls" | "preview_media" | "preview_3d_model"
    ) {
        return if context.inside_project {
            decide(
                PolicyAction::AllowNormal,
                "project read may proceed to normal policy",
            )
        } else {
            decide(
                PolicyAction::Deny,
                "paths outside the project are disabled in shared rooms",
            )
        };
    }
    if matches!(
        name.as_str(),
        "look_at_image" | "image_to_svg" | "create_video"
    ) {
        if !context.inside_project {
            return decide(
                PolicyAction::Deny,
                "local media inputs outside the project are disabled in shared rooms",
            );
        }
        return if context.local_interactive {
            decide(
                PolicyAction::AskLocally,
                "hosted media tools require local approval",
            )
        } else {
            decide(
                PolicyAction::Deny,
                "hosted media tools require interactive local approval",
            )
        };
    }
    if matches!(
        name.as_str(),
        "todo" | "free_pi_usage" | "free_pi_docs" | "ask_user"
    ) {
        return decide(
            PolicyAction::AllowNormal,
            "safe informational tool; normal policy still applies",
        );
    }
    if matches!(name.as_str(), "write" | "edit") {
        if !context.inside_project {
            return decide(
                PolicyAction::Deny,
                "writes outside the project are disabled in shared rooms",
            );
        }
        return if context.local_interactive {
            decide(
                PolicyAction::AskLocally,
                "file changes require local approval",
            )
        } else {
            decide(
                PolicyAction::Deny,
                "file changes require interactive local approval",
            )
        };
    }
    if name.starts_with("mcp__")
        || matches!(
            name.as_str(),
            "web_search"
                | "docs_lookup"
                | "create_website"
                | "manage_websites"
                | "resume_video"
                | "generate_image"
                | "fusion_plan"
                | "freepi_stack"
        )
    {
        return if context.local_interactive {
            decide(
                PolicyAction::AskLocally,
                "this tool requires local approval",
            )
        } else {
            decide(
                PolicyAction::Deny,
                "tool requires interactive local approval",
            )
        };
    }
    decide(
        PolicyAction::Deny,
        "unclassified tools are disabled in shared rooms",
    )
}

fn known_tool(name: &str) -> bool {
    crate::tools::NAMES.contains(&name)
        || crate::freepi::tools::TOOL_NAMES.contains(&name)
        || name == "todo"
        || name.starts_with("mcp__")
        || is_delegation(name)
}
fn is_delegation(name: &str) -> bool {
    matches!(
        name,
        "subagent" | "send_message" | "delegate_external_agent"
    )
}
fn is_sensitive_freepi(name: &str) -> bool {
    matches!(
        name,
        "free_pi_buy_credits"
            | "agent_drive_save"
            | "agent_drive_get"
            | "agent_drive_list"
            | "mobile_device"
            | "capture_screenshot"
    )
}

/// Check all local paths used by a tool against the real project root. Tools
/// without local path inputs are unaffected; malformed inputs fail closed.
pub fn inside_project(cwd: &Path, tool: &str, args: &Value) -> bool {
    let agent_dir = crate::resources::agent_dir().ok();
    inside_project_with_agent_dir(cwd, tool, args, agent_dir.as_deref())
}

fn inside_project_with_agent_dir(
    cwd: &Path,
    tool: &str,
    args: &Value,
    agent_dir: Option<&Path>,
) -> bool {
    let name = tool.to_ascii_lowercase();
    let mut paths = Vec::<String>::new();
    let valid = match name.as_str() {
        "read" | "write" | "edit" => {
            push_path_arg(args, &mut paths, &["path", "file_path", "file"])
        }
        "grep" | "find" | "ls" => {
            if !push_path_arg(args, &mut paths, &["path", "file_path", "file"]) {
                paths.push(".".to_owned());
            }
            true
        }
        "look_at_image" | "image_to_svg" | "preview_3d_model" => {
            push_path_arg(args, &mut paths, &["path"])
        }
        "preview_media" => {
            let mut valid = push_optional_path(args, "path", &mut paths);
            valid &= push_path_array(args, "paths", &mut paths);
            valid && !paths.is_empty()
        }
        "create_video" => {
            let mut valid = true;
            for key in ["start_image", "end_image"] {
                valid &= push_optional_path(args, key, &mut paths);
            }
            for key in ["reference_images", "reference_videos"] {
                valid &= push_path_array(args, key, &mut paths);
            }
            valid
        }
        "read_mcp_resource" => {
            let Some(uri) = args["uri"].as_str() else {
                return true;
            };
            if !uri.starts_with("file:") {
                return true;
            }
            paths.push(uri.to_owned());
            true
        }
        _ => return true,
    };
    if !valid {
        return false;
    }
    let Ok(root) = cwd.canonicalize() else {
        return false;
    };
    let protected_agent_dir = agent_dir.and_then(real_path_deepest);
    paths.iter().all(|raw| {
        let Ok(lexical) = crate::tools::resolve_path(cwd, raw) else {
            return false;
        };
        let Some(real) = real_path_deepest(&lexical) else {
            return false;
        };
        path_is_within(&root, &real)
            && !is_sensitive_path(&lexical)
            && !is_sensitive_path(&real)
            && !protected_agent_dir
                .as_deref()
                .is_some_and(|agent| path_is_within(agent, &real))
            && !crate::permissions::is_credential_file(&real, agent_dir)
    })
}

/// A per-call path guard for room search results. The project and protected
/// agent roots are resolved once, then every emitted candidate is checked
/// against them before its name or contents can reach the model.
pub(crate) struct SearchPathPolicy {
    root: PathBuf,
    protected_agent_dir: Option<PathBuf>,
}

impl SearchPathPolicy {
    pub(crate) fn new(cwd: &Path, agent_dir: Option<&Path>) -> Option<Self> {
        Some(Self {
            root: cwd.canonicalize().ok()?,
            protected_agent_dir: agent_dir.and_then(real_path_deepest),
        })
    }

    pub(crate) fn allows(&self, candidate: &Path) -> bool {
        let lexical = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            self.root.join(candidate)
        };
        let Some(real) = real_path_deepest(&lexical) else {
            return false;
        };
        path_is_within(&self.root, &real)
            && !is_sensitive_path(&lexical)
            && !is_sensitive_path(&real)
            && !self
                .protected_agent_dir
                .as_deref()
                .is_some_and(|agent| path_is_within(agent, &real))
    }
}

fn push_path_arg(args: &Value, paths: &mut Vec<String>, keys: &[&str]) -> bool {
    for key in keys {
        if let Some(value) = args[*key].as_str() {
            paths.push(value.to_owned());
            return true;
        }
    }
    false
}

fn push_optional_path(args: &Value, key: &str, paths: &mut Vec<String>) -> bool {
    match args[key].as_str() {
        Some(value) => {
            paths.push(value.to_owned());
            true
        }
        None if args[key].is_null() => true,
        None => false,
    }
}

fn push_path_array(args: &Value, key: &str, paths: &mut Vec<String>) -> bool {
    if args[key].is_null() {
        return true;
    }
    let Value::Array(values) = &args[key] else {
        return false;
    };
    for value in values {
        let Some(value) = value.as_str() else {
            return false;
        };
        paths.push(value.to_owned());
    }
    true
}

/// Resolve the deepest existing ancestor and append the missing suffix. A
/// dangling symlink or inaccessible existing path is ambiguous and denied.
fn real_path_deepest(path: &Path) -> Option<PathBuf> {
    let mut current = path.to_path_buf();
    let mut tail = Vec::new();
    loop {
        match current.canonicalize() {
            Ok(real) => return Some(tail.iter().rev().fold(real, |acc, part| acc.join(part))),
            Err(_) => match std::fs::symlink_metadata(&current) {
                Ok(_) => return None,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return None,
            },
        }
        tail.push(current.file_name()?.to_os_string());
        if !current.pop() {
            return None;
        }
    }
}

fn path_is_within(root: &Path, target: &Path) -> bool {
    #[cfg(windows)]
    {
        let mut targets = target.components();
        root.components().all(|part| {
            targets.next().is_some_and(|candidate| {
                part.as_os_str()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&candidate.as_os_str().to_string_lossy())
            })
        })
    }
    #[cfg(not(windows))]
    {
        target.strip_prefix(root).is_ok()
    }
}

fn is_sensitive_path(path: &Path) -> bool {
    let mut config_dir = false;
    let mut agent_parent = false;
    for component in path.components() {
        let segment = component.as_os_str().to_string_lossy().to_ascii_lowercase();
        if matches!(segment.as_str(), ".ssh" | ".aws" | ".free-pi" | ".timp")
            || (config_dir && segment == "freepi")
            || (agent_parent && matches!(segment.as_str(), "agent" | "timp"))
        {
            return true;
        }
        agent_parent = matches!(segment.as_str(), ".typo" | ".pi");
        config_dir = segment == ".config";
    }
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let name = name.to_ascii_lowercase();
    name == ".env"
        || name.starts_with(".env.")
        || name.ends_with(".pem")
        || name.ends_with(".key")
        || matches!(
            name.as_str(),
            "id_rsa" | "id_dsa" | "id_ecdsa" | "id_ed25519"
        )
        || matches!(
            name.as_str(),
            "auth.json"
                | "credentials.json"
                | "secrets.json"
                | "byo-credentials.json"
                | "pending-login.json"
        )
        || (name.starts_with("agent-drive-") && name.ends_with(".json"))
}
fn privileged_shell(command: &str) -> bool {
    let lower = command.to_ascii_lowercase();
    [
        "sudo",
        "doas",
        "runas",
        "su -",
        "chmod 777",
        "> /dev/",
        "rm -rf /",
        "rm -rf ~",
        "mkfs",
        "shutdown",
        "reboot",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}
fn local_preview(tool: &str, args: &Value) -> String {
    let safe_tool: String = tool
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        .take(64)
        .collect();
    let tool = if safe_tool.is_empty() {
        "unknown-tool"
    } else {
        safe_tool.as_str()
    };
    let hint = if tool == "bash" || tool == "powershell" {
        "command text hidden"
    } else if matches!(tool, "write" | "edit") {
        "file change; arguments hidden"
    } else if args.is_object() {
        "arguments hidden"
    } else {
        "review locally"
    };
    format!("{tool}: {hint}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosted_skill_lookup_follows_rooms_before_the_first_remote_prompt() {
        for room in [RoomTrust::Hive, RoomTrust::Remote] {
            assert_eq!(trust_for_tool("find_skill", None, Some(room)), Some(room));
            assert_eq!(trust_for_tool("find_skill", Some(room), None), Some(room));
            assert_eq!(trust_for_tool("read", None, Some(room)), None);
        }
        assert_eq!(trust_for_tool("find_skill", None, None), None);
    }

    #[test]
    fn hosted_skill_lookup_requires_local_approval_in_shared_rooms() {
        let interactive = ToolContext {
            local_interactive: true,
            inside_project: true,
            nested: false,
        };
        let remote = ToolContext { local_interactive: false, ..interactive };
        assert_eq!(
            decide_tool("find_skill", &object! {"query":"rust"}, interactive, RoomTrust::Hive).action,
            PolicyAction::AskLocally
        );
        assert_eq!(
            decide_tool("find_skill", &object! {"query":"rust"}, remote, RoomTrust::Hive).action,
            PolicyAction::Deny
        );
        assert_eq!(
            decide_tool("find_skill", &object! {"query":"rust"}, ToolContext { nested: true, ..interactive }, RoomTrust::Hive).action,
            PolicyAction::Deny
        );
    }

    #[test]
    fn hosted_skill_lookup_blocks_rewrites_after_shared_room_approval() {
        let input = object! {query:"rust"};
        let updated = object! {query:"changed selector"};
        for room in [RoomTrust::Hive, RoomTrust::Remote] {
            let at_approval = trust_for_tool("find_skill", None, Some(room));
            assert_eq!(at_approval, Some(room));

            // The approval still covers only the original request after disconnect.
            let disconnected = trust_for_tool("find_skill", None, None);
            assert!(blocks_input_rewrite(at_approval, disconnected, &input, &updated));
            assert!(blocks_input_rewrite(at_approval, Some(room), &input, &updated));
            assert!(!blocks_input_rewrite(at_approval, disconnected, &input, &input));
            // A room that opens while a hook runs also controls the revised input.
            assert!(blocks_input_rewrite(None, Some(room), &input, &updated));
        }
        assert!(!blocks_input_rewrite(None, None, &input, &updated));
    }

    use std::{
        fs,
        path::PathBuf,
    };

    struct TempProject(PathBuf);

    impl TempProject {
        fn new() -> Self {
            // A clock value alone repeats when two tests start together, and each deletes its folder.
            static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("typo-room-policy-{}-{next}", std::process::id()));
            fs::create_dir_all(&path).expect("create temporary project");
            Self(path)
        }
    }

    impl Drop for TempProject {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn project_paths_allow_existing_and_new_project_descendants() {
        let project = TempProject::new();
        fs::write(project.0.join("present.txt"), "local sample").unwrap();
        for (tool, args) in [
            ("read", object! {"path":"present.txt"}),
            ("write", object! {"path":"new/deep/output.txt"}),
            ("edit", object! {"path":"@new/edited.txt"}),
            ("grep", object! {}),
            ("ls", object! {"path":"."}),
        ] {
            assert!(inside_project(&project.0, tool, &args), "{tool}: {args}");
        }
    }

    #[test]
    fn project_paths_reject_escape_and_links_but_allow_recovery() {
        let project = TempProject::new();
        let outside = TempProject::new();
        fs::write(outside.0.join("outside.txt"), "outside sample").unwrap();
        let outside_file = outside.0.join("outside.txt").to_string_lossy().into_owned();
        assert!(!inside_project(
            &project.0,
            "read",
            &object! {"path":outside_file}
        ));
        assert!(!inside_project(
            &project.0,
            "write",
            &object! {"path":"../escape/new.txt"}
        ));
        assert!(inside_project(
            &project.0,
            "write",
            &object! {"path":"recovered/new.txt"}
        ));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside.0, project.0.join("linked")).unwrap();
            assert!(!inside_project(
                &project.0,
                "read",
                &object! {"path":"linked/outside.txt"}
            ));
            assert!(!inside_project(
                &project.0,
                "write",
                &object! {"path":"linked/not-created/yet.txt"}
            ));
        }
    }

    #[test]
    fn project_paths_reject_credentials_by_name_and_hardlink() {
        let project = TempProject::new();
        let agent = project.0.join("agent-store");
        fs::create_dir_all(&agent).unwrap();
        let credential = agent.join("auth.json");
        fs::write(&credential, "local test value").unwrap();
        let alias = project.0.join("ordinary-name.txt");
        fs::hard_link(&credential, &alias).unwrap();
        assert!(!inside_project_with_agent_dir(
            &project.0,
            "read",
            &object! {"path":"ordinary-name.txt"},
            Some(&agent),
        ));
        assert!(!inside_project(
            &project.0,
            "read",
            &object! {"path":".env.local"}
        ));
        for path in [".typo/timp/wallet.db", ".timp/wallet.db"] {
            assert!(!inside_project(&project.0, "read", &object! {"path": path}), "{path}");
        }
    }

    #[test]
    fn local_previews_allow_only_project_paths_through_normal_policy() {
        let project = TempProject::new();
        let local_media = object! {"path":"photo.png"};
        let local_mesh = object! {"path":"mesh.obj"};
        let local_context = ToolContext {
            inside_project: inside_project(&project.0, "preview_media", &local_media),
            local_interactive: true,
            nested: false,
        };
        assert_eq!(
            decide_tool(
                "preview_media",
                &local_media,
                local_context,
                RoomTrust::Hive
            )
            .action,
            PolicyAction::AllowNormal
        );
        let mesh_context = ToolContext {
            inside_project: inside_project(&project.0, "preview_3d_model", &local_mesh),
            ..local_context
        };
        assert_eq!(
            decide_tool(
                "preview_3d_model",
                &local_mesh,
                mesh_context,
                RoomTrust::Hive
            )
            .action,
            PolicyAction::AllowNormal
        );

        for (tool, args) in [
            ("preview_media", object! {"path":"../outside.png"}),
            (
                "preview_media",
                object! {"paths":["local.png","../outside.png"]},
            ),
            ("preview_3d_model", object! {"path":"../outside.obj"}),
            ("preview_media", object! {"path":".env.local"}),
        ] {
            let context = ToolContext {
                inside_project: inside_project(&project.0, tool, &args),
                ..local_context
            };
            assert_eq!(
                decide_tool(tool, &args, context, RoomTrust::Hive).action,
                PolicyAction::Deny,
                "{tool}: {args}"
            );
        }
    }

    #[test]
    fn hosted_local_media_tools_need_interactive_approval_after_path_check() {
        let project = TempProject::new();
        let outside = TempProject::new();
        let outside_file = outside.0.join("outside.png");
        fs::write(&outside_file, "local sample").unwrap();
        let outside_file = outside_file.to_string_lossy().into_owned();
        let video_links = object! {"reference_video_links":[{
            "url":"https://videos.example/watch/1", "start_seconds":0, "end_seconds":4
        }]};
        let interactive = ToolContext {
            local_interactive: true,
            nested: false,
            inside_project: true,
        };
        for (tool, args) in [
            (
                "look_at_image",
                object! {"path":"photo.png", "question":"Describe it"},
            ),
            ("image_to_svg", object! {"path":"photo.png"}),
            (
                "create_video",
                object! {"start_image":"start.png", "end_image":"end.png"},
            ),
            ("create_video", object! {"reference_images":["ref.png"]}),
            ("create_video", object! {"reference_videos":["ref.mp4"]}),
        ] {
            let context = ToolContext {
                inside_project: inside_project(&project.0, tool, &args),
                ..interactive
            };
            assert!(context.inside_project, "{tool}: {args}");
            assert_eq!(
                decide_tool(tool, &args, context, RoomTrust::Hive).action,
                PolicyAction::AskLocally,
                "{tool}: {args}"
            );
            assert_eq!(
                decide_tool(
                    tool,
                    &args,
                    ToolContext {
                        local_interactive: false,
                        ..context
                    },
                    RoomTrust::Hive
                )
                .action,
                PolicyAction::Deny,
                "{tool}: {args}"
            );
        }
        assert!(inside_project(&project.0, "create_video", &video_links));
        assert_eq!(
            decide_tool("create_video", &video_links, interactive, RoomTrust::Hive).action,
            PolicyAction::AskLocally
        );

        for (tool, args) in [
            (
                "look_at_image",
                object! {"path":outside_file, "question":"Describe it"},
            ),
            (
                "look_at_image",
                object! {"path":"../outside.png", "question":"Describe it"},
            ),
            ("image_to_svg", object! {"path":"../outside.png"}),
            ("create_video", object! {"start_image":"../outside.png"}),
            (
                "create_video",
                object! {"reference_images":["inside.png","../outside.png"]},
            ),
            (
                "create_video",
                object! {"reference_videos":["../outside.mp4"]},
            ),
            (
                "look_at_image",
                object! {"path":".env.local", "question":"Describe it"},
            ),
            ("image_to_svg", object! {"path":".env.local"}),
            (
                "create_video",
                object! {"reference_videos":[".ssh/id_ed25519"]},
            ),
        ] {
            let context = ToolContext {
                inside_project: inside_project(&project.0, tool, &args),
                ..interactive
            };
            assert_eq!(
                decide_tool(tool, &args, context, RoomTrust::Hive).action,
                PolicyAction::Deny,
                "{tool}: {args}"
            );
        }
    }

    #[test]
    fn room_sensitive_tool_names_are_exact_and_match_remote_hard_blocks() {
        for name in [
            "free_pi_buy_credits",
            "agent_drive_get",
            "agent_drive_save",
            "agent_drive_list",
            "mobile_device",
            "capture_screenshot",
        ] {
            assert!(is_sensitive_freepi(name), "{name}");
        }
        for name in ["subagent", "send_message", "delegate_external_agent"] {
            assert!(is_delegation(name), "{name}");
        }
        for name in [
            "free_pi_usage",
            "free_pi_docs",
            "my_credit_notes",
            "screenshot_help",
        ] {
            assert!(!is_sensitive_freepi(name), "{name}");
        }
    }

    #[test]
    fn persisted_markers_are_monotonic_across_all_stored_entries() {
        let entries = vec![
            object! {"type":"custom","customType":"note","data":{}},
            object! {"type":"custom","customType":REMOTE_MARKER,"data":{"version":1}},
        ];
        assert_eq!(trust_for_entries(&entries), Some(RoomTrust::Remote));
        let mut branched = entries;
        branched.push(object! {"type":"custom","customType":HIVE_MARKER,"data":{"version":1}});
        assert_eq!(trust_for_entries(&branched), Some(RoomTrust::Hive));
    }
    #[test]
    fn high_risk_unknown_and_nested_tools_fail_closed() {
        let c = ToolContext {
            local_interactive: true,
            inside_project: true,
            nested: false,
        };
        for t in [
            "free_pi_buy_credits",
            "agent_drive_get",
            "mobile_device",
            "unknown",
        ] {
            assert_eq!(
                decide_tool(t, &Value::new_object(), c, RoomTrust::Hive).action,
                PolicyAction::Deny
            );
        }
        assert_eq!(
            decide_tool(
                "read",
                &object! {"path":"a"},
                ToolContext { nested: true, ..c },
                RoomTrust::Remote
            )
            .action,
            PolicyAction::Deny
        );
    }
    #[test]
    fn shell_and_mutations_require_local_confirmation_and_preview_hides_args() {
        let c = ToolContext {
            local_interactive: true,
            inside_project: true,
            nested: false,
        };
        let d = decide_tool(
            "bash",
            &object! {"command":"echo private-token"},
            c,
            RoomTrust::Hive,
        );
        assert_eq!(d.action, PolicyAction::AskLocally);
        assert!(!d.preview.contains("private-token"));
        assert_eq!(
            decide_tool("bash", &object! {"command":"sudo id"}, c, RoomTrust::Hive).action,
            PolicyAction::Deny
        );
        assert_eq!(
            decide_tool("edit", &object! {"path":"a"}, c, RoomTrust::Hive).action,
            PolicyAction::AskLocally
        );
    }
}
