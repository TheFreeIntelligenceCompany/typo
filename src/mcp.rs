mod arguments;
pub(crate) mod bus_bridge;
mod client;
pub(crate) use client::BatchEvent;
mod http;
mod list;
mod log;
mod oauth_discovery;
mod oauth_login;
#[cfg(any(unix, windows))]
pub(crate) use oauth_login::{browser_request_validated, open_browser};
pub(crate) use oauth_refresh::post_cancellable;
mod oauth_refresh;
mod oauth_store;
mod registry;
mod resources;
mod result;
pub(crate) mod search;
pub(crate) mod server;
pub(crate) use registry::CatalogPublisher;
pub use registry::Registry;
#[cfg(any(unix, windows))]
pub(crate) use registry::ServerView;
mod stdio;
use crate::{Error, resources as config_resources};
use json::JsonValue as Value;
use std::{env, path::Path};

pub(crate) fn command_arguments(text: &str) -> Option<&str> {
    let args = text.strip_prefix("/mcp")?;
    (args.is_empty() || args.starts_with(char::is_whitespace)).then_some(args.trim())
}

pub(crate) const COMMAND_USAGE: &str =
    "Usage: /mcp, /mcp add <name> <command or URL>, /mcp remove <name>, /mcp login [server], /mcp logout [server], /mcp reconnect [server], /mcp enable <server>, /mcp disable <server>";

pub(crate) fn command_metadata() -> Value {
    json::object! {name:"mcp",description:"Manage MCP servers: add, remove, sign in, reconnect, enable or disable",
    source:"extension",sourceInfo:{path:"builtin:mcp",source:"builtin",scope:"temporary",origin:"top-level"}}
}

// Keep handshakes concurrent without creating a thread for every configured server.
// Configuration order determines tool collisions and the order of CLI reports.
fn map_servers<T: Send, R: Send>(servers: Vec<T>, check: impl Fn(T) -> R + Sync) -> Vec<R> {
    let workers = servers.len().min(16);
    if workers < 2 {
        return servers.into_iter().map(check).collect();
    }
    let pending = std::sync::Mutex::new(servers.into_iter().enumerate());
    let results = std::sync::Mutex::new(Vec::with_capacity(workers));
    let work = || loop {
        let item = pending.lock().expect("MCP server queue").next();
        let Some((index, server)) = item else {
            break;
        };
        let result = check(server);
        results.lock().expect("MCP results").push((index, result));
    };
    std::thread::scope(|scope| {
        for _ in 1..workers {
            if std::thread::Builder::new()
                .spawn_scoped(scope, work)
                .is_err()
            {
                break;
            }
        }
        work();
    });
    let mut results = results.into_inner().expect("MCP results");
    results.sort_unstable_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

const HELP: &str = r#"Usage:
  typo mcp add <server> [options] -- <command> [args...]
  typo mcp add <server> [options] --url <url>
  typo mcp remove <server> [-l]
  typo mcp list [--json]
  typo mcp login <server> [--timeout <seconds>]
  typo mcp logout <server>
  typo mcp serve [options]
  typo mcp bus-bridge

Configure and check MCP servers and sign in to OAuth servers without starting a session.
Reads ~/.typo/agent/mcp.json and, in trusted projects, .pi/mcp.json.

Commands:
  add <server>            Add or replace a server in mcp.json
  remove <server>         Remove a server from mcp.json
  list                    Show state, tools, and errors (exits 1 on failure)
  login <server>          Sign in through the browser
  logout <server>         Delete the stored OAuth credentials
  serve [options]         Run Typo as a general-purpose inbound stdio MCP server
  bus-bridge              Run authenticated stdio MCP server bridging external harnesses to Typo's Tree Bus

Options for add and remove:
  -l, --local             Use .pi/mcp.json in the current project instead of the global file

Options for add:
  --url <url>             Streamable HTTP server URL (instead of a command; may be
                          left out before an http:// or https:// address)
  --env <KEY=VALUE>       Environment variable for a stdio server (repeatable)
  --cwd <dir>             Working directory for a stdio server
  --header <KEY=VALUE>    HTTP header (repeatable)
  --bearer-token-env-var <NAME>
                          Send "Authorization: Bearer ${NAME}"
  --oauth-client-id <id>  Pre-registered OAuth client id
  --oauth-client-secret <secret>
                          OAuth client secret (may be ${NAME} or !command)
  --oauth-callback-port <port>
                          Fixed OAuth callback port
  --oauth-client-name <name>
                          Client name sent when registering with the OAuth server
  --exposure <mode>       codemode (default), deferred, direct, or hidden
  --description <text>    What the server offers, shown in the system prompt

Other options:
  --json                  Print the list as JSON
  --timeout <seconds>     How long login waits for the browser (default: 300)"#;

const HINT: &str = "Use \"typo mcp --help\" for usage.";

#[derive(Default)]
struct Options<'a> {
    positional: Vec<&'a str>,
    values: std::collections::BTreeMap<&'a str, Vec<&'a str>>,
}
impl<'a> Options<'a> {
    fn parse(
        args: &'a [String],
        flags: &[&str],
        options: &[&str],
        limit: usize,
    ) -> Result<Self, Error> {
        let mut result = Self::default();
        let mut args = args.iter().map(String::as_str);
        while let Some(arg) = args.next() {
            if arg == "--" {
                result.positional.extend(args);
                break;
            }
            if result.positional.len() >= limit {
                result.positional.push(arg);
                result.positional.extend(args);
                break;
            }
            let arg = if arg == "-l" { "--local" } else { arg };
            if let Some(name) = arg.strip_prefix("--") {
                let value = if flags.contains(&name) {
                    ""
                } else if options.contains(&name) {
                    args.next().ok_or_else(|| format!("{arg} needs a value."))?
                } else {
                    return Err(format!("Unknown option {arg}.\n{HINT}").into());
                };
                result.values.entry(name).or_default().push(value);
            } else {
                result.positional.push(arg);
            }
        }
        Ok(result)
    }
    fn value(&self, key: &str) -> Option<&'a str> {
        self.values.get(key)?.last().copied()
    }
    fn name(&self, usage: &str) -> Result<&'a str, Error> {
        match self.positional.as_slice() {
            [name] if !name.is_empty() => Ok(name),
            _ => Err(format!("Usage: typo mcp {usage}\n{HINT}").into()),
        }
    }
    fn pairs(&self, key: &str) -> Result<Value, Error> {
        let mut map = Value::new_object();
        for pair in self.values.get(key).into_iter().flatten() {
            let (name, value) = pair
                .split_once('=')
                .filter(|(k, _)| !k.is_empty())
                .ok_or_else(|| format!("--{key} expects KEY=VALUE, got \"{pair}\"."))?;
            map[name] = value.into();
        }
        Ok(map)
    }
}

pub fn run(args: Vec<String>) -> Result<std::process::ExitCode, Error> {
    use std::process::ExitCode;
    if let Some(first) = args.first()
        && first == "serve"
    {
        server::run(&args[1..])?;
        return Ok(ExitCode::SUCCESS);
    }
    if args.is_empty()
        || args[0] == "help"
        || args.iter().any(|s| matches!(s.as_str(), "-h" | "--help"))
    {
        println!("{HELP}");
        return Ok(ExitCode::SUCCESS);
    }
    let rest = &args[1..];
    match args[0].as_str() {
        "list" => return list::run(rest),
        "login" => list::login(rest)?,
        "logout" => list::logout(rest)?,
        "add" => println!("{}\nCheck it with: typo mcp list", edit_command(rest, true)?),
        "remove" => println!("{}", edit_command(rest, false)?),
        "bus-bridge" => bus_bridge::run()?,
        cmd => return Err(format!("Unknown mcp command \"{cmd}\".\n{HINT}").into()),
    }
    Ok(ExitCode::SUCCESS)
}

/// Whether the file `mcp remove` would edit holds this server. A project that is not
/// trusted keeps its servers out of the loaded list, yet they can still be removed.
pub(crate) fn defined(local: bool, name: &str) -> Result<bool, Error> {
    let (dir, scope) = if local {
        (env::current_dir()?.join(".pi"), "project")
    } else {
        (std::path::absolute(config_resources::agent_dir()?)?, "global")
    };
    Ok(list::definition_in(&dir, scope, name).is_some())
}

/// `mcp add` and `mcp remove`, returning what to say.
pub(crate) fn edit_command(args: &[String], add: bool) -> Result<String, Error> {
    const HTTP: &[&str] = &[
        "header",
        "bearer-token-env-var",
        "oauth-client-id",
        "oauth-client-secret",
        "oauth-callback-port",
        "oauth-client-name",
    ];
    let allowed = &[
        "url",
        "env",
        "cwd",
        "header",
        "bearer-token-env-var",
        "oauth-client-id",
        "oauth-client-secret",
        "oauth-callback-port",
        "oauth-client-name",
        "exposure",
        "description",
    ];
    let parse = |limit| Options::parse(args, &["local"], if add { allowed } else { &[] }, limit);
    let web = |s: &&str| s.starts_with("http://") || s.starts_with("https://");
    let mut opts = parse(if add { 2 } else { usize::MAX })?;
    // An address where the command would be is the server's URL, and options may follow it.
    let bare_url = add && opts.value("url").is_none() && opts.positional.get(1).is_some_and(web);
    if bare_url {
        opts = parse(usize::MAX)?;
    }
    let local = opts.value("local").is_some();
    let mut config = Value::new_object();
    let mut may_need_login = false;
    let name = if add {
        let usage = format!(
            "Usage: typo mcp add <server> [options] (--url <url> | -- <command> [args...])\n{HINT}"
        );
        let (&name, mut command) = opts.positional.split_first().ok_or_else(|| usage.clone())?;
        let mut url = opts.value("url");
        if bare_url && let [address] = command {
            (url, command) = (Some(*address), &[]);
        }
        if name.is_empty() || url.is_some() != command.is_empty() || bare_url && !command.is_empty() {
            return Err(usage.into());
        }
        let (misplaced, transport) = if url.is_some() {
            (&["env", "cwd"][..], "stdio servers")
        } else {
            (HTTP, "HTTP servers (--url)")
        };
        if let Some(opt) = misplaced.iter().find(|k| opts.value(k).is_some()) {
            return Err(format!("--{opt} only applies to {transport}.").into());
        }
        if let Some(url) = url {
            config["url"] = url.into();
            let mut headers = opts.pairs("header")?;
            if let Some(bearer) = opts.value("bearer-token-env-var") {
                headers["Authorization"] = format!("Bearer ${{{bearer}}}").into();
            }
            may_need_login = !headers
                .entries()
                .any(|(k, _)| k.eq_ignore_ascii_case("authorization"));
            if !headers.is_empty() {
                config["headers"] = headers;
            }
            for (key, field) in [
                ("oauth-client-id", "clientId"),
                ("oauth-client-secret", "clientSecret"),
                ("oauth-client-name", "clientName"),
            ] {
                if let Some(v) = opts.value(key) {
                    config["oauth"][field] = v.into();
                }
            }
            if let Some(port) = opts.value("oauth-callback-port") {
                config["oauth"]["callbackPort"] = port
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .map(Value::from)
                    .unwrap_or(Value::Null);
            }
        } else {
            config["command"] = command[0].into();
            if command.len() > 1 {
                config["args"] = Value::Array(command[1..].iter().map(|s| (*s).into()).collect());
            }
            let env = opts.pairs("env")?;
            if !env.is_empty() {
                config["env"] = env;
            }
            if let Some(cwd) = opts.value("cwd") {
                config["cwd"] = cwd.into();
            }
        }
        for key in ["exposure", "description"] {
            if let Some(v) = opts.value(key) {
                config[key] = v.into();
            }
        }
        list::validate(name, &config, if local { "project" } else { "global" })?;
        if config["exposure"] == "codemode-deferred" {
            config["exposure"] = "codemode".into();
        }
        name
    } else {
        opts.name("remove <server> [-l]")?
    };
    let cwd = env::current_dir()?;
    let dir = if local {
        cwd.join(".pi")
    } else {
        std::path::absolute(config_resources::agent_dir()?)?
    };
    if add {
        let (other, scope) = if local {
            (config_resources::agent_dir()?, "global")
        } else {
            (cwd.join(".pi"), "project")
        };
        if let Some(taken) = list::clashing_name(&other, scope, name) {
            return Err(clash(name, &taken).into());
        }
    }
    let mut said = edit(&dir, name, add.then_some(config), local)?;
    if add && local {
        let store = config_resources::config(&config_resources::agent_dir()?, "trust.json")?;
        if !config_resources::saved_trust(&store, &cwd.canonicalize()?)?
            .is_some_and(|(_, trusted)| trusted)
        {
            said.push_str(&format!(
                "\nThe project is not trusted, so {} is ignored until you start typo in the project and trust it.",
                dir.join("mcp.json").display()
            ));
        }
    }
    if add && may_need_login {
        said.push_str(&format!("\nIf it requires sign-in: typo mcp login {name}"));
    }
    Ok(said)
}

fn clash(name: &str, taken: &str) -> String {
    format!("Server \"{name}\" conflicts with \"{taken}\": their tools would have the same names. Choose another name.")
}

fn edit(dir: &Path, name: &str, config: Option<Value>, local: bool) -> Result<String, Error> {
    let path = dir.join("mcp.json");
    let scope = if local { "project" } else { "global" };
    let missing = || -> Result<String, Error> {
        let (other_dir, other_scope, suggestion) = if local {
            (config_resources::agent_dir()?, "global", "omit --local")
        } else {
            (env::current_dir()?.join(".pi"), "project", "use --local")
        };
        let note = list::definition_in(&other_dir, other_scope, name)
            .map(|source| format!(" It is defined in {source}; {suggestion}."))
            .unwrap_or_default();
        Err(format!(
            "No {scope} MCP server named \"{name}\" in {}.{note}",
            path.display()
        )
        .into())
    };
    if config.is_none() && !path.try_exists()? {
        return missing();
    }
    let mut action = "Removed";
    let mut found = true;
    config_resources::update_json_with_indent(
        dir,
        "mcp.json",
        || {
            let text = match std::fs::read_to_string(&path) {
                Ok(text) => text,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    return Ok((Value::new_object(), "  ".into()));
                }
                Err(e) => return Err(e.into()),
            };
            let indent = text
                .lines()
                .find_map(|line| {
                    let rest = line.trim_start_matches([' ', '\t']);
                    (rest.len() < line.len() && !rest.is_empty())
                        .then(|| &line[..(line.len() - rest.len()).min(10)])
                })
                .unwrap_or("  ")
                .to_owned();
            // Read as `mcp list` and sessions read it, byte order mark and all.
            Ok((json::parse(text.trim_start_matches('\u{feff}'))?, indent))
        },
        |doc| {
            if !doc.is_object() || doc.has_key("mcpServers") && !doc["mcpServers"].is_object() {
                return Err("expected an object with an \"mcpServers\" object".into());
            }
            let exists = doc["mcpServers"].has_key(name);
            if config.is_some()
                && !exists
                && let Some((taken, _)) = doc["mcpServers"]
                    .entries()
                    .find(|(other, _)| other.replace('-', "_") == name.replace('-', "_"))
            {
                return Err(clash(name, taken).into());
            }
            if let Some(config) = config {
                action = if exists { "Replaced" } else { "Added" };
                doc["mcpServers"][name] = config;
            } else if exists {
                doc["mcpServers"].remove(name);
            } else {
                found = false;
                return Ok(false);
            }
            Ok(true)
        },
    )
    .map_err(|e| format!("Could not update {}: {e}", path.display()))?;
    if !found {
        return missing();
    }
    let prep = if action == "Removed" { "from" } else { "in" };
    Ok(format!(
        "{action} {scope} MCP server \"{name}\" {prep} {}.",
        path.display()
    ))
}
