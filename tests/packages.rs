#![cfg(unix)]
use json::{JsonValue as Value, object};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

struct Fixture {
    dir: PathBuf,
    agent: PathBuf,
    work: PathBuf,
}
impl Fixture {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("pi-packages-{label}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let agent = dir.join("agent");
        let work = dir.join("work");
        fs::create_dir(&agent).unwrap();
        fs::create_dir(&work).unwrap();
        Self { dir, agent, work }
    }
    fn command(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_typo"));
        c.current_dir(&self.work)
            .env("PI_CODING_AGENT_DIR", &self.agent)
            .env("HOME", &self.dir)
            .env("npm_config_cache", self.dir.join("npm-cache"))
            .env("npm_config_offline", "true")
            .env("npm_config_audit", "false")
            .env("npm_config_fund", "false")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.dir.join("gitconfig"))
            .env_remove("PI_OFFLINE");
        c
    }
    fn success(&self, args: &[&str]) -> String {
        let out = self.command().args(args).output().unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }
    fn cfg(&self) -> Value {
        json::parse(&fs::read_to_string(self.agent.join("settings.json")).unwrap()).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn package_argument_errors_report_usage_before_reading_settings() {
    let fixture = Fixture::new("argument-errors");
    fs::write(fixture.agent.join("settings.json"), "invalid settings").unwrap();
    for (args, message) in [
        (&["install"][..], "Missing install source."),
        (&["uninstall"][..], "Missing remove source."),
        (
            &["update", "--extension"][..],
            "Missing value for --extension.",
        ),
        (
            &["update", "--all", "--models"][..],
            "--all cannot be combined with --self, --extensions, --models, or --extension",
        ),
    ] {
        let output = fixture.command().args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            stderr.starts_with(&format!("{message}\nUsage: typo ")),
            "{stderr}"
        );
    }
}
fn successful(cmd: &mut Command) -> Output {
    let result = cmd.output().unwrap();
    assert!(
        result.status.success(),
        "{cmd:?} exited with {}: {}",
        result.status,
        String::from_utf8_lossy(&result.stderr)
    );
    result
}
fn git(dir: &Path, args: &[&str]) {
    successful(Command::new("git").current_dir(dir).args(args));
}
#[test]
fn a_local_package_whose_folder_is_gone_is_named() {
    let f = Fixture::new("missing");
    let folder = f.work.join("pkg");
    fs::create_dir_all(folder.join("prompts")).unwrap();
    f.success(&["install", "./pkg"]);
    fs::rename(&folder, f.work.join("moved")).unwrap();
    let listed = f.success(&["list"]);
    assert!(listed.contains(&format!("{} (missing)", folder.display())), "{listed}");
    let out = successful(f.command().args(["extension", "list"]));
    let said = String::from_utf8_lossy(&out.stderr);
    let warning = format!("Package folder not found: {}", folder.display());
    assert!(said.contains(&warning) && said.contains("typo remove"), "{said}");
}
#[test]
fn the_command_suggested_for_a_gone_folder_removes_the_entry() {
    let f = Fixture::new("missing-remove");
    for name in ["mine", "ours"] {
        fs::create_dir_all(f.work.join(name).join("prompts")).unwrap();
    }
    f.success(&["install", "./mine"]);
    f.success(&["install", "./ours", "-l", "--approve"]);
    for name in ["mine", "ours"] {
        fs::rename(f.work.join(name), f.work.join(format!("{name}-moved"))).unwrap();
    }
    let out = successful(f.command().args(["extension", "list", "--approve"]));
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    let commands: Vec<_> = said.lines().filter_map(|line| line.split_once("or run: typo ")).collect();
    assert_eq!(commands.len(), 2, "{said}");
    for (_, command) in commands {
        let mut args: Vec<_> = command.split(' ').collect();
        args.push("--approve");
        f.success(&args);
    }
    assert!(f.cfg()["packages"].is_empty());
    let project = fs::read_to_string(f.work.join(".pi/settings.json")).unwrap();
    assert!(json::parse(&project).unwrap()["packages"].is_empty(), "{project}");
}
#[test]
fn an_unfetchable_package_at_start_says_how_to_go_on() {
    let f = Fixture::new("unfetchable");
    // Nothing listens on port 1.
    let source = "git://127.0.0.1:1/team/repo";
    fs::write(f.agent.join("settings.json"), format!(r#"{{"packages":["{source}"]}}"#)).unwrap();
    let out = f.command().args(["--mode", "rpc", "--no-session"]).stdin(std::process::Stdio::null()).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && said.contains("--offline") && said.contains(&format!("typo remove {source}")), "{said}");
    f.success(&["remove", source]);
    assert!(f.cfg()["packages"].is_empty());
}
#[test]
fn a_package_pinned_to_a_short_commit_id_updates() {
    let f = Fixture::new("short-id");
    let repo = f.dir.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-b", "main"]);
    git(&repo, &["config", "user.name", "Fixture"]);
    git(&repo, &["config", "user.email", "test@example.test"]);
    fs::write(repo.join("sample"), "one").unwrap();
    git(&repo, &["add", "sample"]);
    git(&repo, &["commit", "-m", "first"]);
    let head = successful(Command::new("git").current_dir(&repo).args(["rev-parse", "--short", "HEAD"]));
    let id = String::from_utf8(head.stdout).unwrap().trim().to_owned();
    fs::write(repo.join("sample"), "two").unwrap();
    git(&repo, &["commit", "-am", "second"]);
    let config = f.dir.join("gitconfig");
    let rewrite = format!("url.file://{}.insteadOf", repo.display());
    git(&repo, &["config", "--file", config.to_str().unwrap(), &rewrite, "https://git.fixture.test/team/pkg"]);
    f.success(&["install", &format!("git:git.fixture.test/team/pkg@{id}")]);
    f.success(&["update", "--extensions"]);
    assert_eq!(fs::read_to_string(f.agent.join("git/git.fixture.test/team/pkg/sample")).unwrap(), "one");
}
#[test]
fn entries_that_cannot_load_are_refused_or_named() {
    let f = Fixture::new("unloadable");
    let settings = f.agent.join("settings.json");
    let said = |args: &[&str]| {
        let out = f.command().args(args).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };

    fs::write(f.work.join("README.md"), "# readme").unwrap();
    let (ok, stderr) = said(&["install", "./README.md"]);
    assert!(!ok && stderr.contains("is not an extension") && !settings.exists(), "{stderr}");

    fs::create_dir_all(f.work.join("pkg")).unwrap();
    fs::write(f.work.join("pkg/package.json"), r#"{"pi":{"extensions":["a.js"],}}"#).unwrap();
    let (ok, stderr) = said(&["install", "./pkg"]);
    assert!(ok && stderr.contains("package.json: ") && stderr.contains("valid JSON"), "{stderr}");

    fs::write(&settings, r#"{"packages":["npm:bad name"]}"#).unwrap();
    let (ok, stderr) = said(&["update", "--extensions"]);
    assert!(ok && stderr.contains("skipped \"npm:bad name\"") && stderr.contains("settings.json"), "{stderr}");
    let (ok, stderr) = said(&["remove", "npm:bad name"]);
    assert!(ok, "{stderr}");
    assert!(f.cfg()["packages"].is_empty());

    fs::write(&settings, r#"{"packages":"./pkg"}"#).unwrap();
    for args in [&["list"][..], &["update", "--extensions"]] {
        let (_, stderr) = said(args);
        assert!(stderr.contains("is not a list"), "{args:?}: {stderr}");
    }
}

#[test]
fn local_lifecycle_preserves_paths_filters_and_trust_scopes() {
    let f = Fixture::new("local");
    let file = f.work.join("plugin.ts");
    fs::write(&file, "export default function(){}").unwrap();
    assert_eq!(f.success(&["list"]).trim(), "No packages installed.");
    f.success(&["install", "./plugin.ts"]);
    f.success(&["install", file.to_str().unwrap()]);
    assert_eq!(f.cfg()["packages"], json::array!["../work/plugin.ts"]);
    let mut cfg = f.cfg();
    cfg["packages"][0] = object! {source:"../work/plugin.ts",extensions:[]};
    fs::write(f.agent.join("settings.json"), cfg.dump()).unwrap();
    assert!(
        f.success(&["list"])
            .contains("../work/plugin.ts (filtered)")
    );
    assert!(
        !f.command()
            .args(["install", "-l", "--no-approve", "./plugin.ts"])
            .status()
            .unwrap()
            .success()
    );
    f.success(&["install", "-l", "--approve", "./plugin.ts"]);
    assert!(
        f.success(&["list", "--approve"])
            .contains("Project packages:\n  ../plugin.ts")
    );
    assert!(f.success(&["list", "--no-approve"]).contains("Project packages are left out: this folder is not trusted"));
    // The entry `list` shows is relative to `.pi`, not to this folder.
    f.success(&["remove", "-l", "--approve", "../plugin.ts"]);
    assert!(!f.success(&["list", "--approve"]).contains("Project packages:"));
    assert!(f.success(&["install", "-l", "--approve", "./plugin.ts"]).contains("run /trust"));
    f.success(&["update", "--extension", "./plugin.ts"]);
    f.success(&["uninstall", "./plugin.ts"]);
    assert!(file.is_file());
    assert!(f.cfg()["packages"].is_empty());
    assert!(
        !f.command()
            .args(["remove", "./plugin.ts"])
            .status()
            .unwrap()
            .success()
    );
    f.success(&["remove", "--local", "--approve", "./plugin.ts"]);
    assert!(
        !f.command()
            .args(["install", "missing.ts"])
            .status()
            .unwrap()
            .success()
    );
}
#[test]
fn real_git_clone_change_pin_update_and_remove_use_local_remote() {
    let f = Fixture::new("git");
    let repo = f.dir.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-b", "main"]);
    git(&repo, &["config", "user.name", "Fixture"]);
    git(&repo, &["config", "user.email", "test@example.test"]);
    fs::write(repo.join("sample"), "one").unwrap();
    git(&repo, &["add", "sample"]);
    git(&repo, &["commit", "-m", "first"]);
    git(&repo, &["tag", "old"]);
    fs::write(repo.join("sample"), "two").unwrap();
    git(&repo, &["commit", "-am", "second"]);
    let rewrite = format!("url.file://{}.insteadOf", repo.display());
    git(
        &repo,
        &[
            "config",
            "--file",
            f.dir.join("gitconfig").to_str().unwrap(),
            &rewrite,
            "https://git.fixture.test/team/pkg",
        ],
    );
    f.success(&["install", "git:git.fixture.test/team/pkg@old"]);
    let checkout = f.agent.join("git/git.fixture.test/team/pkg");
    assert_eq!(fs::read_to_string(checkout.join("sample")).unwrap(), "one");
    f.success(&["install", "https://git.fixture.test/team/pkg@main"]);
    assert_eq!(f.cfg()["packages"].len(), 1);
    assert_eq!(fs::read_to_string(checkout.join("sample")).unwrap(), "two");
    fs::write(repo.join("sample"), "three").unwrap();
    git(&repo, &["commit", "-am", "third"]);
    let update = f.success(&["update", "--extensions"]);
    assert!(
        update.starts_with("Updating https://git.fixture.test/team/pkg@main...\nHEAD is now at ")
    );
    assert!(update.ends_with(" third\nUpdated packages\n"));
    assert_eq!(
        fs::read_to_string(checkout.join("sample")).unwrap(),
        "three"
    );
    let marker = checkout.with_file_name(".pkg.pi-update-incomplete");
    fs::write(&marker, "").unwrap();
    fs::write(checkout.join("sample"), "local tracked edit").unwrap();
    fs::write(checkout.join("untracked"), "stale").unwrap();
    f.success(&["update", "--extensions"]);
    assert_eq!(
        fs::read_to_string(checkout.join("sample")).unwrap(),
        "local tracked edit"
    );
    assert!(!checkout.join("untracked").exists());
    assert!(!marker.exists());
    fs::write(&marker, "").unwrap();
    f.success(&["remove", "git:git.fixture.test/team/pkg"]);
    assert!(!marker.exists());
    assert!(!checkout.exists());
    assert!(repo.is_dir());
}
#[test]
fn real_npm_installs_and_uninstalls_local_tarball_offline() {
    let f = Fixture::new("npm");
    let repo = f.dir.join("pack");
    fs::create_dir(&repo).unwrap();
    fs::write(
        repo.join("package.json"),
        r#"{"name":"pkg-fixture","version":"1.0.1"}"#,
    )
    .unwrap();
    fs::write(repo.join("index.js"), "module.exports={}").unwrap();
    successful(
        Command::new("npm")
            .args(["pack", "--offline", "--ignore-scripts"])
            .env("npm_config_cache", f.dir.join("npm-cache"))
            .current_dir(&repo),
    );
    let spec = format!(
        "npm:pkg-fixture@file:{}",
        repo.join("pkg-fixture-1.0.1.tgz").display()
    );
    f.success(&["install", &spec]);
    let pkg = f.agent.join("npm/node_modules/pkg-fixture");
    assert!(pkg.join("index.js").exists());
    assert!(f.success(&["list"]).contains(pkg.to_str().unwrap()));
    f.success(&["remove", "npm:pkg-fixture"]);
    assert!(!pkg.exists());
}

#[test]
fn bulk_update_batches_unpinned_npm_specs_and_preserves_settings() {
    let f = Fixture::new("batch");
    let script = f.dir.join("manager.py");
    fs::write(
        &script,
        r#"import json,sys,pathlib
from pathlib import Path
args=sys.argv[sys.argv.index("pnpm")+1:]
assert Path.cwd() == Path(__file__).parent / "work", str(Path.cwd())
with (Path(__file__).parent/"invocations").open("a") as log:print(json.dumps(args),file=log)
if args[0]=="view": print(json.dumps(["2.0.0","2.0.2"] if args[1].startswith("a@") else ["3.0.0"]))
"#,
    )
    .unwrap();
    let settings = object! {npmCommand:["python3",script.to_str().unwrap(),"--","pnpm"],packages:["npm:a@^2","npm:b","npm:c@1.0.0","npm:d@latest"]};
    fs::write(f.agent.join("settings.json"), settings.dump()).unwrap();
    for (id, version) in [
        ("a", "2.0.0"),
        ("b", "1.0.0"),
        ("c", "1.0.0"),
        ("d", "3.0.0"),
    ] {
        let path = f.agent.join("npm/node_modules").join(id);
        fs::create_dir_all(&path).unwrap();
        fs::write(
            path.join("package.json"),
            object! {name:id,version:version}.dump(),
        )
        .unwrap();
    }
    assert!(
        f.command()
            .args(["update", "--extensions"])
            .env("PI_OFFLINE", "true")
            .status()
            .unwrap()
            .success()
    );
    assert!(!f.dir.join("invocations").exists());
    let output = successful(
        f.command()
            .args(["update", "--extensions"])
            .env("PI_OFFLINE", "0"),
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "Updating user npm packages...\nUpdated packages\n"
    );
    let calls: Vec<_> = fs::read_to_string(f.dir.join("invocations"))
        .unwrap()
        .lines()
        .map(|s| json::parse(s).unwrap())
        .collect();
    assert_eq!(calls.iter().filter(|c| c[0] == "view").count(), 3);
    let installs: Vec<_> = calls.iter().filter(|c| c[0] == "install").collect();
    assert_eq!(installs.len(), 1);
    assert_eq!(
        installs[0],
        &json::array![
            "install",
            "a@^2",
            "b@latest",
            "--prefix",
            f.agent.join("npm").to_str().unwrap(),
            "--config.auto-install-peers=false",
            "--config.strict-peer-dependencies=false",
            "--config.strict-dep-builds=false"
        ]
    );
    assert_eq!(f.cfg(), settings);
}

#[test]
fn cargo_path_install_self_update_reuses_the_original_source_and_features() {
    let f = Fixture::new("self-update");
    let source = f.dir.join("source with spaces");
    let root = f.dir.join("installed");
    fs::create_dir_all(source.join("src")).unwrap();
    fs::write(source.join("src/main.rs"), r#"#[cfg(not(feature="fixture"))] compile_error!("lost original feature"); fn main(){println!("{}",env!("CARGO_PKG_VERSION"));}"#).unwrap();
    let manifest = |version: &str| {
        format!(
            "[package]\nname='{pkg}'\nversion='{version}'\nedition='2021'\n[[bin]]\nname='typo'\npath='src/main.rs'\n[features]\nfixture=[]\n",
            pkg = env!("CARGO_PKG_NAME")
        )
    };
    let current = env!("CARGO_PKG_VERSION");
    fs::write(source.join("Cargo.toml"), manifest(current)).unwrap();
    successful(
        Command::new("cargo")
            .args(["install", "--offline", "--features", "fixture", "--path"])
            .arg(&source)
            .arg("--root")
            .arg(&root)
            .env("CARGO_TARGET_DIR", f.dir.join("target")),
    );
    let installed = root.join("bin/typo");
    let restore = || {
        // Replace the inode so macOS validates the restored executable's own signature.
        let staged = installed.with_extension("restored");
        fs::copy(env!("CARGO_BIN_EXE_typo"), &staged).unwrap();
        fs::rename(staged, &installed).unwrap();
    };
    let update = |args: &[&str]| {
        let mut command = Command::new(&installed);
        command
            .current_dir(&f.work)
            .env("PI_CODING_AGENT_DIR", &f.agent)
            .env("PI_OFFLINE", "1")
            .env("CARGO_NET_OFFLINE", "true")
            .env("CARGO_TARGET_DIR", f.dir.join("target"))
            .args(args);
        String::from_utf8(successful(&mut command).stdout).unwrap()
    };
    restore();
    assert_eq!(
        update(&["update", "--self"]),
        format!("typo is already up to date (v{current})\n")
    );
    assert!(
        update(&["update", "self", "--force"])
            .contains(&format!("Updated typo from {current} to {current}"))
    );
    assert_eq!(update(&["--version"]).trim(), current);
    restore();
    fs::write(source.join("Cargo.toml"), manifest("9.0.0")).unwrap();
    successful(
        Command::new("cargo")
            .args(["generate-lockfile", "--offline"])
            .current_dir(&source),
    );
    assert!(
        update(&["update", "--self"]).contains(&format!("Updated typo from {current} to 9.0.0"))
    );
    assert_eq!(update(&["--version"]).trim(), "9.0.0");
}

#[test]
fn package_commands_stream_installer_output_and_preserve_settings_on_failure() {
    let f = Fixture::new("installer-stdio");
    let script = f.dir.join("manager.py");
    fs::write(&script, "import sys\nprint('installer stdout')\nprint('installer stderr', file=sys.stderr)\nraise SystemExit(7 if 'failed-package' in sys.argv else 0)\n").unwrap();
    let settings = object! { npmCommand: ["python3", script.to_str().unwrap()] };
    fs::write(f.agent.join("settings.json"), settings.dump()).unwrap();

    let output = successful(f.command().args(["install", "npm:working-package"]));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "Installing npm:working-package...\ninstaller stdout\nInstalled npm:working-package\n",
    );
    assert_eq!(output.stderr, b"installer stderr\n");

    let output = f
        .command()
        .args(["install", "npm:failed-package"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&output.stderr).starts_with("installer stderr\nError: python3 ")
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("failed with code 7"));
    assert_eq!(f.cfg()["packages"], json::array!["npm:working-package"]);
}

#[test]
fn package_commands_keep_reading_the_valid_scope_when_other_settings_are_invalid() {
    let f = Fixture::new("settings-diagnostics");
    let user = f.agent.join("settings.json");
    let project = f.work.join(".pi/settings.json");
    fs::create_dir_all(project.parent().unwrap()).unwrap();
    fs::write(&user, "{broken").unwrap();
    fs::write(&project, r#"{"packages":["../project-extension"]}"#).unwrap();

    let output = successful(f.command().args(["list", "--approve"]));
    let listed = String::from_utf8(output.stdout).unwrap();
    assert!(listed.starts_with("Project packages:\n  ../project-extension\n") && listed.ends_with("project-extension (missing)\n"), "{listed}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("Warning: Invalid settings file"));
    let output = successful(
        f.command()
            .args(["update", "--approve", "./project-extension"]),
    );
    assert_eq!(output.stdout, b"Updated ./project-extension\n");
    assert!(String::from_utf8_lossy(&output.stderr).contains("Warning: Invalid settings file"));
    assert_eq!(fs::read_to_string(&user).unwrap(), "{broken");
}

#[test]
fn mode_help_preserves_release_stdout_and_routes_package_progress_to_stderr() {
    let f = Fixture::new("mode-help");
    let script = f.dir.join("installer.py");
    fs::write(&script, "print('fixture installation progress')\n").unwrap();
    fs::create_dir(f.work.join(".pi")).unwrap();
    fs::write(
        f.work.join(".pi/settings.json"),
        object! {packages:["npm:fixture"],npmCommand:["python3",script.to_str().unwrap()]}.dump(),
    )
    .unwrap();

    let plain = successful(f.command().args(["--help"]));
    assert!(String::from_utf8_lossy(&plain.stdout).contains("Usage:"));
    assert!(plain.stderr.is_empty());

    let json = successful(f.command().args(["--mode", "json", "--help", "--approve"]));
    assert!(String::from_utf8_lossy(&json.stdout).contains("Usage:"));
    assert!(!String::from_utf8_lossy(&json.stdout).contains("fixture installation progress"));
    assert!(String::from_utf8_lossy(&json.stderr).contains("fixture installation progress"));
}

#[test]
fn failed_git_install_prunes_empty_host_directories() {
    let f = Fixture::new("git-cleanup");
    let missing = f.dir.join("missing-repo");
    let rewrite = format!("url.file://{}.insteadOf", missing.display());
    git(
        &f.dir,
        &[
            "config",
            "--file",
            f.dir.join("gitconfig").to_str().unwrap(),
            &rewrite,
            "https://git.fixture.test/team/missing",
        ],
    );
    let output = f
        .command()
        .args(["install", "git:git.fixture.test/team/missing"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(f.agent.join("git/.gitignore").is_file());
    assert!(!f.agent.join("git/git.fixture.test").exists());
}

#[test]
fn npm_scaffold_matches_upstream_format_and_malformed_pnpm_list_has_no_legacy_fallback() {
    let f = Fixture::new("npm-scaffold");
    let script = f.dir.join("manager.py");
    fs::write(
        &script,
        r#"import json,sys
from pathlib import Path
args=sys.argv[1:]
if "--" in args: args=args[args.index("--")+1:]
root=Path(__file__).parent
if args[:1]==["list"]:
    print("not json")
elif args[:2]==["root","-g"]:
    print(root/"legacy")
"#,
    )
    .unwrap();
    let legacy = f.dir.join("legacy/pnpm-pkg");
    fs::create_dir_all(&legacy).unwrap();
    fs::write(
        legacy.join("package.json"),
        r#"{"name":"pnpm-pkg","version":"1.0.0"}"#,
    )
    .unwrap();
    fs::write(
        f.agent.join("settings.json"),
        object! {npmCommand:["python3",script.to_str().unwrap(),"--","pnpm"],packages:["npm:pnpm-pkg"]}.dump(),
    )
    .unwrap();
    assert_eq!(f.success(&["list"]), "User packages:\n  npm:pnpm-pkg\n");

    fs::write(
        f.agent.join("settings.json"),
        object! {npmCommand:["python3",script.to_str().unwrap(),"--","npm"]}.dump(),
    )
    .unwrap();
    let manifest = f.agent.join("npm/package.json");
    let output = successful(f.command().args(["install", "npm:fixture"]));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "Installing npm:fixture...\nInstalled npm:fixture\n"
    );
    assert_eq!(
        fs::read_to_string(manifest).unwrap(),
        "{\n  \"name\": \"pi-extensions\",\n  \"private\": true\n}"
    );
}

#[test]
fn a_development_build_skips_self_update_and_says_why() {
    let f = Fixture::new("dev-self-update");
    let before = fs::read(env!("CARGO_BIN_EXE_typo")).unwrap();
    let out = f.command().args(["update", "--self"]).output().unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("development build"), "{stderr}");
    assert_eq!(fs::read(env!("CARGO_BIN_EXE_typo")).unwrap(), before, "the build output is untouched");
}
