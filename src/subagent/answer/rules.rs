//! Hard rules for one tool call: which tools and keys, which paths, which text.

use json::JsonValue as Value;
use std::path::{Component, Path, PathBuf};

/// The longest call the coordinator is shown, not counting a written file's content.
pub(crate) const MAX_CALL_CHARS: usize = 6000;
/// The longest file content `write` may carry to be judged.
pub(crate) const MAX_CONTENT_CHARS: usize = 40_000;

/// Characters that are invisible or change the direction of text: what the user reads
/// would not be what runs.
pub(crate) fn hidden_char(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
            | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}'
            | '\u{3164}' | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

/// Spaces that `tools::resolve_path` turns into plain ones: a name holding one is not
/// opened as written.
fn odd_space(c: char) -> bool {
    matches!(c, '\u{00a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}')
}

/// Text that hides something. File text (`write` content, `edit` text) may hold line
/// breaks (`\n`, `\r\n`) and tabs; nothing else may hold any control character.
pub(crate) fn hides(text: &str, file_text: bool) -> bool {
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let allowed = file_text && (c == '\n' || c == '\t' || (c == '\r' && chars.peek() == Some(&'\n')));
        if !allowed && hidden_char(c) {
            return true;
        }
    }
    false
}

/// The keys each built-in tool may carry. Any other key (an alias such as `file_path`,
/// another working folder, an environment) goes to the user.
const TOOL_KEYS: &[(&str, &[&str])] = &[
    ("read", &["path", "offset", "limit"]),
    ("ls", &["path", "limit"]),
    ("grep", &["pattern", "path", "glob", "ignoreCase", "literal", "context", "limit"]),
    ("find", &["pattern", "path", "limit"]),
    ("edit", &["path", "edits"]),
    ("write", &["path", "content"]),
    ("bash", &["command", "description", "timeout", "background", "label"]),
];

/// Whether the arguments hold a hidden character anywhere, file text treated as file text.
fn hidden_in(tool: &str, args: &Value) -> bool {
    let plain = |v: &Value| v.as_str().is_some_and(|s| hides(s, false));
    args.entries().any(|(key, value)| {
        hides(key, false)
            || match (tool, key) {
                ("write", "content") => value.as_str().is_some_and(|s| hides(s, true)),
                ("edit", "edits") => value.members().any(|edit| edit.entries().any(|(k, v)| hides(k, false) || v.as_str().is_some_and(|s| hides(s, true)))),
                _ => plain(value),
            }
    })
}

/// An `edit` must be a list of `{oldText, newText}` text pairs.
fn edits_shape(args: &Value) -> bool {
    let edits = &args["edits"];
    edits.is_array()
        && !edits.is_empty()
        && edits.members().all(|e| e.is_object() && e.len() == 2 && e["oldText"].is_string() && e["newText"].is_string())
}

/// Why a call must go to the user, or `None` when the coordinator may answer it.
/// `mode_only` is the child's `modeOnly` field: true only when nothing but the permission
/// mode asked, about Typo's own built-in tool. Missing means false.
pub(crate) fn must_ask_user(tool: &str, args: &Value, cwd: &Path, mode_only: bool) -> Option<String> {
    super::repo::one_question(|| judge(tool, args, cwd, mode_only))
}

fn judge(tool: &str, args: &Value, cwd: &Path, mode_only: bool) -> Option<String> {
    if !mode_only {
        return Some("A permission rule, a hook or a tool Typo does not provide asks for this.".into());
    }
    // Only a message past the parent gets here; the person decides, and is told why.
    if tool == "send_message" {
        return Some("Messaging another agent can continue a finished one, which spends money, so you decide.".into());
    }
    let Some((_, keys)) = TOOL_KEYS.iter().find(|(name, _)| *name == tool) else {
        return Some(format!("`{}` is not a tool Typo checks for its agents.", super::short(tool, 40)));
    };
    if !args.is_object() || args.entries().any(|(key, _)| !keys.contains(&key)) {
        return Some("The call has settings Typo does not check.".into());
    }
    // A written file's content is judged on its own size; everything else on the call's.
    let mut rest = args.clone();
    let content = rest.remove("content");
    if rest.dump().chars().count() > MAX_CALL_CHARS {
        return Some("The call is too long to check.".into());
    }
    if content.as_str().is_some_and(|c| c.chars().count() > MAX_CONTENT_CHARS) {
        return Some("The file is too long to check.".into());
    }
    if hidden_in(tool, args) {
        let mut others = args.clone();
        others.remove("command");
        if tool == "bash" && !hidden_in(tool, &others) && args["command"].as_str().is_some_and(|c| !hides(c, true)) {
            return Some("The command has several lines or a tab, so Typo cannot check it for you.".into());
        }
        return Some("The call holds invisible or direction-changing characters.".into());
    }
    let Ok(root) = std::fs::canonicalize(cwd) else {
        return Some("The agent's folder could not be found.".into());
    };
    if crate::permissions::destructive_violation(tool, args).is_some() {
        return Some("It could delete or overwrite work.".into());
    }
    if crate::permissions::credential_violation_in(tool, args, cwd, None).is_some() {
        return Some("It touches credentials.".into());
    }
    if crate::permissions::writes_own_config(args, cwd, None) {
        return Some("It changes Typo's own settings.".into());
    }
    let text = |key: &str| match &args[key] {
        Value::Null => Ok(None),
        v => v.as_str().map(Some).ok_or(()),
    };
    let (Ok(path), Ok(pattern), Ok(glob)) = (text("path"), text("pattern"), text("glob")) else {
        return Some("The call has settings Typo does not check.".into());
    };
    match tool {
        "bash" => {
            if !matches!(args["background"], Value::Null | Value::Boolean(false)) {
                return Some("It keeps running in the background.".into());
            }
            match args["command"].as_str() {
                Some(command) => super::shell::command_problem(command, &root),
                None => Some("The command is missing.".into()),
            }
        }
        "write" if !args["content"].is_string() => Some("The call has settings Typo does not check.".into()),
        "edit" if !edits_shape(args) => Some("The call has settings Typo does not check.".into()),
        "read" | "edit" | "write" => match path {
            Some(path) => file_problem(path, cwd, &root, tool),
            None => Some("The call names no file.".into()),
        },
        // `ls`, `grep` and `find` look in the agent's folder when no path is given; their
        // only other key that names files is the glob, checked as written.
        _ => file_problem(path.unwrap_or("."), cwd, &root, tool)
            .or_else(|| if tool == "find" { pattern.and_then(|p| path_problem(p, &root)) } else { None })
            .or_else(|| glob.and_then(|g| path_problem(g, &root))),
    }
}

/// A path a file tool will open, judged as the tool itself resolves it (`tools::read_path`
/// for `read`, `tools::resolve_path` for the rest): no second reading of the text.
fn file_problem(raw: &str, cwd: &Path, root: &Path, tool: &str) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    // The tools read these as mentions, links or pasted names, not as the text says.
    if raw.starts_with('@') || lower.starts_with("file:") || raw.chars().any(odd_space) || raw.starts_with('~') || raw.contains('$') {
        return Some("The path is written in a form Typo does not check.".into());
    }
    // The tools collapse `..` as text, the system after following links: they can differ.
    if Path::new(raw).components().any(|c| c == Component::ParentDir) {
        return Some("The path goes up a folder with `..`.".into());
    }
    let opened = if tool == "read" { crate::tools::read_path(cwd, raw) } else { crate::tools::resolve_path(cwd, raw) };
    let Ok(opened) = opened else {
        return Some("The path could not be resolved.".into());
    };
    absolute_problem(&opened, root).or_else(|| {
        if !matches!(tool, "edit" | "write") {
            return None;
        }
        // A link is judged by the file it opens as well as by its own name.
        written_name_problem(&opened)
            .or_else(|| std::fs::canonicalize(&opened).ok().and_then(|real| written_name_problem(&real)))
            .or_else(|| linked_protected(&opened, root))
    })
}

/// A protected name in the agent's folder or the project's top folder that is a link to
/// `opened`: writing the target changes the protected file.
pub(crate) fn linked_protected(opened: &Path, root: &Path) -> Option<String> {
    let target = std::fs::canonicalize(opened).ok()?;
    let top = root.ancestors().find(|d| std::fs::symlink_metadata(d.join(".git")).is_ok());
    for dir in std::iter::once(root).chain(top) {
        for entry in std::fs::read_dir(dir).ok()?.flatten() {
            let link = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_symlink())
                && std::fs::canonicalize(&link).is_ok_and(|real| real == target)
                && let Some(why) = protected_name(&link)
            {
                return Some(why);
            }
        }
    }
    None
}

/// A path as a shell command sees it: the text joined to the agent's folder.
pub(crate) fn path_problem(raw: &str, root: &Path) -> Option<String> {
    if raw.is_empty() || raw.starts_with('~') || raw.contains(['$', '\0']) || raw.chars().any(hidden_char) {
        return Some(outside());
    }
    if Path::new(raw).components().any(dotted) {
        return Some(hidden());
    }
    // `missing/../x` cannot be resolved by the file system, so it is not judged.
    let joined = root.join(raw);
    if Path::new(raw).components().any(|c| c == Component::ParentDir) && std::fs::canonicalize(&joined).is_err() {
        return Some(outside());
    }
    absolute_problem(&joined, root)
}

fn outside() -> String {
    "It reaches outside the agent's folder.".to_owned()
}

fn hidden() -> String {
    "It touches a hidden file or folder, where settings, hooks and secrets live.".to_owned()
}

pub(crate) fn dotted(part: Component) -> bool {
    matches!(part, Component::Normal(name) if name.to_string_lossy().starts_with('.'))
}

/// An absolute path inside the agent's folder after every link, with no part that starts
/// with a dot. A link that leads nowhere, or in a loop, counts as outside.
pub(crate) fn absolute_problem(path: &Path, root: &Path) -> Option<String> {
    // Resolve the deepest part that exists; whatever follows must be plain names.
    let mut existing = path;
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    let resolved = loop {
        match std::fs::canonicalize(existing) {
            Ok(real) => break real,
            Err(_) if std::fs::symlink_metadata(existing).is_ok() => return Some(outside()),
            Err(_) => {
                let Some(name) = existing.file_name() else { return Some(outside()) };
                rest.push(name.to_owned());
                let Some(parent) = existing.parent() else { return Some(outside()) };
                existing = parent;
            }
        }
    };
    if rest.iter().any(|n| n == ".." || n == ".") {
        return Some(outside());
    }
    let full: PathBuf = rest.iter().rev().fold(resolved, |p, n| p.join(n));
    let Ok(inner) = full.strip_prefix(root) else { return Some(outside()) };
    inner.components().any(dotted).then(hidden)
}

/// Instruction files Typo and other agents load, matched in any case.
fn instruction_file(name: &str) -> bool {
    crate::system_prompt::CONTEXT_FILES
        .iter()
        .chain(crate::system_prompt::PROMPT_FILES.iter())
        .chain(["GEMINI.md", "CONTEXT.md", "SKILL.md"].iter())
        .any(|known| known.eq_ignore_ascii_case(name))
}

/// What git takes for a repository folder: these four side by side.
const BARE_PARTS: [&str; 4] = ["HEAD", "config", "objects", "refs"];

/// A file or folder a permitted command would later run or read as settings: instruction
/// files, cargo's build script, toolchain, manifest and lock file, and the parts of a
/// repository beside the others. `path` is where it would be created or changed.
pub(crate) fn written_name_problem(path: &Path) -> Option<String> {
    protected_name(path).or_else(|| super::repo::hooks_folder_problem(path))
}

/// The name part of [`written_name_problem`]: no git or settings are read.
fn protected_name(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    // A file system may fold case or normalise (`AGENTſ.md` opens `AGENTS.md` on macOS):
    // a name that is not ASCII is judged in every form it could take.
    if !name.is_ascii() {
        use unicode_normalization::UnicodeNormalization;
        let forms = [name.to_lowercase(), name.to_uppercase(), name.nfkc().collect(), name.nfkd().collect::<String>().to_uppercase()];
        for form in forms {
            let ascii: String = form.chars().filter(char::is_ascii).collect();
            for candidate in [form.as_str(), ascii.as_str()] {
                if candidate != name && candidate.is_ascii() && !candidate.is_empty()
                    && let Some(why) = protected_name(&path.with_file_name(candidate))
                {
                    return Some(why);
                }
            }
        }
    }
    if instruction_file(&name) {
        return Some("It changes instructions that Typo or other agents load.".into());
    }
    let lower = name.to_ascii_lowercase();
    if matches!(lower.as_str(), "build.rs" | "rust-toolchain" | "rust-toolchain.toml") {
        return Some("It changes how cargo builds the project.".into());
    }
    // A manifest can name any file as its build script (`build = "x.rs"`), and the lock
    // file picks which published crates, with their build scripts, are used.
    if matches!(lower.as_str(), "cargo.toml" | "cargo.lock") {
        return Some("It changes what cargo builds and runs.".into());
    }
    // `HEAD` alone makes git take a folder for a repository (`commondir` names the rest),
    // and `config.worktree` holds settings that run commands.
    if ["HEAD", "commondir", "config.worktree"].iter().any(|p| p.eq_ignore_ascii_case(&name)) {
        return Some("It would make a folder look like a git repository.".into());
    }
    if let Some(part) = BARE_PARTS.iter().find(|p| p.eq_ignore_ascii_case(&name)) {
        let parent = path.parent()?;
        let beside = BARE_PARTS.iter().filter(|p| *p != part).any(|p| std::fs::symlink_metadata(parent.join(p)).is_ok());
        if beside {
            return Some("It would make a folder look like a git repository.".into());
        }
    }
    None
}
