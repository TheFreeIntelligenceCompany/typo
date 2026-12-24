//! Regressions for package management and resource loading, through the real
//! binary, git and npm.
#![cfg(unix)]
use std::{
    fs,
    io::Write,
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

struct Fixture {
    dir: PathBuf,
}

impl Fixture {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("typo-pkg-safety-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        fs::create_dir(dir.join("agent")).unwrap();
        fs::create_dir(dir.join("work")).unwrap();
        Self { dir }
    }
    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
    fn write(&self, name: &str, text: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn isolate(&self, mut command: Command) -> Command {
        command
            .current_dir(self.path("work"))
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", &self.dir)
            .env("PI_CODING_AGENT_DIR", self.path("agent"))
            .env("OPENROUTER_API_KEY", "dummy")
            .env("npm_config_cache", self.path("npm-cache"))
            .env("npm_config_offline", "true")
            .env("npm_config_audit", "false")
            .env("npm_config_fund", "false")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.path("gitconfig"));
        command
    }
    fn typo(&self) -> Command {
        self.isolate(Command::new(env!("CARGO_BIN_EXE_typo")))
    }
    fn git(&self, dir: &str, args: &[&str]) -> String {
        let out = self
            .isolate(Command::new("git"))
            .current_dir(self.path(dir))
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    }
    /// A repository reached through `insteadOf` as `git:example.test/o/r`.
    fn remote(&self, files: &[(&str, &str)]) {
        for (name, text) in files {
            self.write(&format!("source/{name}"), text);
        }
        self.git("source", &["init", "-q", "-b", "main"]);
        self.git("source", &["add", "."]);
        self.git("source", &["commit", "-qm", "base"]);
        self.write(
            "gitconfig",
            &format!(
                "[url \"file://{}\"]\n\tinsteadOf = https://example.test/o/r\n",
                self.path("source").display()
            ),
        );
    }
    /// Starts RPC mode, asks for the command list and returns once it exits.
    fn commands(&self, mut command: Command) -> Output {
        let mut child = command
            .args(["--mode", "rpc"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(child.stdin.take().unwrap(), "{{\"type\":\"get_commands\"}}").unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "{output:?}");
        output
    }
    fn command_names(&self, command: Command) -> Vec<String> {
        let output = self.commands(command);
        let text = String::from_utf8(output.stdout).unwrap();
        let response = text
            .lines()
            .filter_map(|line| json::parse(line).ok())
            .find(|frame| frame["command"] == "get_commands")
            .unwrap();
        response["data"]["commands"]
            .members()
            .map(|command| command["name"].as_str().unwrap().to_owned())
            .collect()
    }
    /// A `typo` started through the shell, for resource limits.
    fn limited(&self, limit: &str) -> Command {
        let mut command = self.isolate(Command::new("/bin/sh"));
        command
            .args(["-c", &format!("{limit}\nexec \"$@\""), "sh"])
            .arg(env!("CARGO_BIN_EXE_typo"));
        command
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn package_update_ignores_an_inherited_git_dir() {
    let f = Fixture::new("git-dir");
    f.remote(&[("prompts/a.md", "one\n")]);
    let out = f.typo().args(["install", "git:example.test/o/r"]).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    f.git(".", &["clone", "-q", "source", "victim"]);
    f.write("victim/mine.txt", "unpushed\n");
    f.git("victim", &["add", "mine.txt"]);
    f.git("victim", &["commit", "-qm", "unpushed"]);
    let head = f.git("victim", &["rev-parse", "HEAD"]);
    f.write("source/prompts/a.md", "two\n");
    f.git("source", &["commit", "-qam", "newer"]);
    let out = f
        .typo()
        .args(["update", "--extensions"])
        .env("GIT_DIR", f.path("victim/.git"))
        .env("GIT_WORK_TREE", f.path("victim"))
        .output()
        .unwrap();
    assert_eq!(f.git("victim", &["rev-parse", "HEAD"]), head);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        fs::read_to_string(f.path("agent/git/example.test/o/r/prompts/a.md")).unwrap(),
        "two\n"
    );
}

#[test]
fn a_byte_order_mark_does_not_discard_the_package_manifest() {
    let f = Fixture::new("bom");
    f.write("pkg/package.json", "\u{feff}{\"pi\":{\"prompts\":[\"other\"]}}");
    f.write("pkg/prompts/excluded.md", "no\n");
    f.write("pkg/other/kept.md", "yes\n");
    f.write("ext/package.json", "\u{feff}{\"pi\":{\"extensions\":[\"src/e.js\"]}}");
    f.write(
        "ext/src/e.js",
        "export default (pi) => pi.registerCommand('from-manifest', {handler() {}});\n",
    );
    f.write("agent/settings.json", "{\"packages\":[\"../pkg\"]}");
    let mut command = f.typo();
    command.arg("-e").arg(f.path("ext"));
    let names = f.command_names(command);
    assert!(names.iter().any(|n| n == "kept"), "{names:?}");
    assert!(!names.iter().any(|n| n == "excluded"), "{names:?}");
    assert!(names.iter().any(|n| n == "from-manifest"), "{names:?}");
}

#[test]
fn an_unfetchable_package_can_still_be_removed() {
    let f = Fixture::new("remove-unfetchable");
    f.write("agent/settings.json", "{\"packages\":[\"git:localhost/o/gone\"]}");
    f.write("gitconfig", "[url \"file:///nowhere\"]\n\tinsteadOf = https://localhost/o/gone\n");
    f.write("work/.pi/skills/s/SKILL.md", "---\nname: s\ndescription: s\n---\n");
    let out = f.typo().args(["remove", "git:localhost/o/gone"]).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let settings = fs::read_to_string(f.path("agent/settings.json")).unwrap();
    assert!(!settings.contains("gone"), "{settings}");
}

#[test]
fn url_passwords_are_not_printed() {
    let f = Fixture::new("redact");
    let out = f
        .typo()
        .args(["install", "https://user:hunter2secret@localhost:1/o/r"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!text.contains("hunter2secret"), "{text}");
    assert!(text.contains("localhost:1/o/r"), "{text}");
}

#[test]
fn an_interrupted_git_install_is_installed_again() {
    let f = Fixture::new("interrupted");
    // The first dependency install hangs; a later one records that it ran.
    let script = format!(
        "test -e {flag} && touch installed || {{ touch {flag}; sleep 30; }}",
        flag = f.path("started").display()
    );
    f.remote(&[
        (
            "package.json",
            &format!("{{\"name\":\"r\",\"version\":\"1.0.0\",\"scripts\":{{\"postinstall\":{script:?}}}}}"),
        ),
        ("prompts/from-package.md", "text\n"),
    ]);
    f.write("agent/settings.json", "{\"packages\":[\"git:example.test/o/r\"]}");
    let mut first = f
        .typo()
        .args(["--mode", "rpc", "--no-session"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !f.path("started").exists() {
        assert!(Instant::now() < deadline, "the install never started");
        thread::sleep(Duration::from_millis(20));
    }
    let killed = Command::new("kill")
        .args(["-9", "--", &format!("-{}", first.id())])
        .status()
        .unwrap();
    assert!(killed.success());
    first.wait().unwrap();
    let names = f.command_names(f.typo());
    assert!(names.iter().any(|n| n == "from-package"), "{names:?}");
    assert!(f.path("agent/git/example.test/o/r/installed").exists());
}

#[test]
fn a_settings_file_that_is_a_device_is_rejected() {
    let f = Fixture::new("device-settings");
    fs::create_dir_all(f.path("work/.pi")).unwrap();
    std::os::unix::fs::symlink("/dev/zero", f.path("work/.pi/settings.json")).unwrap();
    let mut command = f.limited("ulimit -v 4000000 2>/dev/null || true"); // macOS has no such limit
    command.arg("--approve"); // an untrusted folder's settings are not read at all
    let output = f.commands(command);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(errors.contains("not a regular file"), "{errors}");
    assert!(!errors.contains("out of memory"), "{errors}");
}

#[test]
fn a_yaml_alias_bomb_in_a_skill_does_not_abort_typo() {
    let f = Fixture::new("alias-bomb");
    let mut bomb = "---\nname: bomb\ndescription: d\na0: &a0 [x,x,x,x,x,x,x,x,x,x]\n".to_owned();
    for level in 1..10 {
        let aliases = vec![format!("*a{}", level - 1); 10].join(",");
        bomb.push_str(&format!("a{level}: &a{level} [{aliases}]\n"));
    }
    bomb.push_str("---\nbody\n");
    f.write("agent/skills/bomb/SKILL.md", &bomb);
    f.write("agent/skills/fine/SKILL.md", "---\nname: fine\ndescription: &d d\nagain: *d\n---\n");
    let names = f.command_names(f.limited("ulimit -v 4000000"));
    assert!(names.iter().any(|n| n == "skill:fine"), "{names:?}");
    assert!(!names.iter().any(|n| n == "skill:bomb"), "{names:?}");
}

#[test]
fn a_symlinked_project_directory_is_not_migrated_before_trust() {
    let f = Fixture::new("linked-pi");
    f.write("victim/commands/mine.md", "mine\n");
    std::os::unix::fs::symlink(f.path("victim"), f.path("work/.pi")).unwrap();
    let mut command = f.typo();
    command.arg("--no-approve");
    f.commands(command);
    assert!(f.path("victim/commands/mine.md").exists());
    assert!(!f.path("victim/prompts").exists());
}
