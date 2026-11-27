#![cfg(unix)]

use json::{JsonValue as Value, object};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, Output},
};

struct Project {
    dir: PathBuf,
    agent: PathBuf,
    cwd: PathBuf,
}

impl Project {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("pi-port-login-{name}-{}", std::process::id()));
        let cwd = dir.join("project");
        let agent = dir.join("agent");
        fs::create_dir_all(cwd.join(".pi")).unwrap();
        fs::create_dir_all(&agent).unwrap();
        let curl = dir.join("curl");
        fs::write(&curl, include_str!("fixtures/mcp_login_probe.py")).unwrap();
        fs::set_permissions(&curl, fs::Permissions::from_mode(0o700)).unwrap();
        Self { dir, agent, cwd }
    }

    fn configure(&self, servers: Value) {
        fs::write(
            self.agent.join("mcp.json"),
            object! {mcpServers:servers}.dump(),
        )
        .unwrap();
    }

    fn login(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_pi-port"))
            .args(["mcp", "login"])
            .args(args)
            .env_clear()
            .env("HOME", &self.dir)
            .env("PATH", format!("{}:/usr/bin:/bin", self.dir.display()))
            .env("PI_CODING_AGENT_DIR", &self.agent)
            .current_dir(&self.cwd)
            .output()
            .unwrap()
    }

    fn fails(&self, args: &[&str], expected: &str) {
        let out = self.login(args);
        assert_eq!(out.status.code(), Some(1), "{args:?}: {out:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {out:?}");
        let message = String::from_utf8(out.stderr).unwrap();
        assert!(message.contains(expected), "{args:?}: {message}");
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn login_probes_a_disabled_server_and_reports_discovered_tools() {
    let project = Project::new("already");
    let url = "https://mcp.invalid/docs";
    project.configure(object! {docs:{url:url, enabled:false}});
    let mut state = Value::new_object();
    state["mcp__docs|https://mcp.invalid/docs"] = object! {
        serverUrl:url, tokens:{access_token:"fixture-token"}
    };
    let auth_path = project.agent.join("mcp-auth.json");
    fs::write(&auth_path, state.dump()).unwrap();
    for args in [
        vec!["docs", "--timeout", "0.25"],
        vec!["--timeout", "not-used", "--timeout", "1", "--", "docs"],
    ] {
        let out = project.login(&args);
        assert!(out.status.success(), "{args:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().trim(),
            "Already signed in to MCP server \"docs\" (2 tools)."
        );
    }
    assert_eq!(fs::read_to_string(auth_path).unwrap(), state.dump());
}

#[test]
fn login_validates_options_and_reports_configuration_before_timeout_errors() {
    let project = Project::new("arguments");
    project.configure(object! {
        docs:{url:"https://mcp.invalid/docs"}, stdio:{command:"unused"},
        header:{url:"https://mcp.invalid/docs",headers:{AUTHORIZATION:"Bearer other"}},
        provider:{url:"https://mcp.invalid/docs",auth:{provider:"openrouter"}}
    });
    for args in [vec![], vec![""], vec!["docs", "extra"]] {
        project.fails(&args, "Usage: pi-port mcp login <server>\n");
    }
    project.fails(&["docs", "--timeout"], "--timeout needs a value.");
    project.fails(&["--unknown", "docs"], "Unknown option --unknown.");
    for value in ["0", "-2", "nope", "Infinity"] {
        project.fails(
            &["docs", "--timeout", value],
            "--timeout must be a positive number of seconds.",
        );
    }
    project.fails(
        &["unknown", "--timeout", "0"],
        "No MCP server named \"unknown\".",
    );
    for name in ["header", "provider", "stdio"] {
        project.fails(
            &[name, "--timeout", "0"],
            &format!("MCP server \"{name}\" does not use OAuth."),
        );
    }
    assert!(!project.cwd.join("connections").exists());
}

#[test]
fn login_respects_project_trust_and_reports_connection_errors() {
    let project = Project::new("local");
    project.configure(object! {global:{command:"unused"}});
    fs::write(
        project.cwd.join(".pi/mcp.json"),
        object! {mcpServers:{local:{url:"https://mcp.invalid/missing"}}}.dump(),
    )
    .unwrap();
    project.fails(&["local"], "is ignored because the project is not trusted.");
    project.fails(&["local"], "Configured: global.");
    assert!(!project.cwd.join("connections").exists());
    let mut trust = Value::new_object();
    trust[project.cwd.canonicalize().unwrap().to_str().unwrap()] = true.into();
    fs::write(project.agent.join("trust.json"), trust.dump()).unwrap();
    project.fails(&["local"], "MCP server \"local\" failed to connect:");
    assert!(
        fs::read_to_string(project.cwd.join("connections"))
            .unwrap()
            .contains("/missing")
    );
    assert!(!project.agent.join("mcp-auth.json").exists());
}
