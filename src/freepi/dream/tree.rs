use json::JsonValue as Value;
#[cfg(any(target_os = "linux", target_vendor = "apple"))]
use std::io::Write;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs::{self, File},
    io::Read,
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

const MAX_CONTEXT_BYTES: usize = 128 * 1024;
const MAX_TREE_CONTENT_BYTES: usize = 96 * 1024;
const MAX_FILE_BYTES: usize = 64 * 1024;
const MAX_TREE_FILES: usize = 256;
const MAX_ALWAYS_ON_CHARS: usize = 8_000;
const MAX_EXPLANATION_BYTES: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Scope {
    Project,
    Global,
}

impl Scope {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "project" => Some(Self::Project),
            "global" => Some(Self::Global),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Global => "global",
        }
    }

    fn agent_label(self) -> &'static str {
        match self {
            Self::Project => "Project (this repository)",
            Self::Global => "Global (all repositories)",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(unix)]
    mode: u32,
}

#[derive(Clone, Debug)]
struct Captured {
    text: String,
    stamp: Stamp,
}

#[derive(Clone)]
struct Change {
    scope: Scope,
    rel: String,
    before: Option<Captured>,
    after: Option<String>,
    summary: String,
    reason: String,
}

pub(super) struct Snapshot {
    project: PathBuf,
    agent: PathBuf,
    files: BTreeMap<(Scope, String), Captured>,
}

pub(super) struct Plan {
    project: PathBuf,
    agent: PathBuf,
    summary: String,
    changes: Vec<Change>,
}

impl Snapshot {
    pub(super) fn read(cwd: &Path, agent_dir: &Path) -> Result<Self, crate::Error> {
        let project = canonical_root(cwd)?;
        let agent = canonical_root(agent_dir)?;
        let mut files = BTreeMap::new();
        for (scope, root, skill_dir) in [
            (Scope::Project, &project, ".agents/skills"),
            (Scope::Global, &agent, "skills"),
        ] {
            let mut paths = vec!["AGENTS.md".to_owned()];
            enumerate_skills(root, skill_dir, &mut paths)?;
            paths.sort();
            paths.dedup();
            for rel in paths {
                if let Some(captured) = read_captured(root, scope, &rel)? {
                    files.insert((scope, rel), captured);
                    if files.len() > MAX_TREE_FILES {
                        return Err(err("Dream context has too many instruction files."));
                    }
                }
            }
        }
        let total = files
            .iter()
            .try_fold(0usize, |sum, (_, file)| sum.checked_add(file.text.len()))
            .ok_or_else(|| err("Dream context size overflowed."))?;
        if total > MAX_TREE_CONTENT_BYTES {
            return Err(err(
                "Dream instruction files exceed the 96 KiB source budget.",
            ));
        }
        let snapshot = Self {
            project,
            agent,
            files,
        };
        if snapshot.context().len() > MAX_CONTEXT_BYTES {
            return Err(err("Dream instruction context exceeds the 128 KiB limit."));
        }
        Ok(snapshot)
    }

    pub(super) fn context(&self) -> String {
        let mut out = String::new();
        for (scope, rel, captured) in self.iter_files() {
            let text = crate::freepi::import::redact(&captured.text);
            let text = crate::secret_command::redact(&text).unwrap_or(text);
            let _ = writeln!(out, "## {}: {rel}", scope.agent_label());
            let _ = writeln!(out, "```\n{text}\n```\n");
        }
        out
    }

    pub(super) fn propose(&self, raw: &str) -> Result<Plan, crate::Error> {
        if raw.len() > 512 * 1024 {
            return Err(err("Dream proposal exceeds the 512 KiB input limit."));
        }
        let proposal = parse_proposal(raw)?;
        if proposal.keep_base {
            return Ok(Plan {
                project: self.project.clone(),
                agent: self.agent.clone(),
                summary: proposal.summary,
                changes: Vec::new(),
            });
        }
        let mut after = self.files.clone();
        let mut changes = Vec::with_capacity(proposal.edits.len());
        let mut seen = BTreeSet::new();
        let mut explained = BTreeSet::new();

        for edit in &proposal.edits {
            let explanation = proposal
                .changes
                .iter()
                .find(|change| change.scope == edit.scope && change.rel == edit.rel)
                .ok_or_else(|| err("Each Dream edit needs one matching change explanation."))?;
            let key = (edit.scope, edit.rel.clone());
            if !seen.insert(key.clone()) {
                return Err(err("Dream proposal repeats a file path."));
            }
            if !explained.insert((explanation.scope, explanation.rel.clone())) {
                return Err(err("Dream proposal repeats a change explanation."));
            }
            let before = self.files.get(&key).cloned();
            if before
                .as_ref()
                .is_some_and(|existing| has_credential_or_placeholder(&existing.text))
            {
                return Err(err(
                    "Dream cannot edit a file containing credential values.",
                ));
            }
            let next = match edit.action.as_str() {
                "delete" => {
                    if before.is_none() || explanation.action != "remove" {
                        return Err(err("Dream removal does not match an existing file."));
                    }
                    None
                }
                "write" => {
                    let content = edit
                        .content
                        .as_ref()
                        .ok_or_else(|| err("Dream write is missing file content."))?;
                    if has_credential_or_placeholder(content) {
                        return Err(err(
                            "Dream proposal contains credential or placeholder text.",
                        ));
                    }
                    let expected_action = if before.is_some() { "update" } else { "add" };
                    if explanation.action != expected_action {
                        return Err(err("Dream change action does not match the file state."));
                    }
                    Some(content.clone())
                }
                _ => return Err(err("Dream edit action must be write or delete.")),
            };
            if next.as_ref() == before.as_ref().map(|file| &file.text) {
                return Err(err("Dream proposal contains an unchanged file edit."));
            }
            if let Some(text) = &next {
                validate_path(&edit.rel, edit.scope)?;
                after.insert(
                    key.clone(),
                    Captured {
                        text: text.clone(),
                        stamp: Stamp {
                            len: text.len() as u64,
                            modified: None,
                            #[cfg(unix)]
                            dev: 0,
                            #[cfg(unix)]
                            ino: 0,
                            #[cfg(unix)]
                            mode: 0o600,
                        },
                    },
                );
            } else {
                after.remove(&key);
            }
            if let Some(text) = &next
                && text.len() > MAX_FILE_BYTES
            {
                return Err(err(
                    "Dream proposal file exceeds the 64 KiB per-file limit.",
                ));
            }
            changes.push(Change {
                scope: edit.scope,
                rel: edit.rel.clone(),
                before,
                after: next,
                summary: explanation.summary.clone(),
                reason: explanation.reason.clone(),
            });
        }
        if explained.len() != proposal.changes.len() {
            return Err(err(
                "Dream proposal contains an unmatched change explanation.",
            ));
        }
        validate_tree(&self.files, &mut after)?;
        let explanations: BTreeMap<_, _> = changes
            .into_iter()
            .map(|change| ((change.scope, change.rel.clone()), change))
            .collect();
        let keys: BTreeSet<_> = self.files.keys().chain(after.keys()).cloned().collect();
        let mut changes = Vec::new();
        for key in keys {
            let before = self.files.get(&key).cloned();
            let next = after.get(&key).map(|file| file.text.clone());
            if before.as_ref().map(|file| &file.text) == next.as_ref() {
                continue;
            }
            let explained = explanations.get(&key);
            changes.push(Change {
                scope: key.0,
                rel: key.1,
                before,
                after: next,
                summary: explained.map_or_else(
                    || "Add the automatically generated skill trigger.".into(),
                    |change| change.summary.clone(),
                ),
                reason: explained.map_or_else(
                    || "This skill needs a trigger in AGENTS.md to be discoverable.".into(),
                    |change| change.reason.clone(),
                ),
            });
        }
        Ok(Plan {
            project: self.project.clone(),
            agent: self.agent.clone(),
            summary: proposal.summary,
            changes,
        })
    }

    fn iter_files(&self) -> impl Iterator<Item = (Scope, &str, &Captured)> {
        self.files
            .iter()
            .map(|((scope, rel), file)| (*scope, rel.as_str(), file))
    }
}

struct Edit {
    scope: Scope,
    rel: String,
    action: String,
    content: Option<String>,
}

struct Explanation {
    scope: Scope,
    rel: String,
    action: String,
    summary: String,
    reason: String,
}

struct Proposal {
    keep_base: bool,
    summary: String,
    edits: Vec<Edit>,
    changes: Vec<Explanation>,
}

fn err(message: impl Into<String>) -> crate::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, message.into()).into()
}

fn canonical_root(path: &Path) -> Result<PathBuf, crate::Error> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(err("Dream root must be a real directory."));
    }
    Ok(path.canonicalize()?)
}

fn validate_path(rel: &str, scope: Scope) -> Result<(), crate::Error> {
    if rel.is_empty()
        || rel.contains('\\')
        || rel.starts_with('/')
        || rel.ends_with('/')
        || rel
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || Path::new(rel)
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(err("Dream path must be a clean relative path."));
    }
    if rel == "AGENTS.md" {
        return Ok(());
    }
    let skill_root = match scope {
        Scope::Project => ".agents/skills/",
        Scope::Global => "skills/",
    };
    let Some(rest) = rel.strip_prefix(skill_root) else {
        return Err(err(
            "Dream proposal includes a path outside its allowed tree.",
        ));
    };
    let parts = rest.split('/').collect::<Vec<_>>();
    if parts.len() == 2 && is_slug(parts[0]) && parts[1] == "SKILL.md" {
        return Ok(());
    }
    if parts.len() == 3 && is_slug(parts[0]) && parts[1] == "scripts" && is_script_name(parts[2]) {
        return Ok(());
    }
    Err(err(
        "Dream proposal includes a path outside its allowed tree.",
    ))
}

fn enumerate_skills(
    root: &Path,
    skill_dir: &str,
    out: &mut Vec<String>,
) -> Result<(), crate::Error> {
    check_directory_components(root, skill_dir)?;
    let directory = root.join(skill_dir);
    let metadata = match fs::symlink_metadata(&directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(err("Dream skill directory is not a regular directory."));
    }
    for entry in fs::read_dir(&directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !is_slug(name) {
            continue;
        }
        let skill = format!("{skill_dir}/{name}");
        let metadata = fs::symlink_metadata(entry.path())?;
        if metadata.file_type().is_symlink() {
            return Err(err("Dream refuses a linked skill directory."));
        }
        if !metadata.is_dir() {
            continue;
        }
        out.push(format!("{skill}/SKILL.md"));
        let scripts = entry.path().join("scripts");
        match fs::symlink_metadata(&scripts) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(err("Dream refuses a linked skill scripts directory."));
            }
            Ok(metadata) if metadata.is_dir() => {
                for script in fs::read_dir(&scripts)? {
                    let script = script?;
                    let Some(filename) = script.file_name().to_str().map(str::to_owned) else {
                        continue;
                    };
                    let metadata = fs::symlink_metadata(script.path())?;
                    if metadata.file_type().is_symlink() {
                        return Err(err("Dream refuses a linked skill script."));
                    }
                    if metadata.is_file() && is_script_name(&filename) {
                        out.push(format!("{skill}/scripts/{filename}"));
                    }
                }
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn check_directory_components(root: &Path, rel: &str) -> Result<(), crate::Error> {
    let mut path = root.to_owned();
    for component in rel.split('/') {
        path.push(component);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(err("Dream refuses a linked skill directory."));
            }
            Ok(metadata) if !metadata.is_dir() => {
                return Err(err("Dream skill path is not a directory."));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn is_slug(slug: &str) -> bool {
    let Some(first) = slug.as_bytes().first() else {
        return false;
    };
    (first.is_ascii_lowercase() || first.is_ascii_digit())
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

fn is_script_name(name: &str) -> bool {
    let Some((base, ext)) = name.rsplit_once('.') else {
        return false;
    };
    !base.is_empty()
        && matches!(ext, "py" | "sh" | "ts" | "js")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

fn read_captured(root: &Path, scope: Scope, rel: &str) -> Result<Option<Captured>, crate::Error> {
    validate_path(rel, scope)?;
    let path = root.join(rel);
    let file = match open_read(root, rel) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES as u64 {
        return Err(err("Dream instruction file is not a bounded regular file."));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 {
            return Err(err("Dream refuses a hard-linked instruction file."));
        }
    }
    #[cfg(windows)]
    if winapi_util::file::information(&file)?.number_of_links() != 1 {
        return Err(err("Dream refuses a hard-linked instruction file."));
    }
    let captured_stamp = stamp(&metadata);
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_FILE_BYTES {
        return Err(err(
            "Dream instruction file exceeds the 64 KiB per-file limit.",
        ));
    }
    let text =
        String::from_utf8(bytes).map_err(|_| err("Dream instruction files must be UTF-8."))?;
    let check = open_read(root, rel)?;
    if stamp(&check.metadata()?) != captured_stamp
        || !crate::permissions::same_open_file(&check, &path)
    {
        return Err(err(
            "Dream instruction file changed while it was being read.",
        ));
    }
    Ok(Some(Captured {
        text,
        stamp: captured_stamp,
    }))
}

fn stamp(metadata: &fs::Metadata) -> Stamp {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Stamp {
            len: metadata.len(),
            modified: metadata.modified().ok(),
            dev: metadata.dev(),
            ino: metadata.ino(),
            mode: metadata.mode() & 0o777,
        }
    }
    #[cfg(not(unix))]
    {
        Stamp {
            len: metadata.len(),
            modified: metadata.modified().ok(),
        }
    }
}

fn open_read(root: &Path, rel: &str) -> std::io::Result<File> {
    #[cfg(unix)]
    {
        use rustix::fs::{Mode, OFlags, open, openat};
        let flags = OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::RDONLY;
        let mut folder = open(root, flags, Mode::empty())?;
        let parts = rel.split('/').collect::<Vec<_>>();
        for part in &parts[..parts.len().saturating_sub(1)] {
            folder = openat(&folder, *part, flags, Mode::empty())?;
        }
        let file = openat(
            &folder,
            *parts.last().unwrap_or(&""),
            OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::RDONLY,
            Mode::empty(),
        )?;
        Ok(File::from(file))
    }
    #[cfg(not(unix))]
    {
        let path = root.join(rel);
        check_no_links(root, rel)?;
        File::open(path)
    }
}

#[cfg(not(unix))]
fn check_no_links(root: &Path, rel: &str) -> std::io::Result<()> {
    let mut path = root.to_owned();
    let parts = rel.split('/').collect::<Vec<_>>();
    for (index, part) in parts.iter().enumerate() {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "linked Dream path",
                ));
            }
            Ok(metadata) if index + 1 < parts.len() && !metadata.is_dir() => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "invalid Dream parent",
                ));
            }
            Ok(_) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

impl Plan {
    pub(super) fn review(&self) -> String {
        if self.changes.is_empty() {
            return "No instruction or skill files would change.".into();
        }
        let mut out = String::new();
        if !self.summary.is_empty() {
            let _ = writeln!(out, "{}\n", self.summary);
        }
        for change in &self.changes {
            let action = match (&change.before, &change.after) {
                (None, Some(_)) => "Add",
                (Some(_), None) => "Remove",
                (Some(_), Some(_)) => "Update",
                (None, None) => continue,
            };
            let _ = writeln!(
                out,
                "{}: {action} {} — {}",
                change.scope.agent_label(),
                change.rel,
                change.summary
            );
            if !change.reason.is_empty() {
                let _ = writeln!(out, "Why: {}", change.reason);
            }
            if let Some(content) = &change.after {
                let _ = writeln!(out, "Exact new file text:\n---\n{content}\n---");
            } else {
                let _ = writeln!(out, "Exact action: remove this file.");
            }
        }
        out
    }

    pub(super) fn unchanged(&self) -> bool {
        self.changes.is_empty()
    }

    pub(super) fn apply(self) -> Result<String, crate::Error> {
        if self.changes.is_empty() {
            return Ok("No instruction or skill files changed.".into());
        }
        apply_plan(self)
    }
}

#[cfg(any(target_os = "linux", target_vendor = "apple"))]
fn apply_plan(plan: Plan) -> Result<String, crate::Error> {
    for change in &plan.changes {
        let root = root_for(&plan, change.scope);
        let current = read_captured(root, change.scope, &change.rel)?;
        if !same_capture(current.as_ref(), change.before.as_ref()) {
            return Err(err(format!(
                "{} changed during review; run /dream again.",
                change.rel
            )));
        }
    }

    let needs_backup = plan.changes.iter().any(|change| change.before.is_some());
    let backup_id = if needs_backup {
        Some(crate::session::uuid()?)
    } else {
        None
    };
    if let Some(id) = &backup_id {
        for change in &plan.changes {
            let Some(before) = &change.before else {
                continue;
            };
            let rel = format!("dream-backups/{id}/{}/{}", change.scope.label(), change.rel);
            write_new_file(&plan.agent, &rel, before.text.as_bytes())?;
        }
    }

    let mut applied: Vec<(Change, Option<Stamp>)> = Vec::new();
    for change in &plan.changes {
        let root = root_for(&plan, change.scope);
        match replace_file(
            root,
            &change.rel,
            change.before.as_ref(),
            change.after.as_deref(),
        ) {
            Ok(stamp) => applied.push((change.clone(), stamp)),
            Err(error) => {
                let mut rollback_failures = Vec::new();
                for (done, installed) in applied.into_iter().rev() {
                    let expected = match (&done.after, installed) {
                        (Some(content), Some(stamp)) => Some(Captured {
                            text: content.clone(),
                            stamp,
                        }),
                        _ => None,
                    };
                    if replace_file(
                        root_for(&plan, done.scope),
                        &done.rel,
                        expected.as_ref(),
                        done.before.as_ref().map(|file| file.text.as_str()),
                    )
                    .is_err()
                    {
                        rollback_failures.push(format!("{}:{}", done.scope.label(), done.rel));
                    }
                }
                let backup = backup_id
                    .as_deref()
                    .map(|id| format!(" Backup: {}/dream-backups/{id}.", plan.agent.display()))
                    .unwrap_or_default();
                if rollback_failures.is_empty() {
                    return Err(err(format!("Could not apply Dream plan: {error}.{backup}")));
                }
                return Err(err(format!(
                    "Dream apply failed and could not restore {}. Inspect the backup at {}.",
                    rollback_failures.join(", "),
                    backup_id.as_deref().map_or_else(
                        || "the project and agent folders".to_owned(),
                        |id| plan
                            .agent
                            .join("dream-backups")
                            .join(id)
                            .display()
                            .to_string()
                    )
                )));
            }
        }
    }

    let backup = backup_id.map_or_else(
        || "No previous files needed backups.".to_owned(),
        |id| {
            format!(
                "Backups: {}",
                plan.agent.join("dream-backups").join(id).display()
            )
        },
    );
    Ok(format!(
        "Applied {} instruction file change(s). {backup}",
        plan.changes.len()
    ))
}

#[cfg(not(any(target_os = "linux", target_vendor = "apple")))]
fn apply_plan(_plan: Plan) -> Result<String, crate::Error> {
    Err(err(
        "Safe Dream file replacement is unavailable on this platform.",
    ))
}

fn root_for(plan: &Plan, scope: Scope) -> &Path {
    match scope {
        Scope::Project => &plan.project,
        Scope::Global => &plan.agent,
    }
}

fn same_capture(actual: Option<&Captured>, expected: Option<&Captured>) -> bool {
    match (actual, expected) {
        (None, None) => true,
        (Some(actual), Some(expected)) => {
            actual.text == expected.text && actual.stamp == expected.stamp
        }
        _ => false,
    }
}

#[cfg(any(target_os = "linux", target_vendor = "apple"))]
fn replace_file(
    root: &Path,
    rel: &str,
    expected: Option<&Captured>,
    desired: Option<&str>,
) -> Result<Option<Stamp>, crate::Error> {
    use rustix::fs::{AtFlags, Mode, OFlags, RenameFlags, openat, renameat_with, unlinkat};

    let (parent, name) = open_parent(root, rel, desired.is_some())?;
    let current = read_named(&parent, &name)?;
    if !same_capture(current.as_ref(), expected) {
        return Err(err(format!("{} changed during Dream apply.", rel)));
    }
    if desired.is_none() && expected.is_none() {
        return Ok(None);
    }

    let suffix = crate::session::uuid()?;
    let temporary = format!(".typo-dream-{suffix}.tmp");
    if let Some(content) = desired {
        let mode = expected.map_or(0o600, |file| {
            #[cfg(unix)]
            {
                file.stamp.mode
            }
            #[cfg(not(unix))]
            {
                let _ = file;
                0o600
            }
        });
        let mut file = File::from(openat(
            &parent,
            temporary.as_str(),
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            Mode::from_bits_truncate(mode as _),
        )?);
        if let Err(error) = file
            .write_all(content.as_bytes())
            .and_then(|()| file.sync_all())
        {
            drop(file);
            return Err(error.into());
        }
        let new_stamp = stamp(&file.metadata()?);
        drop(file);
        if expected.is_none() {
            if let Err(error) = renameat_with(
                &parent,
                temporary.as_str(),
                &parent,
                name.as_str(),
                RenameFlags::NOREPLACE,
            ) {
                remove_temp_if_matches(&parent, &temporary, &new_stamp, content);
                return Err(error.into());
            }
            return Ok(Some(new_stamp));
        }

        if let Err(error) = renameat_with(
            &parent,
            temporary.as_str(),
            &parent,
            name.as_str(),
            RenameFlags::EXCHANGE,
        ) {
            remove_temp_if_matches(&parent, &temporary, &new_stamp, content);
            return Err(error.into());
        }
        let displaced = read_named(&parent, &temporary)?;
        if same_capture(displaced.as_ref(), expected) {
            let _ = unlinkat(&parent, temporary.as_str(), AtFlags::empty());
            return Ok(Some(new_stamp));
        }
        let at_target = read_named(&parent, &name)?;
        if at_target.as_ref().is_some_and(|file| {
            file.stamp == new_stamp && file.text.as_bytes() == content.as_bytes()
        }) {
            if renameat_with(
                &parent,
                temporary.as_str(),
                &parent,
                name.as_str(),
                RenameFlags::EXCHANGE,
            )
            .is_ok()
            {
                let restored = read_named(&parent, &name)?;
                let moved = read_named(&parent, &temporary)?;
                if same_capture(restored.as_ref(), expected)
                    && moved.as_ref().is_some_and(|file| {
                        file.stamp == new_stamp && file.text.as_bytes() == content.as_bytes()
                    })
                {
                    let _ = unlinkat(&parent, temporary.as_str(), AtFlags::empty());
                    return Err(err(format!("{} changed during Dream apply.", rel)));
                }
            }
            return Err(err(format!(
                "{} changed during Dream apply; displaced user data remains recoverable at {}.",
                rel,
                root.join(rel)
                    .parent()
                    .unwrap_or(root)
                    .join(&temporary)
                    .display()
            )));
        }
        return Err(err(format!(
            "{} changed during Dream apply; the previous file remains recoverable at {}.",
            rel,
            root.join(rel)
                .parent()
                .unwrap_or(root)
                .join(&temporary)
                .display()
        )));
    }

    renameat_with(
        &parent,
        name.as_str(),
        &parent,
        temporary.as_str(),
        RenameFlags::NOREPLACE,
    )?;
    let moved = read_named(&parent, &temporary)?;
    if same_capture(moved.as_ref(), expected) {
        if unlinkat(&parent, temporary.as_str(), AtFlags::empty()).is_ok() {
            return Ok(None);
        }
        if renameat_with(
            &parent,
            temporary.as_str(),
            &parent,
            name.as_str(),
            RenameFlags::NOREPLACE,
        )
        .is_ok()
        {
            return Err(err(format!("Could not remove {} safely.", rel)));
        }
        return Err(err(format!(
            "Could not remove {}; the previous file remains recoverable at {}.",
            rel,
            root.join(rel)
                .parent()
                .unwrap_or(root)
                .join(&temporary)
                .display()
        )));
    }
    if read_named(&parent, &name)?.is_none() {
        if renameat_with(
            &parent,
            temporary.as_str(),
            &parent,
            name.as_str(),
            RenameFlags::NOREPLACE,
        )
        .is_ok()
        {
            return Err(err(format!("{} changed during Dream apply.", rel)));
        }
    }
    Err(err(format!(
        "{} changed during Dream apply; displaced user data remains recoverable at {}.",
        rel,
        root.join(rel)
            .parent()
            .unwrap_or(root)
            .join(&temporary)
            .display()
    )))
}

#[cfg(any(target_os = "linux", target_vendor = "apple"))]
fn write_new_file(root: &Path, rel: &str, contents: &[u8]) -> Result<(), crate::Error> {
    #[cfg(unix)]
    {
        use rustix::fs::{Mode, OFlags, RenameFlags, openat, renameat_with};
        let (parent, name) = open_parent(root, rel, true)?;
        let temporary = format!(".typo-dream-backup-{}.tmp", crate::session::uuid()?);
        let mut file = File::from(openat(
            &parent,
            temporary.as_str(),
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            Mode::RUSR | Mode::WUSR,
        )?);
        if let Err(error) = file.write_all(contents).and_then(|()| file.sync_all()) {
            drop(file);
            return Err(error.into());
        }
        let temp_stamp = stamp(&file.metadata()?);
        drop(file);
        if let Err(error) = renameat_with(
            &parent,
            temporary.as_str(),
            &parent,
            name.as_str(),
            RenameFlags::NOREPLACE,
        ) {
            remove_temp_if_matches(
                &parent,
                &temporary,
                &temp_stamp,
                std::str::from_utf8(contents).unwrap_or_default(),
            );
            return Err(error.into());
        }
        Ok(())
    }
}

#[cfg(unix)]
fn open_parent(
    root: &Path,
    rel: &str,
    create: bool,
) -> Result<(std::os::fd::OwnedFd, String), crate::Error> {
    use rustix::fs::{Mode, OFlags, mkdirat, open, openat};
    let flags = OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::RDONLY;
    let mut folder = open(root, flags, Mode::empty())?;
    let parts = rel.split('/').collect::<Vec<_>>();
    if parts.is_empty() {
        return Err(err("Dream path is empty."));
    }
    for part in &parts[..parts.len() - 1] {
        folder = match openat(&folder, *part, flags, Mode::empty()) {
            Ok(folder) => folder,
            Err(error) if create && error == rustix::io::Errno::NOENT => {
                match mkdirat(&folder, *part, Mode::RUSR | Mode::WUSR | Mode::XUSR) {
                    Ok(()) | Err(rustix::io::Errno::EXIST) => {}
                    Err(error) => return Err(error.into()),
                }
                openat(&folder, *part, flags, Mode::empty())?
            }
            Err(error) => return Err(error.into()),
        };
    }
    Ok((folder, parts[parts.len() - 1].to_owned()))
}

#[cfg(unix)]
fn read_named(parent: &std::os::fd::OwnedFd, name: &str) -> Result<Option<Captured>, crate::Error> {
    use rustix::fs::{Mode, OFlags, openat};
    let fd = match openat(
        parent,
        name,
        OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::RDONLY,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(error) if error == rustix::io::Errno::NOENT => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let file = File::from(fd);
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES as u64 {
        return Err(err("Dream target is not a bounded regular file."));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 {
            return Err(err("Dream refuses a hard-linked instruction file."));
        }
    }
    let stamp = stamp(&metadata);
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_FILE_BYTES {
        return Err(err("Dream target exceeds the 64 KiB file limit."));
    }
    Ok(Some(Captured {
        text: String::from_utf8(bytes).map_err(|_| err("Dream files must be UTF-8."))?,
        stamp,
    }))
}

#[cfg(unix)]
fn remove_temp_if_matches(
    parent: &std::os::fd::OwnedFd,
    name: &str,
    expected: &Stamp,
    content: &str,
) {
    use rustix::fs::{AtFlags, unlinkat};
    if read_named(parent, name)
        .is_ok_and(|file| file.is_some_and(|file| file.stamp == *expected && file.text == content))
    {
        let _ = unlinkat(parent, name, AtFlags::empty());
    }
}

fn has_credential_or_placeholder(text: &str) -> bool {
    crate::freepi::import::redact(text) != text
        || crate::secret_command::redact(text).is_some()
        || text.contains("[REDACTED]")
        || text.contains("[redacted]")
        || text.contains("[[TYPOSHIELD:")
        || text.contains("[secret ")
}

fn parse_proposal(raw: &str) -> Result<Proposal, crate::Error> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(err("Dream returned an empty proposal."));
    }
    let mut candidates = Vec::new();
    if let Some(start) = trimmed.find("```")
        && let Some(end) = trimmed[start + 3..].find("```")
    {
        let body = &trimmed[start + 3..start + 3 + end];
        let body = body
            .strip_prefix("json\n")
            .or_else(|| body.strip_prefix("json\r\n"))
            .unwrap_or(body);
        candidates.push(body.trim());
    }
    if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}'))
        && end > start
    {
        candidates.push(&trimmed[start..=end]);
    }
    candidates.push(trimmed);
    for candidate in candidates {
        let Ok(value) = json::parse(candidate) else {
            continue;
        };
        if let Ok(proposal) = parse_proposal_value(&value) {
            return Ok(proposal);
        }
    }
    Err(err("Dream returned an invalid or unsupported proposal."))
}

fn parse_proposal_value(value: &Value) -> Result<Proposal, crate::Error> {
    let keep_base = value["keepBase"]
        .as_bool()
        .ok_or_else(|| err("Dream proposal is missing keepBase."))?;
    let summary = value["summary"].as_str().unwrap_or("").trim().to_owned();
    if summary.len() > 4 * 1024 {
        return Err(err("Dream summary exceeds the 4 KiB limit."));
    }
    let edits_value = &value["edits"];
    let changes_value = &value["changes"];
    if !edits_value.is_array() || !changes_value.is_array() {
        return Err(err("Dream proposal changes and edits must be arrays."));
    }
    let edits: Vec<_> = edits_value.members().collect();
    let explanations: Vec<_> = changes_value.members().collect();
    if keep_base != edits.is_empty() || edits.len() != explanations.len() {
        return Err(err(
            "Dream proposal keepBase, changes, and edits do not match.",
        ));
    }
    if edits.len() > MAX_TREE_FILES {
        return Err(err("Dream proposal has too many file edits."));
    }
    let mut parsed_edits = Vec::with_capacity(edits.len());
    for edit in edits {
        let scope = Scope::parse(edit["scope"].as_str().unwrap_or(""))
            .ok_or_else(|| err("Dream edit has an unknown scope."))?;
        let rel = edit["path"]
            .as_str()
            .filter(|path| !path.trim().is_empty())
            .ok_or_else(|| err("Dream edit has no path."))?
            .to_owned();
        validate_path(&rel, scope)?;
        let action = edit["action"]
            .as_str()
            .ok_or_else(|| err("Dream edit has no action."))?
            .to_owned();
        if !matches!(action.as_str(), "write" | "delete") {
            return Err(err("Dream edit action must be write or delete."));
        }
        let content = if action == "write" {
            Some(
                edit["content"]
                    .as_str()
                    .ok_or_else(|| err("Dream write is missing file content."))?
                    .to_owned(),
            )
        } else {
            None
        };
        parsed_edits.push(Edit {
            scope,
            rel,
            action,
            content,
        });
    }
    let mut parsed_changes = Vec::with_capacity(explanations.len());
    let mut explanation_bytes = 0usize;
    for explanation in explanations {
        let scope = Scope::parse(explanation["scope"].as_str().unwrap_or(""))
            .ok_or_else(|| err("Dream change has an unknown scope."))?;
        let rel = explanation["path"]
            .as_str()
            .filter(|path| !path.trim().is_empty())
            .ok_or_else(|| err("Dream change has no path."))?
            .to_owned();
        validate_path(&rel, scope)?;
        let explanation_action = explanation["action"]
            .as_str()
            .ok_or_else(|| err("Dream change has no action."))?
            .to_owned();
        if !matches!(explanation_action.as_str(), "add" | "update" | "remove") {
            return Err(err("Dream change action is invalid."));
        }
        let summary = explanation["summary"]
            .as_str()
            .filter(|text| !text.trim().is_empty())
            .ok_or_else(|| err("Dream change needs a summary."))?
            .trim()
            .to_owned();
        let reason = explanation["reason"]
            .as_str()
            .filter(|text| !text.trim().is_empty())
            .ok_or_else(|| err("Dream change needs a reason."))?
            .trim()
            .to_owned();
        explanation_bytes = explanation_bytes
            .checked_add(summary.len())
            .and_then(|size| size.checked_add(reason.len()))
            .ok_or_else(|| err("Dream explanation size overflowed."))?;
        if explanation_bytes > MAX_EXPLANATION_BYTES {
            return Err(err("Dream explanations exceed the 16 KiB limit."));
        }
        if has_credential_or_placeholder(&summary) || has_credential_or_placeholder(&reason) {
            return Err(err(
                "Dream explanation contains credential or placeholder text.",
            ));
        }
        parsed_changes.push(Explanation {
            scope,
            rel,
            action: explanation_action,
            summary,
            reason,
        });
    }
    Ok(Proposal {
        keep_base,
        summary,
        edits: parsed_edits,
        changes: parsed_changes,
    })
}

fn validate_tree(
    before: &BTreeMap<(Scope, String), Captured>,
    after: &mut BTreeMap<(Scope, String), Captured>,
) -> Result<(), crate::Error> {
    let total = after
        .values()
        .try_fold(0usize, |sum, file| sum.checked_add(file.text.len()))
        .ok_or_else(|| err("Dream tree size overflowed."))?;
    if after.len() > MAX_TREE_FILES || total > MAX_TREE_CONTENT_BYTES {
        return Err(err("Dream proposal exceeds the 96 KiB source budget."));
    }
    for scope in [Scope::Project, Scope::Global] {
        let agents_key = (scope, "AGENTS.md".to_owned());
        let old_agents = before.get(&agents_key).map(|file| file.text.as_str());
        let new_agents = after.get(&agents_key).map(|file| file.text.clone());
        if old_agents.is_some_and(|old| !old.trim().is_empty())
            && new_agents
                .as_deref()
                .is_none_or(|new| new.trim().is_empty())
        {
            return Err(err("Dream cannot empty or remove an existing AGENTS.md."));
        }
        if new_agents
            .as_ref()
            .is_some_and(|text| text.chars().count() > MAX_ALWAYS_ON_CHARS)
        {
            return Err(err("Dream AGENTS.md exceeds the 8,000 character limit."));
        }
        let skill_root = match scope {
            Scope::Project => ".agents/skills/",
            Scope::Global => "skills/",
        };
        let skill_names: BTreeSet<String> = after
            .keys()
            .filter_map(|(entry_scope, rel)| {
                if *entry_scope != scope {
                    return None;
                }
                let rest = rel.strip_prefix(skill_root)?;
                let (name, tail) = rest.split_once('/')?;
                (tail == "SKILL.md").then(|| name.to_owned())
            })
            .collect();
        for name in skill_names {
            let skill_path = format!("{skill_root}{name}/SKILL.md");
            let content = after
                .get(&(scope, skill_path.clone()))
                .map(|file| file.text.clone())
                .unwrap_or_default();
            let (front_name, description) = skill_frontmatter(&content);
            if description.trim().is_empty() {
                return Err(err("Every skill SKILL.md needs a YAML description."));
            }
            if has_credential_or_placeholder(&description) {
                return Err(err(
                    "Dream cannot copy credential or placeholder text into AGENTS.md.",
                ));
            }
            if front_name.as_deref().is_some_and(|found| found != name) {
                return Err(err("Skill frontmatter name must match its directory."));
            }
            let agents = after
                .get(&agents_key)
                .map(|file| file.text.clone())
                .unwrap_or_default();
            if !mentions_name(&agents, &name) {
                if has_credential_or_placeholder(&agents) {
                    return Err(err(
                        "Dream cannot add a skill trigger to an AGENTS.md containing credentials.",
                    ));
                }
                let clean_description = description
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .trim_end_matches('.')
                    .to_owned();
                let trigger = match scope {
                    Scope::Project => {
                        format!("- When {clean_description}, read `{skill_path}` and follow it.")
                    }
                    Scope::Global => {
                        format!("- When {clean_description}, load the `{name}` skill.")
                    }
                };
                let next = if agents.trim().is_empty() {
                    format!("{trigger}\n")
                } else {
                    format!("{}\n{trigger}\n", agents.trim_end())
                };
                if next.chars().count() <= MAX_ALWAYS_ON_CHARS {
                    after.insert(
                        agents_key.clone(),
                        Captured {
                            stamp: Stamp {
                                len: next.len() as u64,
                                modified: None,
                                #[cfg(unix)]
                                dev: 0,
                                #[cfg(unix)]
                                ino: 0,
                                #[cfg(unix)]
                                mode: 0o600,
                            },
                            text: next,
                        },
                    );
                } else {
                    return Err(err(
                        "Dream skill needs an AGENTS.md trigger, but the budget is full.",
                    ));
                }
            }
            let references = referenced_scripts(&content);
            for file in references {
                let rel = format!("{skill_root}{name}/scripts/{file}");
                if !after.contains_key(&(scope, rel)) {
                    return Err(err(
                        "A skill references a script that is missing from the proposal.",
                    ));
                }
            }
        }
    }
    Ok(())
}

fn skill_frontmatter(content: &str) -> (Option<String>, String) {
    use yaml_rust::YamlLoader;
    let content = content
        .strip_prefix('\u{feff}')
        .unwrap_or(content)
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let Some(body) = content.strip_prefix("---") else {
        return (None, String::new());
    };
    let Some((yaml, _)) = body.split_once("\n---") else {
        return (None, String::new());
    };
    let yaml = yaml.trim_start_matches('\n');
    if crate::resources::yaml_too_deep(yaml) {
        return (None, String::new());
    }
    let Ok(mut docs) = YamlLoader::load_from_str(yaml) else {
        return (None, String::new());
    };
    let Some(doc) = docs.pop() else {
        return (None, String::new());
    };
    (
        doc["name"].as_str().map(str::to_owned),
        doc["description"].as_str().unwrap_or("").trim().to_owned(),
    )
}

fn mentions_name(text: &str, name: &str) -> bool {
    text.match_indices(name).any(|(start, found)| {
        let before = text[..start].chars().next_back();
        let after = text[start + found.len()..].chars().next();
        !before.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
            && !after.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
    })
}

fn referenced_scripts(content: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for (index, _) in content.match_indices("scripts/") {
        let tail = &content[index + "scripts/".len()..];
        let name: String = tail
            .chars()
            .take_while(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
            .collect();
        if is_script_name(&name) {
            found.insert(name);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    fn temp_root(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "typo-dream-tree-{label}-{}",
            crate::session::uuid().unwrap()
        ));
        fs::create_dir(&root).unwrap();
        root
    }

    fn proposal(path: &str, content: &str) -> String {
        proposal_edit(path, "write", "update", Some(content))
    }

    fn proposal_edit(
        path: &str,
        edit_action: &str,
        change_action: &str,
        content: Option<&str>,
    ) -> String {
        serde_json::json!({
            "keepBase": false,
            "summary": "Keep the verified instruction change.",
            "changes": [{
                "scope": "project",
                "path": path,
                "action": change_action,
                "summary": "Add the verified command rule.",
                "reason": "The user corrected this command during the session."
            }],
            "edits": [{
                "scope": "project",
                "path": path,
                "action": edit_action,
                "content": content
            }]
        })
        .to_string()
    }

    fn keep_base_proposal() -> String {
        serde_json::json!({
            "keepBase": true,
            "summary": "No durable instruction change was justified.",
            "changes": [],
            "edits": []
        })
        .to_string()
    }

    fn contains_file_text(dir: &Path, text: &str) -> bool {
        fs::read_dir(dir).unwrap().any(|entry| {
            let path = entry.unwrap().path();
            if path.is_dir() {
                contains_file_text(&path, text)
            } else {
                fs::read_to_string(path).is_ok_and(|content| content == text)
            }
        })
    }

    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    #[test]
    fn review_shows_exact_text_and_apply_backs_up_the_replaced_file() {
        let root = temp_root("apply");
        let project = root.join("project");
        let agent = root.join("agent");
        fs::create_dir(&project).unwrap();
        fs::create_dir(&agent).unwrap();
        fs::write(project.join("AGENTS.md"), "Old project rules.\n").unwrap();
        fs::write(agent.join("AGENTS.md"), "Global rules stay as written.\n").unwrap();

        let snapshot = Snapshot::read(&project, &agent).unwrap();
        assert!(snapshot.context().contains("Old project rules."));
        assert!(snapshot.context().contains("Global rules stay as written."));
        let plan = snapshot
            .propose(&proposal("AGENTS.md", "New project rules.\n"))
            .unwrap();
        assert!(!plan.unchanged());
        assert!(plan.review().contains("New project rules."));
        assert!(!plan.review().contains("Global rules stay as written."));

        let report = plan.apply().unwrap();
        assert_eq!(
            fs::read_to_string(project.join("AGENTS.md")).unwrap(),
            "New project rules.\n"
        );
        assert_eq!(
            fs::read_to_string(agent.join("AGENTS.md")).unwrap(),
            "Global rules stay as written.\n"
        );
        assert!(report.to_ascii_lowercase().contains("backup"));
        let backup_root = agent.join("dream-backups");
        assert!(fs::read_dir(backup_root).unwrap().next().is_some());
        assert!(contains_file_text(
            &agent.join("dream-backups"),
            "Old project rules.\n"
        ));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn proposal_rejects_traversal_and_stale_snapshot_preserves_concurrent_edit() {
        let root = temp_root("stale");
        let project = root.join("project");
        let agent = root.join("agent");
        fs::create_dir(&project).unwrap();
        fs::create_dir(&agent).unwrap();
        fs::write(project.join("AGENTS.md"), "Original rules.\n").unwrap();

        let snapshot = Snapshot::read(&project, &agent).unwrap();
        assert!(
            snapshot
                .propose(&proposal("../outside.md", "Escape.\n"))
                .is_err()
        );

        let snapshot = Snapshot::read(&project, &agent).unwrap();
        let plan = snapshot
            .propose(&proposal("AGENTS.md", "Proposed rules.\n"))
            .unwrap();
        fs::write(project.join("AGENTS.md"), "Concurrent user edit.\n").unwrap();
        assert!(plan.apply().is_err());
        assert_eq!(
            fs::read_to_string(project.join("AGENTS.md")).unwrap(),
            "Concurrent user edit.\n"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn keep_base_proposal_is_a_noop() {
        let root = temp_root("keep");
        let project = root.join("project");
        let agent = root.join("agent");
        fs::create_dir(&project).unwrap();
        fs::create_dir(&agent).unwrap();
        fs::write(project.join("AGENTS.md"), "Original.\n").unwrap();
        let plan = Snapshot::read(&project, &agent)
            .unwrap()
            .propose(&keep_base_proposal())
            .unwrap();
        assert!(plan.unchanged());
        assert!(plan.review().contains("No instruction or skill files"));
        plan.apply().unwrap();
        assert_eq!(
            fs::read_to_string(project.join("AGENTS.md")).unwrap(),
            "Original.\n"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_credential_and_shield_placeholders_in_replacements() {
        let root = temp_root("secrets");
        let project = root.join("project");
        let agent = root.join("agent");
        fs::create_dir(&project).unwrap();
        fs::create_dir(&agent).unwrap();
        fs::write(project.join("AGENTS.md"), "Original rules.\n").unwrap();
        let snapshot = Snapshot::read(&project, &agent).unwrap();
        assert!(
            snapshot
                .propose(&proposal(
                    "AGENTS.md",
                    "New: [[TYPOSHIELD:deadbeef:1:SECRET]].\n"
                ))
                .is_err()
        );
        assert!(
            snapshot
                .propose(&proposal("AGENTS.md", "api_key=synthetic-secret-value\n"))
                .is_err()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    #[test]
    fn auto_trigger_is_included_in_the_reviewed_plan() {
        let root = temp_root("trigger");
        let project = root.join("project");
        let agent = root.join("agent");
        fs::create_dir(&project).unwrap();
        fs::create_dir(&agent).unwrap();
        fs::write(project.join("AGENTS.md"), "Project guide.\n").unwrap();
        let path = ".agents/skills/build-check/SKILL.md";
        let content = "---\nname: build-check\ndescription: Run verified build commands.\n---\n\nUse the repository build instructions.\n";

        let plan = Snapshot::read(&project, &agent)
            .unwrap()
            .propose(&proposal_edit(path, "write", "add", Some(content)))
            .unwrap();
        assert!(
            plan.review()
                .contains("read `.agents/skills/build-check/SKILL.md`")
        );
        assert!(plan.review().contains("Run verified build commands"));
        plan.apply().unwrap();
        let agents = fs::read_to_string(project.join("AGENTS.md")).unwrap();
        assert!(agents.contains("build-check"));
        assert!(project.join(path).is_file());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    #[test]
    fn removed_skill_has_a_reversible_backup() {
        let root = temp_root("remove");
        let project = root.join("project");
        let agent = root.join("agent");
        fs::create_dir(&project).unwrap();
        fs::create_dir(&agent).unwrap();
        fs::write(
            project.join("AGENTS.md"),
            "Existing project instructions.\n",
        )
        .unwrap();
        let rel = ".agents/skills/old-workflow/SKILL.md";
        let file = project.join(rel);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let old =
            "---\nname: old-workflow\ndescription: Use the old workflow.\n---\n\nOld details.\n";
        fs::write(&file, old).unwrap();

        let plan = Snapshot::read(&project, &agent)
            .unwrap()
            .propose(&proposal_edit(rel, "delete", "remove", None))
            .unwrap();
        assert!(plan.review().contains("Exact action: remove this file."));
        let report = plan.apply().unwrap();
        assert!(!file.exists());
        assert!(report.contains("Backups:"));
        assert!(contains_file_text(&agent.join("dream-backups"), old));
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn windows_existing_file_apply_fails_closed() {
        let root = temp_root("windows");
        let project = root.join("project");
        let agent = root.join("agent");
        fs::create_dir(&project).unwrap();
        fs::create_dir(&agent).unwrap();
        fs::write(project.join("AGENTS.md"), "Original.\n").unwrap();
        let plan = Snapshot::read(&project, &agent)
            .unwrap()
            .propose(&proposal("AGENTS.md", "Replacement.\n"))
            .unwrap();
        assert!(plan.apply().is_err());
        assert_eq!(
            fs::read_to_string(project.join("AGENTS.md")).unwrap(),
            "Original.\n"
        );
        fs::remove_dir_all(root).unwrap();
    }
}
