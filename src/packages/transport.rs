//! Run the configured npm client and operate on managed Git checkouts.
use super::source::Source;
use crate::Error;
use json::JsonValue as Value;
use node_semver::{Range, Version};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn run(cmd: &mut Command) -> Result<String, Error> {
    let output = cmd.stdin(Stdio::null()).output()?;
    if !output.status.success() {
        return Err(format!(
            "{}: {}",
            cmd.get_program().to_string_lossy(),
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}
/// Hide the user and password of an HTTP URL before printing it.
pub(crate) fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let http = rest[..at].ends_with("http") || rest[..at].ends_with("https");
        let (head, tail) = rest.split_at(at + 3);
        out.push_str(head);
        let authority = tail
            .find(|c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace())
            .unwrap_or(tail.len());
        rest = tail;
        if http && let Some(user_end) = tail[..authority].rfind('@') {
            out.push_str("***");
            rest = &tail[user_end..];
        }
    }
    out.push_str(rest);
    out
}

fn git_command(cwd: &Path, args: &[&str]) -> Command {
    let mut command = crate::process_env::command("git");
    command
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args);
    // A git hook or alias exports these, and they would point the command at the
    // user's repository instead of the package checkout.
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_NAMESPACE",
    ] {
        command.env_remove(name);
    }
    command
}
fn git(cwd: &Path, args: &[&str]) -> Result<String, Error> {
    run(&mut git_command(cwd, args))
}
fn git_mutate(cwd: &Path, args: &[&str]) -> Result<(), Error> {
    let mut command = git_command(cwd, args);
    command.stdin(Stdio::null());
    let status = command.status()?;
    if status.success() {
        return Ok(());
    }
    let code = status
        .code()
        .map_or_else(|| "null".to_owned(), |code| code.to_string());
    Err(redact(&format!("Error: git {} failed with code {code}", args.join(" "))).into())
}
fn dependency_args(name: &str) -> &'static [&'static str] {
    match name {
        "bun" => &["install", "--omit=dev", "--omit=peer"],
        "pnpm" => &[
            "install",
            "--prod",
            "--config.auto-install-peers=false",
            "--config.strict-peer-dependencies=false",
            "--config.strict-dep-builds=false",
        ],
        "npm" => &["install", "--omit=dev", "--legacy-peer-deps"],
        _ => &["install"],
    }
}

pub(super) struct Npm {
    command: String,
    args: Vec<String>,
    name: String,
    inherit_stdio: bool,
    output_to_stderr: bool,
}
impl Npm {
    pub(super) fn new(settings: &Value) -> Result<Self, Error> {
        let mut words = Vec::new();
        for s in settings.members() {
            words.push(s.as_str().ok_or("Invalid npmCommand argument")?.to_owned());
        }
        if words.is_empty() {
            words.push("npm".into());
        }
        let command = words.remove(0);
        if command.is_empty() {
            return Err("Invalid empty npmCommand".into());
        }
        let basename = |s: &str| {
            Path::new(s)
                .file_name()
                .and_then(|f| f.to_str())
                .unwrap_or(s)
                .trim_end_matches(".cmd")
                .trim_end_matches(".exe")
                .to_owned()
        };
        let mut name = basename(&command);
        if let Some(i) = words.iter().rposition(|s| s == "--") {
            if let Some(pm) = words.get(i + 1) {
                name = basename(pm);
            }
        } else if !matches!(name.as_str(), "npm" | "pnpm" | "bun") {
            let mut names: Vec<_> = words
                .iter()
                .map(|s| basename(s))
                .filter(|s| matches!(s.as_str(), "npm" | "pnpm" | "bun"))
                .collect();
            names.sort();
            names.dedup();
            if names.len() > 1 {
                return Err("Ambiguous npmCommand package managers".into());
            }
            if let Some(n) = names.pop() {
                name = n;
            }
        }
        Ok(Self {
            command,
            args: words,
            name,
            inherit_stdio: false,
            output_to_stderr: false,
        })
    }
    pub(super) fn with_inherited_stdio(mut self) -> Self {
        self.inherit_stdio = true;
        self
    }
    pub(super) fn with_startup_stdio(mut self, redirect: bool) -> Self {
        self.inherit_stdio = true;
        self.output_to_stderr = redirect;
        self
    }
    fn command(&self, dir: &Path, args: &[&str]) -> Command {
        let mut command = crate::process_env::command(&self.command);
        command.args(&self.args).args(args).current_dir(dir);
        command
    }
    fn run(&self, dir: &Path, args: &[&str]) -> Result<String, Error> {
        run(&mut self.command(dir, args))
    }
    fn mutate(&self, dir: &Path, args: &[&str]) -> Result<(), Error> {
        if !self.inherit_stdio {
            return self.run(dir, args).map(|_| ());
        }
        let mut command = self.command(dir, args);
        if self.output_to_stderr {
            #[cfg(unix)]
            let stderr = {
                use std::os::fd::AsFd;
                std::io::stderr().as_fd().try_clone_to_owned()?
            };
            #[cfg(windows)]
            let stderr = {
                use std::os::windows::io::AsHandle;
                std::io::stderr().as_handle().try_clone_to_owned()?
            };
            command.stdin(Stdio::null()).stdout(Stdio::from(stderr));
        }
        let status = command.status()?;
        if status.success() {
            return Ok(());
        }
        let code = status
            .code()
            .map_or_else(|| "null".to_owned(), |code| code.to_string());
        let arguments = self
            .args
            .iter()
            .map(String::as_str)
            .chain(args.iter().copied())
            .collect::<Vec<_>>()
            .join(" ");
        Err(redact(&format!(
            "Error: {} {arguments} failed with code {code}",
            self.command
        ))
        .into())
    }
    pub(super) fn install(&self, root: &Path, specs: &[&str]) -> Result<(), Error> {
        ignore(root)?;
        create(
            root.join("package.json"),
            b"{\n  \"name\": \"pi-extensions\",\n  \"private\": true\n}",
        )?;
        let mut args = vec!["install"];
        args.extend_from_slice(specs);
        let path = root.to_str().ok_or("Invalid npm installation path")?;
        match self.name.as_str() {
            "bun" => args.extend(["--cwd", path, "--omit=peer"]),
            "pnpm" => args.extend([
                "--prefix",
                path,
                "--config.auto-install-peers=false",
                "--config.strict-peer-dependencies=false",
                "--config.strict-dep-builds=false",
            ]),
            _ => args.extend(["--prefix", path, "--legacy-peer-deps"]),
        }
        self.mutate(Path::new("."), &args)
    }
    pub(super) fn remove(&self, root: &Path, name: &str) -> Result<(), Error> {
        if root.exists() {
            let path = root.to_str().ok_or("Invalid installation path")?;
            let mut args = vec![
                "uninstall",
                name,
                if self.name == "bun" {
                    "--cwd"
                } else {
                    "--prefix"
                },
                path,
            ];
            if !matches!(self.name.as_str(), "bun" | "pnpm") {
                args.push("--legacy-peer-deps");
            }
            self.mutate(Path::new("."), &args)?;
        }
        Ok(())
    }
    fn deps(&self, dir: &Path) -> Result<(), Error> {
        if dir.join("package.json").is_file() {
            self.mutate(dir, dependency_args(&self.name))?;
        }
        Ok(())
    }
    pub(super) fn needs_update(
        &self,
        dir: &Path,
        spec: &str,
        wanted: Option<&str>,
        installed: &Path,
    ) -> bool {
        let Some(version) = version(installed) else {
            return true;
        };
        let query = self.command(dir, &["view", spec, "version", "--json"]);
        crate::connection::bounded_command(query, std::time::Duration::from_secs(10))
            .ok()
            .and_then(|s| json::parse(&s).ok())
            .and_then(|v| {
                v.as_str().and_then(|s| Version::parse(s).ok()).or_else(|| {
                    v.members()
                        .filter_map(|m| Version::parse(m.as_str()?).ok())
                        .filter(|v| satisfies(v, wanted))
                        .max()
                })
            })
            .is_none_or(|latest| latest > version)
    }
    pub(super) fn legacy(&self, cwd: &Path, name: &str) -> Option<PathBuf> {
        if self.name == "pnpm" {
            let output = self
                .run(cwd, &["list", "-g", "--depth", "0", "--json"])
                .ok()?;
            let entries = json::parse(&output).ok()?;
            for entry in entries.members() {
                if let Some(path) = entry["dependencies"][name]["path"].as_str() {
                    let path = PathBuf::from(path);
                    if path.is_absolute() && path.exists() {
                        return Some(path);
                    }
                }
            }
        }
        let root = if self.name == "bun" {
            PathBuf::from(self.run(cwd, &["pm", "bin", "-g"]).ok()?)
                .parent()?
                .join("install/global/node_modules")
        } else {
            PathBuf::from(self.run(cwd, &["root", "-g"]).ok()?)
        };
        if !root.is_absolute() {
            return None;
        }
        let p = root.join(name);
        p.exists().then_some(p)
    }
}
fn create(path: PathBuf, body: &[u8]) -> Result<(), Error> {
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => file.write_all(body)?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
fn ignore(dir: &Path) -> Result<(), Error> {
    fs::create_dir_all(dir)?;
    create(dir.join(".gitignore"), b"*\n!.gitignore\n")
}
pub(super) fn version(dir: &Path) -> Option<Version> {
    let manifest = fs::read_to_string(dir.join("package.json")).ok()?;
    let json = json::parse(manifest.trim_start_matches('\u{feff}')).ok()?;
    Version::parse(json["version"].as_str()?).ok()
}
pub(super) fn exact(v: &str) -> bool {
    Version::parse(v.trim()).is_ok()
}
pub(super) fn matches(installed: &Path, wanted: Option<&str>) -> bool {
    let Some(version) = version(installed) else {
        return false;
    };
    satisfies(&version, wanted)
}
fn satisfies(version: &Version, wanted: Option<&str>) -> bool {
    wanted
        .and_then(|spec| Range::parse(spec).ok())
        .is_none_or(|range| range.satisfies(version))
}
pub(super) fn git_update_marker(target: &Path) -> PathBuf {
    git_marker(target, "update")
}
/// Present from before the first clone until its dependencies are installed.
pub(super) fn git_install_marker(target: &Path) -> PathBuf {
    git_marker(target, "install")
}
fn git_marker(target: &Path, operation: &str) -> PathBuf {
    target.with_file_name(format!(
        ".{}.pi-{operation}-incomplete",
        target
            .file_name()
            .expect("managed checkout name")
            .to_string_lossy()
    ))
}

fn repair_git_dependencies(target: &Path, npm: &Npm) -> Result<(), Error> {
    let Ok(manifest) = fs::read_to_string(target.join("package.json")) else {
        return Ok(());
    };
    let Ok(pkg) = json::parse(manifest.trim_start_matches('\u{feff}')) else {
        return Ok(());
    };
    let missing = pkg["dependencies"].entries().any(|(name, _)| {
        let path = Path::new(name);
        path.components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
            && !target.join("node_modules").join(path).exists()
    });
    if missing {
        npm.deps(target)?;
    }
    Ok(())
}

fn fetch_git_target(target: &Path, reference: Option<&str>) -> Result<String, Error> {
    if let Some(reference) = reference {
        // A short commit id installs, but a server has no ref of that name to fetch.
        if reference.len() < 40
            && reference.bytes().all(|b| b.is_ascii_hexdigit())
            && git(target, &["ls-remote", "--exit-code", "origin", reference]).is_err()
        {
            git_mutate(target, &["fetch", "origin"])?;
            let commit = format!("{reference}^{{commit}}");
            return git(target, &["rev-parse", "--verify", &commit])
                .ok()
                .filter(|id| id.starts_with(&reference.to_ascii_lowercase()))
                .ok_or_else(|| {
                    format!("No commit or ref \"{reference}\" in the repository. Install it again with a full commit id or a tag.").into()
                });
        }
        git_mutate(target, &["fetch", "origin", reference])?;
        return Ok("FETCH_HEAD".into());
    }
    let upstream = git(target, &["rev-parse", "--abbrev-ref", "@{upstream}"]).ok();
    let (branch, target_ref) =
        if let Some(branch) = upstream.as_deref().and_then(|s| s.strip_prefix("origin/")) {
            (Some(branch.to_owned()), "@{upstream}")
        } else {
            let _ = git_mutate(target, &["remote", "set-head", "origin", "-a"]);
            git(target, &["rev-parse", "origin/HEAD"])?;
            let branch = git(
                target,
                &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
            )
            .ok()
            .and_then(|s| s.strip_prefix("origin/").map(str::to_owned));
            (branch, "origin/HEAD")
        };
    let refspec = branch.map_or_else(
        || "+HEAD:refs/remotes/origin/HEAD".to_owned(),
        |branch| format!("+refs/heads/{branch}:refs/remotes/origin/{branch}"),
    );
    git_mutate(
        target,
        &["fetch", "--prune", "--no-tags", "origin", &refspec],
    )?;
    Ok(target_ref.into())
}

pub(super) fn git_install(
    target: &Path,
    source: &Source,
    npm: &Npm,
    git_root: Option<&Path>,
) -> Result<(), Error> {
    let Source::Git {
        repo, reference, ..
    } = source
    else {
        unreachable!()
    };
    let parent = target.parent().ok_or("Missing Git package directory")?;
    fs::create_dir_all(parent)?;
    let marker = git_update_marker(target);
    // A clone that never finished is started again.
    let installing = git_install_marker(target);
    if installing.exists() && target.exists() {
        fs::remove_dir_all(target)?;
    }
    if !target.exists() {
        match fs::remove_file(&marker) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        fs::write(&installing, [])?;
        let result = (|| {
            git_mutate(
                parent,
                &["clone", repo, target.to_str().ok_or("Invalid Git path")?],
            )?;
            if let Some(reference) = reference {
                git_mutate(target, &["checkout", reference])?;
            }
            npm.deps(target)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(target);
        }
        let _ = fs::remove_file(&installing);
        if result.is_err() {
            prune_empty_parents(target, git_root);
        }
        return result;
    }
    if !target.join(".git").is_dir() {
        return Err("Expected a managed Git checkout".into());
    }
    let commit = format!(
        "{}^{{commit}}",
        fetch_git_target(target, reference.as_deref())?
    );
    let changed = git(target, &["rev-parse", "HEAD"])? != git(target, &["rev-parse", &commit])?;
    if changed {
        fs::write(&marker, [])?;
        git_mutate(target, &["reset", "--hard", &commit])?;
    } else if !marker.exists() {
        return repair_git_dependencies(target, npm);
    }
    if let Err(error) = git_mutate(target, &["clean", "-fdx"]) {
        let _ = repair_git_dependencies(target, npm);
        return Err(error);
    }
    npm.deps(target)?;
    fs::remove_file(marker)?;
    Ok(())
}
pub(super) fn git_root(root: &Path) -> Result<(), Error> {
    ignore(root)
}

fn prune_empty_parents(target: &Path, root: Option<&Path>) {
    let Some(root) = root else {
        return;
    };
    let mut current = target.parent();
    while let Some(dir) = current {
        if dir == root || !dir.starts_with(root) {
            break;
        }
        let Ok(mut entries) = fs::read_dir(dir) else {
            break;
        };
        if entries.next().is_some() || fs::remove_dir(dir).is_err() {
            break;
        }
        current = dir.parent();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn npm_version_ranges_use_npm_semantics_for_bare_versions_and_comparators() {
        let v = Version::parse("2.4.2").unwrap();
        for range in [
            "2.4",
            "2.x",
            ">= 2.3.0 < 3",
            "1.0 - 2.4",
            ">3 || ^2.0",
            "latest",
        ] {
            assert!(satisfies(&v, Some(range)), "{range}");
        }
        for range in [
            "2.4.0",
            "~2.3",
            "^1 || >=3",
            "3.0 - 4.0",
            "1.0 - 2.3",
            ">2.4",
        ] {
            assert!(!satisfies(&v, Some(range)), "{range}");
        }
    }
}

#[cfg(test)]
pub(crate) fn upstream_package_manager(settings: &Value) -> Result<String, Error> {
    Ok(Npm::new(settings)?.name)
}

#[cfg(test)]
pub(crate) fn upstream_git_dependency_args(settings: &Value) -> Result<Vec<String>, Error> {
    let npm = Npm::new(settings)?;
    Ok(dependency_args(&npm.name)
        .iter()
        .map(|argument| (*argument).to_owned())
        .collect())
}
