//! Files that ship inside the program but are used by the agent as ordinary files: the `typo` skill with
//! its guide topics, and the `/dream` and `/plan` prompt templates. Skills and templates are found by path, so these
//! are kept up to date under `<agent folder>/builtin/`, away from the user's own `skills/` and `prompts/`.
use std::{
    fs,
    path::{Path, PathBuf},
};

const SKILL: &str = include_str!("builtin_skills/typo/SKILL.md");
const BROWSER_SKILL: &str = include_str!("builtin_skills/browser/SKILL.md");
const TIMP_SKILL: &str = include_str!("builtin_skills/timp/SKILL.md");
const COORDINATOR_AGENT: &str = include_str!("builtin_agents/coordinator.md");
const TUTORIAL_AGENT: &str = include_str!("builtin_agents/tutorial.md");
const DREAM: &str = include_str!("builtin_prompts/dream.md");
const PLAN: &str = include_str!("builtin_prompts/plan.md");

/// What was typed for a prompt the built-in `/plan` expanded to, so the transcript and
/// session lists show that instead of the instructions.
pub(crate) fn typed_plan(prompt: &str) -> Option<String> {
    let body = PLAN.splitn(3, "---").nth(2)?.trim();
    let (head, tail) = body.split_once("$ARGUMENTS")?;
    let flat = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let what = flat(prompt).strip_prefix(&flat(head))?.strip_suffix(&flat(tail))?.trim().to_owned();
    Some(format!("/plan {what}").trim_end().to_owned())
}
/// The custom message that records `/plan off`. It is in the conversation, so the model reads it
/// with the next message and `/tree` back to before it is planning again.
const PLAN_OFF: &str = "typo-plan-off";

/// `/plan off`, `/plan cancel` or `/plan stop`: leave plan mode, not something to plan.
pub(crate) fn plan_off(line: &str) -> bool {
    matches!(line.split_whitespace().collect::<Vec<_>>()[..], ["/plan", "off" | "cancel" | "stop"])
}

pub(crate) fn plan_off_note() -> json::JsonValue {
    json::object! {customType: PLAN_OFF, display: false,
    content: "Plan mode is off: the user left it. Do not build that plan unless they ask for it, and treat their next messages as usual."}
}

/// Whether a message tells Typo to stop planning and build.
pub(crate) fn go_ahead(text: &str) -> bool {
    let said = text.trim().to_lowercase();
    let mut said = said.trim_end_matches(['.', '!', ' ']);
    // "Ok, great, build it": each leading yes may stand alone or go before the go-ahead. What
    // follows still decides, so "yes, but in another file" keeps planning.
    const YES: [&str; 13] = [
        "looks good", "sounds good", "yes", "yeah", "yep", "ok", "okay", "sure", "great", "perfect", "good", "please", "now",
    ];
    let word = |text: &'_ str, word: &str| {
        text.strip_prefix(word).filter(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '\'')).map(str::len)
    };
    while let Some(rest) = YES.iter().find_map(|yes| word(said, yes)) {
        said = said[said.len() - rest..].trim_start_matches([',', '.', '!', ' ', '-', '—', '\n']);
        if said.is_empty() {
            return true;
        }
    }
    matches!(said, "y" | "go" | "build" | "do it" | "proceed" | "lgtm" | "start" | "ship it")
        || ["build it", "build this", "build as planned", "go ahead", "start building"].iter().any(|start| word(said, start).is_some())
}

/// Whether the conversation, newest entry first, is still planning: a `/plan <what>` was sent,
/// and since then nobody said to build and no file was changed. Plan mode is an instruction
/// to the model, so this is read from the conversation and nothing else is stored.
pub(crate) fn planning<'a>(newest_first: impl Iterator<Item = &'a json::JsonValue>) -> bool {
    waiting_plan(newest_first).is_some()
}

/// The `/plan` message that still waits for a go-ahead.
fn waiting_plan<'a>(newest_first: impl Iterator<Item = &'a json::JsonValue>) -> Option<&'a json::JsonValue> {
    // Only a change that worked started the build. Denied and failed calls did not, nor did one with no
    // result: Typo closed while it waited for approval, or crashed.
    let mut done = Vec::new();
    for entry in newest_first {
        if entry["type"] == "custom_message" && entry["customType"] == PLAN_OFF {
            return None;
        }
        let message = &entry["message"];
        let content = &message["content"];
        if message["role"] == "toolResult" {
            if message["isError"] != true {
                done.push(&message["toolCallId"]);
            }
        } else if message["role"] == "user" {
            let text = content.as_str().or_else(|| content.members().find_map(|part| part["text"].as_str()));
            let Some(text) = text else { continue };
            if typed_plan(text).is_some_and(|typed| typed != "/plan") {
                return Some(entry);
            }
            if go_ahead(text) {
                return None;
            }
        } else if message["role"] == "assistant"
            && content.members().any(|part| {
                part["type"] == "toolCall"
                    && done.contains(&&part["id"])
                    && starts_build(part["name"].as_str().unwrap_or(""), &part["arguments"])
            })
        {
            return None;
        }
    }
    None
}

/// Whether the yes that started a build still counts: it was for the plan still waiting, and the
/// conversation has not gone back with `/tree` to before it was given.
pub(crate) fn approval_holds<'a>(approved: &(json::JsonValue, json::JsonValue), plan: &json::JsonValue, mut branch: impl Iterator<Item = &'a json::JsonValue>) -> bool {
    approved.0 == *plan && branch.any(|entry| entry["id"] == approved.1)
}

/// Whether the call changes the project, which planning does not do. The one file planning may
/// write is the plan itself.
// ponytail: shell commands and agents are not covered; they also explore. Ask for those too if a model builds with them.
pub(crate) fn starts_build(tool: &str, arguments: &json::JsonValue) -> bool {
    matches!(tool, "edit" | "write")
        && !arguments["path"].as_str().is_some_and(|path| {
            let path = Path::new(path);
            path.extension().is_some_and(|x| x == "md" || x == "txt")
                // The word itself: EXPLANATION.md and airplane.txt are the user's files.
                && path.file_stem().is_some_and(|name| {
                    name.to_string_lossy().split(|c: char| !c.is_alphanumeric()).any(|word| ["plan", "plans"].iter().any(|plan| word.eq_ignore_ascii_case(plan)))
                })
        })
}

/// The ID of the `/plan` message, when nobody has said to build yet: the call being made would
/// start the build, so the user is asked first.
pub(crate) fn builds_too_early<'a>(mut newest_first: impl Iterator<Item = &'a json::JsonValue>) -> Option<&'a json::JsonValue> {
    // The message that makes this call does not count as a change already made.
    newest_first.find(|entry| entry["message"]["role"] == "assistant")?;
    waiting_plan(newest_first).map(|plan| &plan["id"])
}

/// Program text, not secrets: readable by others, writable only by the owner.
#[cfg(unix)]
const MODE: u32 = 0o644;

pub(crate) struct Builtin {
    pub skill: PathBuf,
    pub browser_skill: PathBuf,
    pub timp_skill: PathBuf,
    #[cfg_attr(not(test), allow(dead_code))]
    pub coordinator_agent: PathBuf,
    #[cfg_attr(not(test), allow(dead_code))]
    pub tutorial_agent: PathBuf,
    pub dream: PathBuf,
    pub plan: PathBuf,
}

/// Write any file that is missing or out of date and return the entry points. Failure (for
/// example a read-only home) means the built-ins are simply not offered.
pub(crate) fn sync(agent_dir: &Path) -> Option<Builtin> {
    let root = agent_dir.join("builtin");
    let skill = root.join("skills/typo/SKILL.md");
    let browser_skill = root.join("skills/browser/SKILL.md");
    let timp_skill = root.join("skills/timp/SKILL.md");
    let coordinator_agent = root.join("agents/coordinator.md");
    let tutorial_agent = root.join("agents/tutorial.md");
    let dream = root.join("prompts/dream.md");
    let plan = root.join("prompts/plan.md");
    // The agent folder can be anywhere, so the tutorial is told where its guide files are.
    let tutorial = TUTORIAL_AGENT.replace("{GUIDE_DIR}", &root.join("skills/typo/guide").to_string_lossy());
    let mut files = vec![
        (skill.clone(), SKILL),
        (browser_skill.clone(), BROWSER_SKILL),
        (timp_skill.clone(), TIMP_SKILL),
        (coordinator_agent.clone(), COORDINATOR_AGENT),
        (tutorial_agent.clone(), tutorial.as_str()),
        (dream.clone(), DREAM),
        (plan.clone(), PLAN),
    ];
    let topics: Vec<_> = crate::guide::names().filter_map(|name| Some((root.join(format!("skills/typo/guide/{name}.md")), crate::guide::topic(name)?))).collect();
    files.extend(topics);
    install(files)?;
    Some(Builtin {
        skill,
        browser_skill,
        timp_skill,
        coordinator_agent,
        tutorial_agent,
        dream,
        plan,
    })
}

/// Sync the FreePi workflows selected for this session mode. Hosted mode keeps
/// only the Typo-owned security workflow; bundled mode preserves project gates.
pub(crate) fn sync_freepi(
    agent_dir: &Path,
    cwd: &Path,
    mode: crate::freepi::skills::Mode,
) -> Vec<PathBuf> {
    let root=agent_dir.join("builtin/skills");
    let files=crate::freepi::skills::files(cwd,mode).into_iter()
        .map(|(rel,body)|(root.join(rel),body)).collect::<Vec<_>>();
    let entries=files.iter().filter(|(file,_)|file.ends_with("SKILL.md"))
        .map(|(file,_)|file.clone()).collect::<Vec<_>>();
    install(files).map(|()|entries).unwrap_or_default()
}

fn install(files:Vec<(PathBuf,&str)>) -> Option<()> {
    for (path, text) in files {
        if fs::read_to_string(&path).ok().as_deref() != Some(text) {
            fs::create_dir_all(path.parent()?).ok()?;
            // Whole-file replacement, so a reader never sees half a file. No `fsync`: these are copies
            // of text inside the program and are rewritten if lost, and a first start writes fourteen.
            let temporary = path.with_extension(format!("tmp.{}", std::process::id()));
            let _ = fs::remove_file(&temporary);
            let mut options = fs::OpenOptions::new();
            options.create_new(true).write(true);
            // An explicit mode, not whatever umask the process started with (0002 gave 0664).
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, MODE);
            std::io::Write::write_all(&mut options.open(&temporary).ok()?, text.as_bytes()).ok()?;
            fs::rename(&temporary, &path).ok()?;
        } else {
            // A copy written by an older version under a loose umask is tightened in place.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if fs::metadata(&path).is_ok_and(|m| m.permissions().mode() & 0o777 != MODE) {
                    let _ = fs::set_permissions(&path, fs::Permissions::from_mode(MODE));
                }
            }
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_file_is_written_once_and_left_alone_after() {
        let dir = std::env::temp_dir().join(format!("typo-builtin-{}", std::process::id()));
        let built = super::sync(&dir).expect("written");
        assert!(
            built.skill.is_file()
                && built.browser_skill.is_file()
                && built.coordinator_agent.is_file()
                && built.tutorial_agent.is_file()
                && built.dream.is_file()
        );
        // All are found by their frontmatter, so a file that does not parse would silently vanish.
        for (path, name) in [
            (&built.skill, "typo"),
            (&built.browser_skill, "browser"),
            (&built.coordinator_agent, "coordinator"),
            (&built.tutorial_agent, "tutorial"),
            (&built.dream, "dream"),
            (&built.plan, "plan"),
        ] {
            let (fields, body) = crate::resources::read_frontmatter(path).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(fields["description"].as_str().is_some_and(|d| d.len() > 20), "{name} has no description");
            assert!(body.len() > 100, "{name} is empty");
        }
        assert!(dir.join("builtin/skills/typo/guide/settings.md").is_file());
        let before = std::fs::metadata(&built.skill).unwrap().modified().unwrap();
        std::fs::write(dir.join("builtin/skills/typo/guide/hooks.md"), "stale").unwrap();
        super::sync(&dir).expect("synced again");
        assert_eq!(std::fs::metadata(&built.skill).unwrap().modified().unwrap(), before, "an unchanged file is not rewritten");
        assert_ne!(std::fs::read_to_string(dir.join("builtin/skills/typo/guide/hooks.md")).unwrap(), "stale");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_guide_file_the_tutorial_names_exists() {
        let dir = std::env::temp_dir().join(format!("typo-builtin-tutorial-{}", std::process::id()));
        let built = super::sync(&dir).expect("written");
        let text = std::fs::read_to_string(&built.tutorial_agent).unwrap();
        let guide = dir.join("builtin").join("skills/typo/guide");
        assert!(text.contains(&format!("In `{}`", guide.display())), "{text}");
        let named: Vec<_> = text.split('`').filter(|word| word.ends_with(".md")).collect();
        assert!(named.len() > 5, "{named:?}");
        for name in named {
            assert!(guide.join(name).is_file(), "the tutorial names a missing guide file: {name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Built-in skills and guide topics must stay in sync with the live harness so
    /// shipping a new mode, tool, or guide topic never leaves the `typo` skill stale.
    #[test]
    fn typo_skill_and_guides_match_the_harness() {
        let index = crate::guide::topic("index").expect("guide index");
        let tools_guide = crate::guide::topic("tools").expect("guide tools");
        let skills_guide = crate::guide::topic("skills").expect("guide skills");

        // 1. Every guide topic is listed in both the `typo` skill and `guide/index.md`.
        for name in crate::guide::names() {
            assert!(
                super::SKILL.contains(&format!("{name}.md")),
                "builtin typo SKILL.md is missing guide topic `{name}.md`"
            );
            if name != "index" {
                assert!(
                    index.contains(&format!("`{name}`")),
                    "guide/index.md is missing topic `{name}`"
                );
            }
        }

        // 2. Core harness modes, commands, and built-in skills are documented in `typo` SKILL.md.
        for required in [
            "/freehand",
            "--freehand",
            "/workflow",
            "/tutorial",
            "--tutorial",
            "/journal",
            "/agent coordinator",
            "replace_system_prompt",
            "/shells",
            "/reload",
            "/settings",
            "/dream",
            "/login",
            "/usage",
            "browser",
            "Freepi",
        ] {
            assert!(
                super::SKILL.contains(required),
                "builtin typo SKILL.md is missing `{required}`"
            );
        }

        // 3. `guide/tools.md` lists every live Freepi hosted tool, deferred workflow tools, and Freehand/shells modes.
        for tool in crate::freepi::tools::TOOL_NAMES {
            assert!(
                tools_guide.contains(&format!("`{tool}`")),
                "guide/tools.md is missing Freepi tool `{tool}`"
            );
        }
        for required in ["--freehand", "/shells", "`workflow`"] {
            assert!(
                tools_guide.contains(required),
                "guide/tools.md is missing `{required}`"
            );
        }

        // 4. `guide/skills.md` lists built-in skills, `.agents/skills/`, custom agent frontmatter, and tutorial mode.
        for required in [
            "`typo`",
            "`browser`",
            ".agents/skills/",
            "replace_system_prompt",
            "/tutorial",
            "coordinator",
            "tutorial",
        ] {
            assert!(
                skills_guide.contains(required),
                "guide/skills.md is missing `{required}`"
            );
        }
    }

    /// Modes come from the code, not the umask: a umask of 0002 once left a guide topic at 0664.
    #[cfg(unix)]
    #[test]
    fn files_are_0644_whatever_the_umask_and_loose_copies_are_tightened() {
        use std::os::unix::fs::PermissionsExt;
        const CHILD: &str = "TYPO_TEST_BUILTIN_UMASK_CHILD";
        if std::env::var_os(CHILD).is_some() {
            // The umask is per process, so this half runs alone in a child.
            rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o002));
            let dir = std::path::PathBuf::from(std::env::var_os("TYPO_TEST_BUILTIN_DIR").unwrap());
            super::sync(&dir).expect("written");
            let secrets = dir.join("builtin/skills/typo/guide/secrets.md");
            assert_eq!(std::fs::metadata(&secrets).unwrap().permissions().mode() & 0o777, 0o644);
            std::fs::set_permissions(&secrets, std::fs::Permissions::from_mode(0o664)).unwrap();
            super::sync(&dir).expect("synced again");
            assert_eq!(std::fs::metadata(&secrets).unwrap().permissions().mode() & 0o777, 0o644);
            return;
        }
        let dir = std::env::temp_dir().join(format!("typo-builtin-umask-{}", std::process::id()));
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "builtin_files::tests::files_are_0644_whatever_the_umask_and_loose_copies_are_tightened"])
            .env(CHILD, "1")
            .env("TYPO_TEST_BUILTIN_DIR", &dir)
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&output.stdout));
    }
}

#[cfg(test)]
mod typed_plan_tests {
    use super::{PLAN, go_ahead, planning, typed_plan};

    #[test]
    fn planning_lasts_until_a_go_ahead_or_a_changed_file() {
        let plan = PLAN.splitn(3, "---").nth(2).unwrap().trim().replace("$ARGUMENTS", "a divide function");
        let user = |text: &str| json::object! {message: {role: "user", content: [{type: "text", text: text}]}};
        let call = |name: &str, path: &str| {
            json::object! {message: {role: "assistant", content: [{type: "toolCall", name: name, arguments: {path: path}}]}}
        };
        let on = |oldest_first: &[&json::JsonValue]| planning(oldest_first.iter().rev().copied());
        let (start, read, saved) = (user(&plan), call("read", "src/lib.rs"), call("write", "PLAN.md"));
        let change = user("yes, but in another file");
        assert!(on(&[&start, &read, &saved, &change]));
        assert!(!on(&[&start, &user("Build it.")]));
        // A call with no result (Typo closed while it waited for approval, or crashed) built nothing.
        assert!(on(&[&start, &call("edit", "src/lib.rs")]));
        let built = json::object! {message: {role: "assistant", content: [{type: "toolCall", id: "c0", name: "edit", arguments: {path: "src/lib.rs"}}]}};
        let ok = json::object! {message: {role: "toolResult", toolCallId: "c0", isError: false, content: [{type: "text", text: "done"}]}};
        assert!(!on(&[&start, &built, &ok]));
        assert!(!on(&[&user("hello")]));
        // `/plan off` ends it without a go-ahead or a change, and a new plan starts it again.
        assert!(super::plan_off("/plan off") && super::plan_off(" /plan  cancel ") && super::plan_off("/plan stop"));
        assert!(!super::plan_off("/plan") && !super::plan_off("/plan stop the server on exit"));
        let mut off = super::plan_off_note();
        off["type"] = "custom_message".into();
        assert!(!on(&[&start, &off]));
        assert!(on(&[&start, &off, &start]));
        // A change the user denied leaves the plan waiting.
        let edit = json::object! {id: "e2", message: {role: "assistant", content: [{type: "toolCall", id: "c1", name: "edit", arguments: {path: "src/lib.rs"}}]}};
        let no = json::object! {message: {role: "toolResult", toolCallId: "c1", isError: true, content: [{type: "text", text: "The user denied this `edit` call, so it did not run."}]}};
        assert!(on(&[&start, &edit, &no]));
        // The call that would start the build is asked about, unless the user said to build.
        let early = |oldest_first: &[&json::JsonValue]| super::builds_too_early(oldest_first.iter().rev().copied()).map(json::JsonValue::to_string);
        let mut start = start.clone();
        start["id"] = "p1".into();
        assert_eq!(early(&[&start, &change, &edit]).as_deref(), Some("p1"));
        assert!(super::starts_build("write", &json::object! {path: "/x/planner/src/plan.rs"}));
        for (path, builds) in [
            ("docs/PLAN.md", false), ("my-plan.md", false), ("plan_v2.txt", false), ("PLANS.md", false),
            ("EXPLANATION.md", true), ("airplane.txt", true), ("planets.md", true), ("plan/notes.md", true),
        ] {
            assert_eq!(super::starts_build("write", &json::object! {path: path}), builds, "{path}");
        }
        assert_eq!(early(&[&start, &user("build it"), &edit]), None);
        // One yes covers the build until /tree goes back to before it.
        let yes = (json::JsonValue::from("p1"), json::JsonValue::from("e2"));
        assert!(super::approval_holds(&yes, &start["id"], [&edit, &start].into_iter()));
        assert!(!super::approval_holds(&yes, &start["id"], [&start].into_iter()));
        assert_eq!(early(&[&start, &built, &ok, &user("and a test"), &edit]), None);
        for yes in ["ok, build it", "Yes, build it please", "looks good!", "Great. Go ahead", "sure", "yes please", "Build as planned.", "Yes, build!"] {
            assert!(go_ahead(yes), "{yes}");
        }
        for no in ["yes, but in another file", "ok what about tests?", "looks good but use tabs", "don't build it", "good question", "no", "", "now what?", "build a smaller one", "don't build as planned"] {
            assert!(!go_ahead(no), "{no}");
        }
        assert!(!go_ahead("go away") && !go_ahead("build itself") && go_ahead("go ahead, please"));
    }

    #[test]
    fn an_expanded_plan_prompt_reads_as_it_was_typed() {
        let expanded = |args: &str| PLAN.splitn(3, "---").nth(2).unwrap().trim().replace("$ARGUMENTS", args);
        assert_eq!(typed_plan(&expanded("add a divide function")).as_deref(), Some("/plan add a divide function"));
        assert_eq!(typed_plan(&expanded("")).as_deref(), Some("/plan"));
        assert_eq!(typed_plan("Plan this with the user before anything is built: x"), None);
    }
}
