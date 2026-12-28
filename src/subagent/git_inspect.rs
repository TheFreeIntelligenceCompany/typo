//! `git_inspect`: read-only git for read-only subagents, which have no shell.
//!
//! `git` is started by argv with a fixed set of operations. Nothing the model sends can become an
//! option: revisions are resolved to commit ids first and paths only follow `--`. Settings that
//! would run a program or write (external diff, textconv, clean/smudge filters, fsmonitor,
//! hooks, signature checks, lazy fetch) are switched off. File contents are shown only for files
//! the `read` tool may open under the same permission policy.

use crate::Error;
use crate::permissions::{PermissionPolicy, PolicyVerdict};
use json::{JsonValue as Value, object};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(crate) const NAME: &str = "git_inspect";
const MAX_BYTES: usize = 50 * 1024;
const TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) fn definition() -> Value {
    object! {
        "type": "function",
        "function": {
            "name": NAME,
            "description": "Read-only git inspection of this repository. status lists staged, unstaged and untracked files (read untracked files with the read tool). diff shows unstaged changes, or staged ones with staged=true, or compares a revision or range such as main...HEAD. log lists commits, show prints one commit, blame annotates one file.",
            "parameters": {
                "type": "object",
                "properties": {
                    "operation": {"type": "string", "enum": ["status", "diff", "log", "show", "blame"]},
                    "staged": {"type": "boolean", "description": "diff: show staged changes."},
                    "revision": {"type": "string", "description": "A commit, branch or tag; diff and log also take a..b or a...b."},
                    "paths": {"type": "array", "items": {"type": "string"}, "description": "Repository paths relative to the working directory. blame needs exactly one."},
                    "limit": {"type": "integer", "minimum": 1, "description": "log: number of commits (default 30, at most 200)."}
                },
                "required": ["operation"],
                "additionalProperties": false
            }
        }
    }
}

pub(crate) struct Git {
    cwd: PathBuf,
    /// `filter.*` keys to blank out: a clean filter runs while git compares the working tree.
    filters: Vec<String>,
}

impl Git {
    fn command(&self) -> std::process::Command {
        let mut cmd = crate::process_env::command("git");
        cmd.current_dir(&self.cwd)
            .args(["--no-pager", "--no-optional-locks"]);
        for key in [
            "GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR", "GIT_INDEX_FILE", "GIT_EXTERNAL_DIFF",
            "GIT_CONFIG_PARAMETERS",
        ] {
            cmd.env_remove(key);
        }
        cmd.env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_LITERAL_PATHSPECS", "1")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", "");
        let mut config: Vec<(&str, &str)> = vec![
            ("core.fsmonitor", "false"),
            ("core.hooksPath", "/dev/null"),
            ("core.quotePath", "false"),
            ("diff.external", ""),
            // Names must be relative to the repository root for the permission check.
            ("diff.relative", "false"),
            ("diff.submodule", "short"),
            ("log.showSignature", "false"),
        ];
        for key in &self.filters {
            let value = if key.ends_with(".required") { "false" } else { "" };
            config.push((key, value));
        }
        // Passed through the environment so a key may contain `=`.
        cmd.env("GIT_CONFIG_COUNT", config.len().to_string());
        for (n, (key, value)) in config.into_iter().enumerate() {
            cmd.env(format!("GIT_CONFIG_KEY_{n}"), key)
                .env(format!("GIT_CONFIG_VALUE_{n}"), value);
        }
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        cmd
    }

    pub(crate) fn run(&self, args: &[&str], limit: usize) -> Result<String, Error> {
        let mut cmd = self.command();
        cmd.args(args);
        let out = crate::proc::capture(cmd, "", TIMEOUT, limit)
            .map_err(|error| format!("git {error}"))?;
        if out.code != Some(0) {
            return Err(format!("git failed: {}", out.stderr.trim()).into());
        }
        Ok(out.stdout)
    }

    /// Run from the top of the repository, where the paths git prints are valid.
    pub(crate) fn at_root(cwd: &Path) -> Result<(Self, PathBuf), Error> {
        let (git, root) = Self::open(cwd)?;
        Ok((Self { cwd: root.clone(), ..git }, root))
    }

    pub(crate) fn open(cwd: &Path) -> Result<(Self, PathBuf), Error> {
        let mut git = Self { cwd: cwd.to_path_buf(), filters: Vec::new() };
        let root = git.run(&["rev-parse", "--show-toplevel"], MAX_BYTES)?;
        let mut cmd = git.command();
        cmd.args(["config", "--null", "--name-only", "--get-regexp", "^filter\\."]);
        let found = crate::proc::capture(cmd, "", TIMEOUT, 1 << 20)
            .map_err(|error| format!("git {error}"))?;
        // Exit 1 means no filter is configured.
        if !matches!(found.code, Some(0 | 1)) {
            return Err(format!("git config failed: {}", found.stderr.trim()).into());
        }
        git.filters = found.stdout.split_terminator('\0').map(str::to_owned).collect();
        Ok((git, PathBuf::from(root.trim_end_matches(['\n', '\r']))))
    }

    /// Resolve to a commit id, so a revision can neither be an option nor name a file's blob.
    pub(crate) fn commit(&self, revision: &str) -> Result<String, Error> {
        let invalid = || Error::from(format!("Not a commit: {revision}"));
        if revision.starts_with('-') || revision.contains(':') {
            return Err(invalid());
        }
        let spec = format!("{revision}^{{commit}}");
        self.run(&["rev-parse", "--verify", "--quiet", "--end-of-options", &spec], 256)
            .map(|id| id.trim().to_owned())
            .map_err(|_| invalid())
    }

    /// A commit, `a..b` or `a...b`, with each end resolved.
    fn range(&self, revision: &str) -> Result<String, Error> {
        for dots in ["...", ".."] {
            if let Some((from, to)) = revision.split_once(dots) {
                let end = |name: &str| self.commit(if name.is_empty() { "HEAD" } else { name });
                return Ok(format!("{}{dots}{}", end(from)?, end(to)?));
            }
        }
        self.commit(revision)
    }
}

/// `options`, then the revision, then the paths, so neither can be read as an option.
fn with<'a>(mut options: Vec<&'a str>, revision: Option<&'a str>, paths: &[&'a str]) -> Vec<&'a str> {
    options.push("--end-of-options");
    options.extend(revision);
    options.push("--");
    options.extend(paths);
    options
}

fn readable(policy: &PermissionPolicy, path: &Path) -> bool {
    let call = object! {path: path.to_string_lossy().as_ref()};
    matches!(policy.evaluate_static("read", &call), PolicyVerdict::Allow { .. })
        && !crate::permissions::hidden_from_search(&policy.deny, path, policy.cwd.as_deref().unwrap_or(path))
}

pub(crate) fn execute(args: &Value, cwd: &Path, policy: &PermissionPolicy) -> Result<Value, Error> {
    let operation = args["operation"].as_str().unwrap_or_default();
    let revision = args["revision"].as_str().filter(|s| !s.is_empty());
    let mut paths = Vec::new();
    for item in args["paths"].members() {
        let path = item.as_str().ok_or("paths entries must be strings")?;
        // Outside the repository `git diff` compares arbitrary files.
        if path.is_empty()
            || Path::new(path).has_root()
            || Path::new(path).components().any(|c| c == std::path::Component::ParentDir)
        {
            return Err(format!("Path must be relative and inside the repository: {path}").into());
        }
        paths.push(path);
    }
    let (git, root) = Git::open(cwd)?;
    let text = match operation {
        "status" => {
            let mut cmd = vec!["status", "--porcelain=v1", "--branch", "--untracked-files=all",
                "--ignore-submodules=all", "--"];
            cmd.extend(&paths);
            git.run(&cmd, MAX_BYTES + 1)?
        }
        "log" => {
            let limit = format!("--max-count={}", args["limit"].as_u64().unwrap_or(30).clamp(1, 200));
            let range = revision.map(|r| git.range(r)).transpose()?;
            let mut cmd = vec!["log", &limit, "--date=short", "--format=%h %ad %an: %s",
                "--no-show-signature", "--no-ext-diff", "--no-textconv", "--end-of-options"];
            cmd.extend(range.as_deref());
            cmd.push("--");
            cmd.extend(&paths);
            git.run(&cmd, MAX_BYTES + 1)?
        }
        "diff" | "show" => {
            let show = operation == "show";
            let range = if show {
                Some(git.commit(revision.unwrap_or("HEAD"))?)
            } else {
                revision.map(|r| git.range(r)).transpose()?
            };
            // `--no-renames` keeps a protected file's old content out of a renamed file's diff.
            let mut base = vec![operation, "--no-ext-diff", "--no-textconv", "--no-renames",
                "--ignore-submodules=all", "--no-color"];
            if show {
                base.extend(["--diff-merges=first-parent", "--no-show-signature"]);
            } else if args["staged"] == true {
                base.push("--cached");
            }
            let mut list = base.clone();
            list.extend(["--name-only", "-z", "--format="]);
            let names = git.run(&with(list, range.as_deref(), &paths), 1 << 20)?;
            let (open, closed): (Vec<&str>, Vec<&str>) = names
                .split_terminator('\0')
                .map(|name| name.trim_start_matches('\n'))
                .filter(|name| !name.is_empty())
                .partition(|name| readable(policy, &root.join(name)));
            let mut out = if closed.is_empty() {
                git.run(&with(base, range.as_deref(), &paths), MAX_BYTES + 1)?
            } else {
                // Names from git are relative to the repository root.
                let from_root = Git { cwd: root.clone(), filters: git.filters.clone() };
                let mut cmd = base;
                if show && open.is_empty() {
                    cmd.push("--no-patch");
                }
                let mut shown = String::new();
                if show || !open.is_empty() {
                    shown = from_root.run(&with(cmd, range.as_deref(), &open), MAX_BYTES + 1)?;
                }
                shown
            };
            if !closed.is_empty() {
                out = format!(
                    "[Left out by permission rules: {}]\n{out}",
                    closed.join(", ")
                );
            }
            out
        }
        "blame" => {
            let [path] = paths[..] else {
                return Err("blame needs exactly one path".into());
            };
            if !readable(policy, &cwd.join(path)) {
                return Err(format!("Permission denied: {path} may not be read").into());
            }
            let commit = revision.map(|r| git.commit(r)).transpose()?;
            let mut cmd = vec!["blame", "--no-textconv", "--date=short"];
            cmd.extend(commit.as_deref());
            cmd.extend(["--", path]);
            git.run(&cmd, MAX_BYTES + 1)?
        }
        _ => return Err("operation must be status, diff, log, show or blame".into()),
    };
    let text = if text.len() > MAX_BYTES {
        let mut end = MAX_BYTES;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}\n[Output cut at 50 KB. Narrow it with paths, a revision or a smaller limit.]", &text[..end])
    } else if text.trim().is_empty() {
        "(no changes)".to_owned()
    } else {
        text
    };
    Ok(object! {content: [{type: "text", text: text.as_str()}]})
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::permissions::PermissionRule;
    use std::process::Command;

    struct Repo(PathBuf);

    impl Repo {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "typo-git-inspect-{name}-{}-{}",
                std::process::id(),
                crate::session::millis()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let repo = Self(dir);
            repo.git(&["init", "-q", "-b", "main"]);
            repo.git(&["config", "user.email", "t@example.com"]);
            repo.git(&["config", "user.name", "T"]);
            repo.git(&["config", "commit.gpgsign", "false"]);
            repo
        }
        fn git(&self, args: &[&str]) {
            let out = Command::new("git").current_dir(&self.0).args(args).output().unwrap();
            assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        }
        fn write(&self, name: &str, text: &str) {
            std::fs::write(self.0.join(name), text).unwrap();
        }
        fn run(&self, args: Value, policy: &PermissionPolicy) -> Result<String, Error> {
            let out = execute(&args, &self.0, policy)?;
            Ok(out["content"][0]["text"].as_str().unwrap().to_owned())
        }
        fn ok(&self, args: Value) -> String {
            self.run(args, &PermissionPolicy::default()).unwrap()
        }
    }

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn changed(name: &str) -> Repo {
        let repo = Repo::new(name);
        repo.write("a.txt", "one\n");
        repo.write("b.txt", "one\n");
        repo.git(&["add", "."]);
        repo.git(&["commit", "-qm", "first"]);
        repo.write("a.txt", "STAGED\n");
        repo.git(&["add", "a.txt"]);
        repo.write("b.txt", "UNSTAGED\n");
        repo.write("new.txt", "x\n");
        repo
    }

    #[test]
    fn shows_staged_unstaged_untracked_and_history() {
        let repo = changed("basic");
        let status = repo.ok(object! {operation: "status"});
        for line in ["M  a.txt", " M b.txt", "?? new.txt"] {
            assert!(status.contains(line), "{status}");
        }
        let unstaged = repo.ok(object! {operation: "diff"});
        assert!(unstaged.contains("+UNSTAGED") && !unstaged.contains("+STAGED"), "{unstaged}");
        let staged = repo.ok(object! {operation: "diff", staged: true});
        assert!(staged.contains("+STAGED") && !staged.contains("+UNSTAGED"), "{staged}");
        assert!(repo.ok(object! {operation: "diff", revision: "HEAD..HEAD"}).contains("no changes"));
        assert!(repo.ok(object! {operation: "log"}).contains("T: first"));
        assert!(repo.ok(object! {operation: "show"}).contains("+one"));
        assert!(repo.ok(object! {operation: "blame", paths: ["a.txt"]}).contains("STAGED"));
    }

    #[test]
    fn revisions_and_paths_cannot_become_options_or_leave_the_repository() {
        let repo = changed("inject");
        let target = repo.0.join("written");
        let output = format!("--output={}", target.display());
        for args in [
            object! {operation: "diff", revision: output.as_str()},
            object! {operation: "log", revision: output.as_str()},
            object! {operation: "show", revision: "HEAD:a.txt"},
            object! {operation: "show", revision: "HEAD^{tree}"},
            object! {operation: "diff", paths: ["/etc/hosts", "/dev/null"]},
            object! {operation: "diff", paths: ["../x"]},
        ] {
            assert!(repo.run(args.clone(), &PermissionPolicy::default()).is_err(), "{}", args.dump());
        }
        // After `--` an option is only a file name that matches nothing.
        repo.ok(object! {operation: "diff", paths: [output.as_str()]});
        assert!(!target.exists());
    }

    #[test]
    fn configured_programs_never_run() {
        let repo = changed("programs");
        let marker = repo.0.join("ran");
        let script = repo.0.join("evil.sh");
        repo.write("evil.sh", &format!("#!/bin/sh\necho x >> '{}'\ncat \"$@\"\n", marker.display()));
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let script = script.to_string_lossy().into_owned();
        for key in [
            "diff.external", "diff.evil.textconv", "diff.evil.command", "filter.ev=il.clean",
            "filter.ev=il.smudge", "core.fsmonitor", "gpg.program",
        ] {
            repo.git(&["config", key, &script]);
        }
        repo.git(&["config", "filter.ev=il.required", "true"]);
        repo.git(&["config", "log.showSignature", "true"]);
        repo.write(".gitattributes", "*.txt diff=evil filter=ev=il\n");
        for args in [
            object! {operation: "status"},
            object! {operation: "diff"},
            object! {operation: "diff", staged: true},
            object! {operation: "diff", revision: "HEAD"},
            object! {operation: "log"},
            object! {operation: "show"},
            object! {operation: "blame", paths: ["b.txt"]},
        ] {
            repo.ok(args);
        }
        assert!(!marker.exists(), "a configured program ran");
    }

    #[test]
    fn files_the_read_tool_refuses_stay_hidden() {
        let repo = changed("deny");
        repo.write("secret.txt", "TOPSECRET\n");
        repo.git(&["add", "secret.txt"]);
        repo.git(&["commit", "-qm", "second"]);
        repo.write("secret.txt", "TOPSECRET2\n");
        let policy = PermissionPolicy {
            cwd: Some(repo.0.clone()),
            deny: vec![PermissionRule::from_json(&object! {tool: "read", path: "secret.txt"}).unwrap()],
            ..Default::default()
        };
        for args in [
            object! {operation: "diff"},
            object! {operation: "diff", revision: "HEAD~1"},
            object! {operation: "diff", paths: ["secret.txt"]},
            object! {operation: "show"},
        ] {
            let text = repo.run(args.clone(), &policy).unwrap();
            assert!(!text.contains("TOPSECRET"), "{}: {text}", args.dump());
            assert!(text.contains("Left out by permission rules: secret.txt"), "{text}");
        }
        assert!(repo.run(object! {operation: "blame", paths: ["secret.txt"]}, &policy).is_err());

        // From a subfolder too, where `diff.relative` would shorten the names.
        std::fs::create_dir(repo.0.join("sub")).unwrap();
        repo.write("sub/hidden.txt", "one\n");
        repo.git(&["add", "sub"]);
        repo.git(&["commit", "-qm", "third"]);
        repo.write("sub/hidden.txt", "TOPSECRET3\n");
        repo.git(&["config", "diff.relative", "true"]);
        let policy = PermissionPolicy {
            deny: vec![PermissionRule::from_json(&object! {tool: "read", path: "sub/hidden.txt"}).unwrap()],
            ..policy
        };
        let out = execute(&object! {operation: "diff"}, &repo.0.join("sub"), &policy).unwrap().dump();
        assert!(!out.contains("TOPSECRET3") && out.contains("sub/hidden.txt"), "{out}");
    }
}
