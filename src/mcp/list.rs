use super::client::Client;
use crate::interactive::printable;
use crate::{Error, resources};
use json::{JsonValue as Value, object};
use std::{env, path::Path};

#[derive(Clone)]
pub(super) struct Server {
    pub(super) name: String,
    pub(super) config: Value,
    pub(super) scope: &'static str,
    pub(super) source: String,
}

impl Server {
    pub(super) fn set_option(&mut self, key: &str, value: Value) -> Result<(), Error> {
        if self.scope != "extension" {
            let path = Path::new(&self.source);
            let dir = path.parent().ok_or("Missing MCP configuration directory")?;
            resources::update_json(dir, "mcp.json", |doc| {
                let entry = &mut doc["mcpServers"][self.name.as_str()];
                if !entry.is_object() {
                    return Err(
                        format!("MCP server \"{}\" is no longer configured.", self.name).into(),
                    );
                }
                entry[key] = value.clone();
                Ok(())
            })?;
        }
        self.config[key] = value;
        Ok(())
    }

    pub(super) fn registered(entry: &Value) -> Result<Self, Error> {
        let name = entry["name"]
            .as_str()
            .ok_or("Invalid extension MCP server name")?;
        let config = &entry["config"];
        validate(name, config, "extension")?;
        Ok(Self {
            name: name.into(),
            config: config.clone(),
            source: entry["extensionPath"].as_str().unwrap_or_default().into(),
            scope: "extension",
        })
    }
}
pub(super) fn validate(name: &str, cfg: &Value, scope: &str) -> Result<(), String> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(format!(
            "invalid server name \"{name}\" (use letters, digits, \"_\" and \"-\")"
        ));
    }
    let fail = |why: &str| Err(format!("server \"{name}\": {why}"));
    if !cfg.is_object() {
        return Err(format!("server \"{name}\" must be an object"));
    }
    let exposure = |v: &Value| {
        matches!(
            v.as_str(),
            Some("codemode" | "codemode-deferred" | "direct" | "deferred" | "hidden")
        )
    };
    const EXPOSURES: &str = r#""codemode", "deferred", "direct", "hidden""#;
    if cfg.has_key("exposure") && !exposure(&cfg["exposure"]) {
        return fail(&format!("exposure must be one of {EXPOSURES}"));
    }
    if cfg.has_key("toolExposure") {
        if !cfg["toolExposure"].is_object() {
            return fail("toolExposure must map tool names to exposures");
        }
        if let Some((tool, _)) = cfg["toolExposure"].entries().find(|(_, v)| !exposure(v)) {
            return fail(&format!(
                "toolExposure \"{tool}\" must be one of {EXPOSURES}"
            ));
        }
    }
    if cfg.has_key("enabled") && !cfg["enabled"].is_boolean() {
        return fail("enabled must be a boolean");
    }
    if cfg.has_key("description") && !cfg["description"].is_string() {
        return fail("description must be a string");
    }
    if cfg.has_key("timeout")
        && !cfg["timeout"]
            .as_f64()
            .is_some_and(|v| v > 0.0 && v.is_finite())
    {
        return fail("timeout must be a positive number of seconds");
    }
    let implicit = !cfg.has_key("type");
    if cfg["type"] == "sse" {
        return fail("legacy SSE transport is not supported; use the streamable HTTP URL");
    }
    if cfg["url"].is_string()
        && (implicit || matches!(cfg["type"].as_str(), Some("http" | "streamable-http")))
    {
        let url = super::http::server_url(cfg["url"].as_str().expect("HTTP URL"))
            .map_err(|e| format!("server \"{name}\": {e}"))?;
        if cfg.has_key("headers")
            && (!cfg["headers"].is_object()
                || !cfg["headers"].entries().all(|(_, v)| v.is_string()))
        {
            return fail("headers must map names to strings");
        }
        if cfg.has_key("oauth") {
            super::oauth_store::validate_settings(&cfg["oauth"])
                .map_err(|reason| format!("server \"{name}\": {reason}"))?;
        }
        if cfg.has_key("auth") {
            if cfg["auth"]["provider"].as_str().is_none_or(str::is_empty) {
                return fail("auth.provider must be a provider name");
            }
            if !super::http::secure_endpoint(&url) {
                return fail(
                    "auth requires an https URL, or http on localhost, 127.0.0.1, or [::1]",
                );
            }
        }
        if scope == "project" && cfg.has_key("auth") {
            return fail("auth is only allowed in the global mcp.json");
        }
    } else if cfg["command"].is_string() && (implicit || cfg["type"] == "stdio") {
        if cfg.has_key("cwd") && !cfg["cwd"].is_string() {
            return fail("cwd must be a string");
        }
        if cfg.has_key("args")
            && (!cfg["args"].is_array() || !cfg["args"].members().all(Value::is_string))
        {
            return fail("args must be an array of strings");
        }
        if cfg.has_key("env")
            && (!cfg["env"].is_object() || !cfg["env"].entries().all(|(_, v)| v.is_string()))
        {
            return fail("env must map names to strings");
        }
    } else {
        return Err(format!(
            "server \"{name}\" needs either \"command\" (stdio) or \"url\" (streamable HTTP)"
        ));
    }
    Ok(())
}

fn normalize_aliases(cfg: &mut Value) {
    if cfg["exposure"] == "codemode-deferred" {
        cfg["exposure"] = "codemode".into();
    }
    if cfg["toolExposure"].is_object() {
        for (_, value) in cfg["toolExposure"].entries_mut() {
            if *value == "codemode-deferred" {
                *value = "codemode".into();
            }
        }
    }
}

pub(super) fn load_scopes(
    agent: &Path,
    cwd: &Path,
    project_trusted: bool,
    servers: &mut Vec<Server>,
    errors: &mut Vec<String>,
) -> Option<bool> {
    let global = load(agent, "global", servers, errors);
    if project_trusted {
        load(&cwd.join(".pi"), "project", servers, errors).or(global)
    } else {
        global
    }
}

pub(super) fn load(
    dir: &Path,
    scope: &'static str,
    servers: &mut Vec<Server>,
    errors: &mut Vec<String>,
) -> Option<bool> {
    let source = dir.join("mcp.json").display().to_string();
    let doc = match resources::config(dir, "mcp.json") {
        Ok(doc) => doc,
        Err(e) => {
            errors.push(e.to_string());
            return None;
        }
    };
    if !doc.is_object() || doc.has_key("mcpServers") && !doc["mcpServers"].is_object() {
        errors.push(format!(
            "{source}: expected an object with an \"mcpServers\" object"
        ));
        return None;
    }
    if doc.has_key("autoEnableCodemode") && !doc["autoEnableCodemode"].is_boolean() {
        errors.push(format!("{source}: autoEnableCodemode must be a boolean"));
    }
    if doc.has_key("servers") && !doc.has_key("mcpServers") {
        errors.push(format!("{source}: \"servers\" is not read; put the servers under \"mcpServers\""));
    }
    for (name, cfg) in doc["mcpServers"].entries() {
        if cfg["disabled"] == true {
            errors.push(format!(
                "{source}: server \"{name}\": \"disabled\" is not read; use \"enabled\": false to turn it off"
            ));
        }
        if let Err(e) = validate(name, cfg, scope) {
            errors.push(format!("{source}: {e}"));
            continue;
        }
        let mut config = cfg.clone();
        normalize_aliases(&mut config);
        let entry = Server {
            name: name.into(),
            config,
            scope,
            source: source.clone(),
        };
        if let Some(other) = servers
            .iter_mut()
            .find(|s| s.name.replace('-', "_") == name.replace('-', "_"))
        {
            if other.name == name {
                *other = entry;
            } else {
                errors.push(format!(
                    "{source}: server \"{name}\" conflicts with \"{}\"",
                    other.name
                ));
            }
        } else {
            servers.push(entry);
        }
    }
    doc["autoEnableCodemode"].as_bool()
}

fn discover(name: &str, cfg: &Value, report: &mut Value) -> Result<(), Error> {
    let (mut client, caps, tools) = Client::connect(name, cfg, None, &env::current_dir()?)?;
    if caps.has_key("tools") {
        for tool in tools {
            let name = tool["name"].as_str().ok_or("Missing tool name")?;
            report["tools"].push(name)?;
            let exposure = exposure(cfg, name);
            if report["exposure"] != exposure {
                report["toolExposure"][name] = exposure.into();
            }
        }
    }
    if caps.has_key("resources") {
        for (method, key) in [
            ("resources/list", "resources"),
            ("resources/templates/list", "resourceTemplates"),
        ] {
            let entries = client.pages(method, key).unwrap_or_default();
            report[key] = entries
                .iter()
                .filter(|item| super::resources::visible(item))
                .count()
                .into();
        }
    }
    Ok(())
}

pub(super) fn exposure<'a>(cfg: &'a Value, name: &str) -> &'a str {
    let overrides = &cfg["toolExposure"];
    let exposure = overrides[name].as_str().or_else(|| {
        overrides.entries().find_map(|(pattern, value)| {
            if !pattern.contains('*') {
                return None;
            }
            let regex = format!(
                "^{}$",
                pattern
                    .split('*')
                    .map(regex_lite::escape)
                    .collect::<Vec<_>>()
                    .join(".*")
            );
            regex_lite::Regex::new(&regex)
                .ok()?
                .is_match(name)
                .then(|| value.as_str())
                .flatten()
        })
    });
    normalize(exposure.or(cfg["exposure"].as_str()).unwrap_or("codemode"))
}

fn normalize(s: &str) -> &str {
    if s == "codemode-deferred" {
        "codemode"
    } else {
        s
    }
}

fn report(server: Server) -> Value {
    let cfg = &server.config;
    let enabled = cfg["enabled"] != false;
    let transport = cfg["url"].as_str().map(str::to_owned).unwrap_or_else(|| {
        std::iter::once(cfg["command"].as_str().unwrap_or_default())
            .chain(cfg["args"].members().filter_map(Value::as_str))
            .collect::<Vec<_>>()
            .join(" ")
    });
    let mut report = object! {name:server.name.as_str(),scope:server.scope,source:server.source,enabled:enabled,
    exposure:normalize(cfg["exposure"].as_str().unwrap_or("codemode")),transport:transport,state:"disabled",tools:[]};
    if enabled {
        match discover(&server.name, cfg, &mut report) {
            Ok(()) => report["state"] = "connected".into(),
            Err(e) if e.is::<super::http::AuthRequired>() => {
                report["state"] = "needs-auth".into();
            }
            Err(e) => {
                report["state"] = "failed".into();
                report["error"] = e.to_string().into();
            }
        }
    }
    report
}

/// A server in this file whose tools would be named like `name`'s (`-` and `_` are alike).
pub(super) fn clashing_name(dir: &Path, scope: &'static str, name: &str) -> Option<String> {
    let mut entries = Vec::new();
    load(dir, scope, &mut entries, &mut Vec::new());
    entries
        .into_iter()
        .map(|s| s.name)
        .find(|other| other != name && other.replace('-', "_") == name.replace('-', "_"))
}

pub(super) fn definition_in(dir: &Path, scope: &'static str, name: &str) -> Option<String> {
    let mut entries = Vec::new();
    load(dir, scope, &mut entries, &mut Vec::new());
    entries
        .into_iter()
        .find(|s| s.name == name)
        .map(|s| s.source)
}
struct Config {
    agent: std::path::PathBuf,
    servers: Vec<Server>,
    errors: Vec<String>,
    note: Option<String>,
}
fn configured() -> Result<Config, Error> {
    let agent = std::path::absolute(resources::agent_dir()?)?;
    let cwd = env::current_dir()?;
    let project = cwd.join(".pi");
    let store = resources::config(&agent, "trust.json")?;
    let trusted =
        resources::saved_trust(&store, &cwd.canonicalize()?)?.is_some_and(|(_, trusted)| trusted);
    let mut servers = Vec::new();
    let mut errors = Vec::new();
    load_scopes(&agent, &cwd, trusted, &mut servers, &mut errors);
    let project_file = project.join("mcp.json");
    let mut note = None;
    if !trusted && project_file.exists() {
        note = Some(format!(
            "{} is ignored because the project is not trusted. Start typo in the project to trust it.",
            project_file.display()
        ));
    }
    Ok(Config {
        agent,
        servers,
        errors,
        note,
    })
}
fn oauth_server(name: &str) -> Result<(Value, url::Url), Error> {
    let Config { servers, note, .. } = configured()?;
    let entry = servers.iter().find(|s| s.name == name).ok_or_else(|| {
        let names = servers
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "No MCP server named \"{name}\".{} Configured: {}.",
            note.as_ref().map(|s| format!(" {s}")).unwrap_or_default(),
            if names.is_empty() { "none" } else { &names }
        )
    })?;
    let cfg = &entry.config;
    if !cfg["url"].is_string()
        || cfg.has_key("auth")
        || cfg["headers"]
            .entries()
            .any(|(k, _)| k.eq_ignore_ascii_case("authorization"))
    {
        return Err(format!("MCP server \"{name}\" does not use OAuth. Only HTTP servers without an Authorization header do.").into());
    }
    let url = super::http::server_url(cfg["url"].as_str().expect("HTTP URL"))?;
    Ok((cfg.clone(), url))
}

pub fn login(args: &[String]) -> Result<(), Error> {
    let parsed = super::Options::parse(args, &[], &["timeout"], usize::MAX)?;
    let name = parsed.name("login <server>")?;
    let timeout = parsed.value("timeout").unwrap_or("300");
    let (cfg, url) = oauth_server(name)?;
    let timeout = timeout
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n > 0.)
        .ok_or("--timeout must be a positive number of seconds.")?;
    let timeout = std::time::Duration::try_from_secs_f64(timeout)?;
    let connect =
        || Client::connect(name, &cfg, None, &env::current_dir()?).map(|(_, _, tools)| tools.len());
    match connect() {
        Ok(n) => {
            println!("Already signed in to MCP server \"{name}\" ({n} tools).");
            return Ok(());
        }
        Err(e) => match e.downcast_ref::<super::http::AuthRequired>() {
            Some(challenge) => {
                super::oauth_login::sign_in(name, &url, &cfg["oauth"], challenge, timeout)
                    .map_err(|e| if e.is::<super::oauth_login::Cancelled>() || e.is::<super::oauth_login::TimedOut>() {
                        format!("Sign-in to MCP server \"{name}\" was cancelled or not completed within {} seconds.",timeout.as_secs_f64().round())
                    } else {format!("Sign-in to MCP server \"{name}\" failed: {e}")})?
            }
            None => return Err(format!("MCP server \"{name}\" failed to connect: {e}").into()),
        },
    }
    let n = connect().map_err(|e| format!("Signed in, but {e}"))?;
    println!("Signed in to MCP server \"{name}\" ({n} tools).");
    Ok(())
}

pub fn logout(args: &[String]) -> Result<(), Error> {
    let parsed = super::Options::parse(args, &[], &[], usize::MAX)?;
    let name = parsed.name("logout <server>")?;
    let (_, url) = oauth_server(name)?;
    if super::oauth_store::Store::new(name, &url)?.remove()? {
        println!("Signed out of MCP server \"{name}\".");
    } else {
        println!("No stored credentials for MCP server \"{name}\".");
    }
    Ok(())
}

/// What a server or its file says, without the characters that drive a terminal.
fn shown(value: &Value) -> String {
    printable(&value.to_string())
}

pub fn run(args: &[String]) -> Result<std::process::ExitCode, Error> {
    let parsed = super::Options::parse(args, &["json"], &[], usize::MAX)?;
    if !parsed.positional.is_empty() {
        return Err(format!("Usage: typo mcp list [--json]\n{}", super::HINT).into());
    }
    let Config {
        agent,
        servers,
        errors,
        note,
    } = configured()?;
    let mut reports = super::map_servers(servers, report);
    let no_node = matches!(
        crate::process_env::command("node").arg("--version").output(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound
    );
    for r in &mut reports {
        if no_node
            && r["enabled"] == true
            && (r["exposure"] == "codemode" || r["toolExposure"].entries().any(|(_, e)| *e == "codemode"))
        {
            r["warning"] = "Its tools run in codemode, which needs Node.js: there is no `node` on PATH. Install Node.js, or add the server again with --exposure direct.".into();
        }
    }
    let failed = !errors.is_empty()
        || reports
            .iter()
            .any(|r| r["enabled"] == true && r["state"] != "connected");
    if parsed.value("json").is_some() {
        let mut doc = object! {servers:reports,errors:errors};
        if let Some(n) = note {
            doc["note"] = n.into();
        }
        println!("{}", doc.pretty(2));
    } else {
        if reports.is_empty() && errors.is_empty() {
            println!("No MCP servers yet. Add one with: typo mcp add <name> -- <command>");
        }
        for r in reports {
            let tools = &r["tools"];
            let n = tools.len();
            let state = if r["state"] == "connected" {
                format!("connected, {n} tool{}", if n == 1 { "" } else { "s" })
            } else if r["state"] == "needs-auth" {
                "needs sign-in".into()
            } else {
                r["state"].to_string()
            };
            println!(
                "{}: {state} ({}, {})\n  {}",
                shown(&r["name"]), r["exposure"], r["scope"], shown(&r["transport"])
            );
            if n > 0 {
                println!(
                    "  tools: {}",
                    tools
                        .members()
                        .filter_map(Value::as_str)
                        .map(|name| {
                            if let Some(e) = r["toolExposure"][name].as_str() {
                                format!("{} [{e}]", printable(name))
                            } else {
                                printable(name)
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
            if r.has_key("resources") {
                println!(
                    "  resources: {}, URI templates: {}",
                    r["resources"], r["resourceTemplates"]
                );
            }
            if r["state"] == "needs-auth" {
                println!("  sign in with: typo mcp login {}", shown(&r["name"]));
            }
            if let Some(err) = r["error"].as_str() {
                println!("  {}", printable(err).replace('\n', "\n  "));
            }
            if let Some(warning) = r["warning"].as_str() {
                println!("  {}", printable(warning));
            }
        }
        for e in errors {
            println!("config error: {}", printable(&e));
        }
        if let Some(n) = note {
            println!("{n}");
        }
    }
    Ok(if failed {
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    })
}

#[cfg(test)]
mod config_key_tests {
    #[test]
    fn keys_that_are_not_read_are_named() {
        let dir = std::env::temp_dir().join(format!("typo-mcp-keys-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let problems = |text: &str| {
            std::fs::write(dir.join("mcp.json"), text).unwrap();
            let mut errors = Vec::new();
            super::load(&dir, "global", &mut Vec::new(), &mut errors);
            errors.join("\n")
        };
        assert!(problems(r#"{"servers":{"a":{"command":"true"}}}"#).contains("\"mcpServers\""));
        assert!(problems(r#"{"mcpServers":{"h":{"command":"true","disabled":true}}}"#).contains("\"enabled\": false"));
        assert_eq!(problems(r#"{"autoEnableCodemode":true}"#), "");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
