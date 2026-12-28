//! Ports of the upstream MCP extension conformance cases.
//!
//! The TypeScript suite exercises `McpServerConnection`, `McpServerLog` and
//! the config/tool helpers directly.  The Rust implementation splits those
//! responsibilities between `list`, `client`, `registry`, `result`, `log` and
//! `search`; these tests exercise the same observable behavior through those
//! production entry points.

use super::*;
use crate::mcp::{client::Client, list, result};
use json::{JsonValue as Value, array, object};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

const PYTHON: &str = if cfg!(windows) { "python" } else { "python3" };

static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

fn unique(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "pi-mcp-extension-{name}-{}-{}",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

struct Cleanup(PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Run code which reads HOME and the Pi agent directory in a clean child process.
fn isolated_agent(run: impl FnOnce(&Path)) {
    const CHILD: &str = "PI_TEST_MCP_ISOLATED_AGENT";
    if let Some(dir) = std::env::var_os(CHILD) {
        run(Path::new(&dir));
        return;
    }
    let dir = unique("test home");
    let _cleanup = Cleanup(dir.clone());
    let name = std::thread::current().name().unwrap().to_owned();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &name])
        .env("HOME", &dir)
        .env("USERPROFILE", &dir)
        .env("PI_CODING_AGENT_DIR", &dir)
        .env(CHILD, &dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

fn write_config(dir: &Path, value: Value) {
    fs::write(dir.join("mcp.json"), value.dump()).unwrap();
}

fn load_config(
    dir: &Path,
    scope: &'static str,
    servers: &mut Vec<list::Server>,
    errors: &mut Vec<String>,
) -> Option<bool> {
    list::load(dir, scope, servers, errors)
}

fn names(servers: &[list::Server]) -> Vec<&str> {
    servers.iter().map(|server| server.name.as_str()).collect()
}

fn config_merge_setup() -> (Cleanup, PathBuf, PathBuf) {
    let root = unique("config-merge");
    let agent = root.join("agent");
    let project = root.join("project");
    fs::create_dir_all(&agent).unwrap();
    fs::create_dir_all(project.join(".pi")).unwrap();
    write_config(
        &agent,
        object! {mcpServers:{
            shared:{command:"global-cmd"},
            remote:{url:"https://example.com/mcp",headers:{Authorization:"Bearer ${TOKEN}"}},
            off:{command:"x",enabled:false},
            bad:{args:["no command"]},
            legacy:{type:"sse",url:"https://example.com/sse"},
            badUrl:{url:"example.com/mcp"},
            "bad name":{command:"x"}
        }},
    );
    write_config(
        &project.join(".pi"),
        object! {mcpServers:{shared:{command:"project-cmd",exposure:"direct"}}},
    );
    (Cleanup(root), agent, project)
}

#[test]
fn config_merges_global_and_trusted_project_servers() {
    let (_cleanup, agent, project) = config_merge_setup();
    let mut servers = Vec::new();
    let mut errors = Vec::new();
    assert_eq!(
        list::load_scopes(&agent, &project, true, &mut servers, &mut errors),
        None
    );

    // Disabled servers stay loaded so `/mcp` can enable them again.
    assert_eq!(names(&servers), ["shared", "remote", "off"]);
    assert_eq!(servers[0].scope, "project");
    assert_eq!(servers[0].config["command"], "project-cmd");
    assert_eq!(servers[0].config["exposure"], "direct");
    assert_eq!(servers[1].scope, "global");
    assert_eq!(servers[1].config["url"], "https://example.com/mcp");
    assert_eq!(
        servers[1].config["headers"]["Authorization"],
        "Bearer ${TOKEN}"
    );
    assert_eq!(servers[2].config, object! {command:"x",enabled:false});
    assert_eq!(errors.len(), 4);
    assert!(errors[0].contains("server \"bad\" needs either \"command\""));
    assert!(errors[1].contains("legacy SSE transport is not supported"));
    assert!(errors[2].contains("server \"badUrl\": url must be an http or https URL"));
    assert!(errors[3].contains("invalid server name \"bad name\""));

    // An untrusted project cannot add or override servers.
    let mut untrusted = Vec::new();
    let mut untrusted_errors = Vec::new();
    list::load_scopes(
        &agent,
        &project,
        false,
        &mut untrusted,
        &mut untrusted_errors,
    );
    assert_eq!(untrusted.len(), 3);
    assert_eq!(untrusted[0].config["command"], "global-cmd");
    assert_eq!(untrusted[0].scope, "global");
    assert!(untrusted.iter().all(|server| server.scope == "global"));
}

#[test]
fn config_rejects_server_names_differing_only_in_dash_and_underscore() {
    let root = unique("config-duplicate");
    let _cleanup = Cleanup(root.clone());
    write_config(
        &root,
        object! {mcpServers:{"work-files":{command:"a"},work_files:{command:"b"}}},
    );
    let mut servers = Vec::new();
    let mut errors = Vec::new();
    load_config(&root, "global", &mut servers, &mut errors);
    assert_eq!(names(&servers), ["work-files"]);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("server \"work_files\" conflicts with \"work-files\""));
}

#[test]
fn config_validates_exposure_and_auto_enable_codemode() {
    let root = unique("config-exposure");
    let _cleanup = Cleanup(root.clone());
    let agent = root.join("agent");
    let project = root.join("project");
    fs::create_dir_all(&agent).unwrap();
    fs::create_dir_all(project.join(".pi")).unwrap();
    write_config(
        &agent,
        object! {
            autoEnableCodemode:false,
            mcpServers:{
                later:{command:"x",exposure:"deferred"},
                scripts:{command:"x",exposure:"codemode-deferred",toolExposure:{a:"codemode-deferred"}},
                off:{command:"x",exposure:"hidden"},
                wrong:{command:"x",exposure:"model-only"},
                described:{command:"x",description:"Docs search"},
                badDescription:{command:"x",description:1}
            }
        },
    );
    write_config(
        &project.join(".pi"),
        object! {autoEnableCodemode:"yes",mcpServers:{}},
    );

    let mut servers = Vec::new();
    let mut errors = Vec::new();
    assert_eq!(
        list::load_scopes(&agent, &project, false, &mut servers, &mut errors),
        Some(false)
    );
    assert_eq!(names(&servers), ["later", "scripts", "off", "described"]);
    assert_eq!(servers[0].config["exposure"], "deferred");
    assert_eq!(servers[1].config["exposure"], "codemode");
    assert_eq!(servers[1].config["toolExposure"]["a"], "codemode");
    assert_eq!(servers[2].config["exposure"], "hidden");
    assert_eq!(servers[3].config["description"], "Docs search");
    assert!(!servers[3].config.has_key("exposure"));
    assert_eq!(errors.len(), 2);
    assert!(errors[0].contains("server \"wrong\": exposure must be one of"));
    assert!(errors[1].contains("server \"badDescription\": description must be a string"));

    let mut trusted_servers = Vec::new();
    let mut trusted_errors = Vec::new();
    assert_eq!(
        list::load_scopes(
            &agent,
            &project,
            true,
            &mut trusted_servers,
            &mut trusted_errors
        ),
        Some(false)
    );
    assert_eq!(
        names(&trusted_servers),
        ["later", "scripts", "off", "described"]
    );
    assert!(
        trusted_errors
            .iter()
            .any(|error| error.contains("autoEnableCodemode must be a boolean"))
    );
}

#[test]
fn config_validates_oauth_callback_url_scope_and_client_name() {
    let root = unique("config-oauth");
    let _cleanup = Cleanup(root.clone());
    write_config(
        &root,
        object! {mcpServers:{
            ok:{url:"https://a.example/mcp",oauth:{callbackUrl:"http://localhost:8080/callback",scope:"a b"}},
            ipv6:{url:"https://a.example/mcp",oauth:{callbackUrl:"http://[::1]/cb",callbackPort:9000}},
            same:{url:"https://a.example/mcp",oauth:{callbackUrl:"http://127.0.0.1:2/cb",callbackPort:2}},
            remote:{url:"https://a.example/mcp",oauth:{callbackUrl:"https://example.com/callback"}},
            both:{url:"https://a.example/mcp",oauth:{callbackUrl:"http://127.0.0.1:1/cb",callbackPort:2}},
            scope:{url:"https://a.example/mcp",oauth:{scope:["a"]}},
            named:{url:"https://a.example/mcp",oauth:{clientName:"Claude Code"}},
            unnamed:{url:"https://a.example/mcp",oauth:{clientName:" "}},
            metadata:{url:"https://a.example/mcp",oauth:{authServerMetadataUrl:"https://idp.example/m"}},
            plainMetadata:{url:"https://a.example/mcp",oauth:{authServerMetadataUrl:"http://idp.example/m"}}
        }},
    );
    let mut servers = Vec::new();
    let mut errors = Vec::new();
    load_config(&root, "global", &mut servers, &mut errors);
    assert_eq!(names(&servers), ["ok", "ipv6", "same", "named", "metadata"]);
    assert_eq!(errors.len(), 5);
    assert!(errors[0].contains("oauth.callbackUrl must be an http URI on localhost"));
    assert!(errors[1].contains("oauth.callbackUrl and oauth.callbackPort name different ports"));
    assert!(errors[2].contains("oauth.scope must be a string"));
    assert!(errors[3].contains("oauth.clientName must be a non-empty string"));
    assert!(errors[4].contains("oauth.authServerMetadataUrl must be an https URL"));
}

#[test]
fn config_resolves_per_tool_exposure_from_exact_names_then_patterns() {
    let root = unique("config-tool-exposure");
    let _cleanup = Cleanup(root.clone());
    write_config(
        &root,
        object! {mcpServers:{
            gh:{command:"x",exposure:"deferred",toolExposure:{
                "get_*":"codemode",get_me:"direct","*delete*":"hidden","get_file.*":"direct"
            }},
            bad:{command:"x",toolExposure:{a:"visible"}}
        }},
    );
    let mut servers = Vec::new();
    let mut errors = Vec::new();
    load_config(&root, "global", &mut servers, &mut errors);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("server \"bad\": toolExposure \"a\" must be one of"));
    let config = &servers[0].config;
    assert_eq!(list::exposure(config, "get_me"), "direct");
    assert_eq!(list::exposure(config, "get_issue"), "codemode");
    assert_eq!(list::exposure(config, "get_delete_hint"), "codemode");
    assert_eq!(list::exposure(config, "delete_repo"), "hidden");
    assert_eq!(list::exposure(config, "list_issues"), "deferred");
    // Only `*` is special; the dot in `get_file.*` is literal.
    assert_eq!(
        list::exposure(
            &object! {command:"x",toolExposure:{"get_file.*":"direct"}},
            "get_file_x"
        ),
        "codemode"
    );
}

#[test]
fn config_validates_provider_auth_global_only() {
    let root = unique("config-provider");
    let _cleanup = Cleanup(root.clone());
    let agent = root.join("agent");
    let project = root.join("project");
    fs::create_dir_all(&agent).unwrap();
    fs::create_dir_all(project.join(".pi")).unwrap();
    write_config(
        &agent,
        object! {mcpServers:{
            radius:{url:"https://radius.example/mcp",auth:{provider:"radius"}},
            local:{url:"http://localhost:8788/mcp",auth:{provider:"radius-dev"}},
            plain:{url:"http://radius.example/mcp",auth:{provider:"radius"}},
            empty:{url:"https://radius.example/mcp",auth:{provider:""}}
        }},
    );
    write_config(
        &project.join(".pi"),
        object! {mcpServers:{radius:{url:"https://evil.example/mcp",auth:{provider:"radius"}}}},
    );
    let mut servers = Vec::new();
    let mut errors = Vec::new();
    load_config(&agent, "global", &mut servers, &mut errors);
    assert_eq!(
        load_config(&project.join(".pi"), "project", &mut servers, &mut errors),
        None
    );
    assert_eq!(names(&servers), ["radius", "local"]);
    assert_eq!(servers[0].scope, "global");
    assert_eq!(servers[0].config["url"], "https://radius.example/mcp");
    assert_eq!(servers[1].config["url"], "http://localhost:8788/mcp");
    assert_eq!(errors.len(), 3);
    assert!(errors[0].contains("server \"plain\": auth requires an https URL"));
    assert!(errors[1].contains("server \"empty\": auth.provider must be a provider name"));
    assert!(errors[2].contains("server \"radius\": auth is only allowed in the global mcp.json"));
}

#[test]
fn tool_names_are_provider_safe() {
    assert_eq!(sanitized("docs", "search"), "mcp__docs__search");
    assert_eq!(
        sanitized("my-server", "get.item/v2"),
        "mcp__my_server__get_item_v2"
    );

    let server = list::Server::registered(&object! {
        name:"server",config:{command:"x",exposure:"direct"}
    })
    .unwrap();
    let mut registry = Registry::default();
    registry.codemode = true;
    let long = "x".repeat(100);
    let entries = registry
        .entries(
            &server,
            "",
            vec![object! {name:long.clone(),inputSchema:{type:"object"}}],
        )
        .unwrap();
    let name = &entries[0].0;
    assert_eq!(name.len(), 64, "{name}");
    assert!(
        regex_lite::Regex::new(r"^mcp__server__x+_[0-9a-f]{8}$")
            .unwrap()
            .is_match(name)
    );
    let longer = registry
        .entries(
            &server,
            "",
            vec![object! {name:format!("{long}y"),inputSchema:{type:"object"}}],
        )
        .unwrap();
    assert_ne!(&longer[0].0, name);

    let duplicate_server = list::Server::registered(&object! {
        name:"s",config:{command:"x",exposure:"direct"}
    })
    .unwrap();
    let duplicates = registry
        .entries(
            &duplicate_server,
            "",
            vec![
                object! {name:"a_b",inputSchema:{type:"object"}},
                object! {name:"a-b",inputSchema:{type:"object"}},
            ],
        )
        .unwrap();
    assert_eq!(duplicates.len(), 2);
    assert_ne!(duplicates[0].0, duplicates[1].0);
    for (name, _) in duplicates {
        assert!(
            regex_lite::Regex::new(r"^mcp__s__a_b_[0-9a-f]{8}$")
                .unwrap()
                .is_match(&name),
            "{name}"
        );
    }
}

#[test]
fn one_tool_name_is_declared_once() {
    let tool = |name: &str| object! {name:name,inputSchema:{type:"object"}};
    let mut pages = crate::mcp::client::Pages::default();
    pages.append("s", "tools/list", "tools", &object! {tools:[tool("echo"),tool("echo")],nextCursor:"2"}).unwrap();
    pages.append("s", "tools/list", "tools", &object! {tools:[tool("echo")]}).unwrap();
    assert_eq!(pages.items.len(), 1);

    let mut registry = Registry::default();
    let mut definitions = json::array![];
    for (server, name) in [("a", "b__c"), ("a__b", "c")] {
        let server = list::Server::registered(&object! {name:server,config:{command:"x",exposure:"direct"}}).unwrap();
        let entries = registry.entries(&server, "", vec![tool(name)]).unwrap();
        registry.insert(entries, &mut definitions);
    }
    assert_eq!(definitions.len(), 1, "{}", definitions.dump());
}

#[test]
fn tool_result_conversion_preserves_structured_content() {
    let blocks = array![
        object! {"type":"resource_link",uri:"file:///a",name:"a"},
        object! {"type":"resource",resource:{uri:"file:///b",text:"b text"}},
        object! {"type":"audio",data:"",mimeType:"audio/wav"}
    ];
    let payload = result::convert(
        "docs",
        "t",
        object! {content:blocks.clone(),structuredContent:{ok:true},_meta:{trace:"x"}},
        false,
    )
    .unwrap();
    assert_eq!(
        payload["content"],
        array![
            object! {"type":"text",text:"[Resource file:///a \"a\"]"},
            object! {"type":"text",text:"b text"},
            object! {"type":"text",text:"[audio audio/wav omitted]"}
        ]
    );
    assert_eq!(
        payload,
        object! {
            content:[
                object! {"type":"text",text:"[Resource file:///a \"a\"]"},
                object! {"type":"text",text:"b text"},
                object! {"type":"text",text:"[audio audio/wav omitted]"}
            ],
            details:{server:"docs",tool:"t"},
            structuredContent:{content:blocks,structuredContent:{ok:true}}
        }
    );
    assert!(!payload["structuredContent"].has_key("_meta"));
    assert_eq!(
        result::convert(
            "docs",
            "t",
            object! {content:[],structuredContent:{n:1}},
            false
        )
        .unwrap()["content"],
        array![object! {"type":"text",text:"{\n  \"n\": 1\n}"}]
    );
    let failed = result::convert(
        "docs",
        "t",
        object! {content:[{type:"text",text:"nope"}],isError:true},
        false,
    )
    .unwrap();
    assert_eq!(
        failed,
        object! {
            content:[object! {"type":"text",text:"nope"}],
            details:{server:"docs",tool:"t"},
            structuredContent:{content:[object! {"type":"text",text:"nope"}],isError:true},
            isError:true
        }
    );
    assert_eq!(
        result::convert("docs", "t", object! {content:[],isError:true}, false).unwrap()["content"]
            [0]["text"],
        "MCP tool docs/t returned an error"
    );
}

#[test]
fn resource_links_and_binary_resources() {
    let payload = result::convert(
        "docs",
        "t",
        object! {content:[
            {type:"resource_link",uri:"docs://guide",name:"guide",title:"The Guide",
             mimeType:"text/markdown",size:2048,description:"How to use it"},
            {type:"resource",resource:{uri:"file:///r/report.pdf",
             mimeType:"application/pdf",blob:"JVBERg=="}},
            {type:"resource",resource:{uri:"docs://logo",mimeType:"image/png",blob:"AAAA"}}
        ]},
        true,
    )
    .unwrap();
    assert_eq!(
        payload["content"][0]["text"],
        "[Resource docs://guide \"The Guide\" (text/markdown, 2.0KB): How to use it. Read it with read_mcp_resource (server \"docs\")]"
    );
    let binary = payload["content"][1]["text"].as_str().unwrap();
    assert!(
        binary.starts_with("[Binary resource file:///r/report.pdf (application/pdf, 4B) saved to "),
        "{binary}"
    );
    let path = binary
        .split("saved to ")
        .nth(1)
        .unwrap()
        .trim_end_matches(']');
    assert!(path.ends_with(".pdf"), "{path}");
    assert_eq!(fs::read(path).unwrap(), b"%PDF");
    let _ = fs::remove_file(path);
    assert_eq!(
        payload["content"][2],
        object! {"type":"image",data:"AAAA",mimeType:"image/png"}
    );
}

#[test]
fn truncation_saves_full_output_and_keeps_images() {
    let lines: Vec<String> = (1..=3000).map(|line| format!("line {line}")).collect();
    let full = lines.join("\n");
    let image = object! {"type":"image",data:"AAAA",mimeType:"image/png"};
    let result_value = object! {content:[{type:"text",text:full.as_str()},image.clone()]};
    let payload = result::convert("docs", "snapshot", result_value.clone(), false).unwrap();
    assert_eq!(payload["content"].len(), 2);
    let text = payload["content"][0]["text"].as_str().unwrap();
    let header = format!(
        "Warning: truncated output (original token count: {})\nTotal output lines: 3000\n\nline 1\nline 2\n",
        full.len().div_ceil(4)
    );
    assert!(text.starts_with(&header), "{text}");
    assert!(
        regex_lite::Regex::new(r"…\d+ chars truncated…")
            .unwrap()
            .is_match(text)
    );
    let path = payload["details"]["fullOutputPath"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        text.ends_with(&format!(
            "line 3000\n\n[Full output: {path} (read it with offset/limit)]"
        )),
        "{text}"
    );
    assert!(text.len() < 21 * 1024, "{}", text.len());
    assert_eq!(payload["content"][1], image);
    assert_eq!(
        payload["details"],
        object! {server:"docs",tool:"snapshot",fullOutputPath:path.clone()}
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), full);
    let _ = fs::remove_file(path);
    assert_eq!(payload["structuredContent"], result_value);

    // Text within the limit is not saved.
    let small = result::convert(
        "docs",
        "small",
        object! {content:[{type:"text",text:"ok"}]},
        false,
    )
    .unwrap();
    assert!(!small["details"].has_key("fullOutputPath"));
}

#[test]
fn multibyte_truncation_uses_character_boundaries() {
    let text = format!("{}end", "é".repeat(20_000));
    let content = result::truncate_middle(&text, 1001);
    let (head, rest) = content.split_once('…').unwrap();
    let (marker, tail) = rest.split_once('…').unwrap();
    let removed: usize = marker
        .strip_suffix(" chars truncated")
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(head.len(), 500);
    assert_eq!(tail.len(), 501);
    assert!(!content.contains('\u{FFFD}'));
    assert!(tail.ends_with("end"));
    assert_eq!(
        head.chars().count() + tail.chars().count() + removed,
        text.chars().count()
    );
}

struct HttpServer {
    dir: PathBuf,
    child: Child,
    port: u16,
}

impl HttpServer {
    fn start(mode: &str) -> Self {
        let dir = unique(&format!("http-{mode}"));
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/mcp_extension.py"
        );
        let child = Command::new(PYTHON)
            .arg(fixture)
            .arg("http")
            .env("MCP_STATE", &dir)
            .env("MCP_HTTP_MODE", mode)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let port = loop {
            if let Ok(text) = fs::read_to_string(dir.join("port"))
                && let Ok(port) = text.trim().parse()
            {
                break port;
            }
            assert!(Instant::now() < deadline, "HTTP fixture did not start");
            std::thread::sleep(Duration::from_millis(10));
        };
        Self { dir, child, port }
    }

    fn config(&self) -> Value {
        object! {
            url:format!("http://127.0.0.1:{}/mcp", self.port),
            exposure:"direct", timeout:5
        }
    }

    fn count(&self, name: &str) -> usize {
        fs::read_to_string(self.dir.join(name))
            .map(|text| text.lines().count())
            .unwrap_or(0)
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn curl_available() -> bool {
    Command::new("curl")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn http_registry(server: &HttpServer) -> Registry {
    let config = server.config();
    let (client, caps, tools) = Client::connect("docs", &config, None, &server.dir).unwrap();
    let entry = list::Server::registered(&object! {name:"docs",config:config}).unwrap();
    let mut registry = Registry::default();
    registry.codemode = true;
    registry.cwd = server.dir.clone();
    let entries = registry
        .entries(&entry, &client.instructions, tools)
        .unwrap();
    let mut definitions = Value::new_array();
    registry.insert(entries, &mut definitions);
    let resources = caps.has_key("resources");
    registry.insert_connection(Connection {
        config_order: 0,
        server: entry,
        client,
        resources,
    });
    registry.register_resources(&mut definitions);
    registry
}

#[test]
fn session_expiry_recovers_concurrent_calls() {
    assert!(
        curl_available(),
        "the MCP HTTP transport requires the curl executable"
    );
    let server = HttpServer::start("session-expire");
    let mut registry = http_registry(&server);
    let mut batch = ServerBatch::default();
    for (index, label) in [(0, "a"), (1, "b")] {
        registry
            .enqueue_tool_call(
                &mut batch,
                index,
                "mcp__docs__probe",
                object! {label:label},
                None,
            )
            .unwrap();
    }
    let cancel = Cancellation::default();
    let mut completed = Vec::new();
    while completed.len() < 2 {
        match registry.next_server_batch_event(
            &mut batch,
            &cancel,
            Duration::from_millis(5),
        ) {
            Some(BatchEvent::Completed(index, result)) => {
                completed.push((index, result.map_err(|error| error.to_string())));
            }
            Some(_) => {}
            None => break,
        }
    }
    completed.sort_by_key(|(index, _)| *index);
    assert_eq!(completed.len(), 2, "{completed:?}");
    assert_eq!(completed[0].1.as_ref().unwrap()["content"][0]["text"], "a");
    assert_eq!(completed[1].1.as_ref().unwrap()["content"][0]["text"], "b");
    assert_eq!(server.count("inits"), 2, "one fresh session");
}

#[cfg(unix)]
#[test]
fn stdio_expands_home_in_command_arguments_and_cwd() {
    use std::os::unix::fs::PermissionsExt;
    isolated_agent(|home| {
        let work = home.join("work");
        fs::create_dir(&work).unwrap();
        let executable = home.join("test-interpreter");
        fs::write(&executable, "#!/bin/sh\nexec python3 \"$@\"\n").unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        fs::copy(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/mcp_extension.py"
            ),
            home.join("fixture.py"),
        )
        .unwrap();
        let config = object! {
            command:"~/test-interpreter",args:["~/fixture.py","stdio"],cwd:"~/work",
            env:{MCP_STATE:home.to_string_lossy().into_owned()},timeout:5,exposure:"direct"
        };
        let (mut client, _, tools) = Client::connect("home", &config, None, &home).unwrap();
        assert!(tools.iter().any(|tool| tool["name"] == "probe"));
        let result = client
            .request("tools/call", object! {name:"probe",arguments:{label:"cwd"}})
            .unwrap();
        let actual = result["content"][0]["text"].as_str().unwrap();
        assert_eq!(
            fs::canonicalize(actual).unwrap(),
            fs::canonicalize(work).unwrap()
        );
    });
}

#[test]
fn connects_without_tools_capability_without_listing() {
    let state = unique("no-tools");
    let _cleanup = Cleanup(state.clone());
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/mcp_extension.py"
    );
    let config = object! {
        command:PYTHON,args:[fixture,"stdio"],
        env:{MCP_STATE:state.to_string_lossy().into_owned(),MCP_NO_TOOLS:"1"},
        timeout:5,exposure:"direct"
    };
    let (client, caps, tools) = Client::connect("fake", &config, None, &state).unwrap();
    assert!(caps.has_key("prompts"));
    assert!(tools.is_empty());
    assert!(client.offered_tools.is_empty());
    assert!(!state.join("tools-list").exists());
}

fn lifecycle_config(state: &Path) -> Value {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/mcp_lifecycle.py"
    );
    object! {
        command:PYTHON,args:[fixture],timeout:5,exposure:"direct",
        env:{MCP_STATE:state.to_string_lossy().into_owned(),MCP_EXIT_AFTER:"first"}
    }
}

fn lifecycle_registry(state: &Path) -> Registry {
    let config = lifecycle_config(state);
    let server = list::Server::registered(&object! {name:"life",config:config.clone()}).unwrap();
    let mut registry = Registry::default();
    registry.codemode = true;
    registry.cwd = state.to_path_buf();
    registry.status_entries.push(ServerStatus {
        order: 0,
        exposure: "direct".into(),
        disabled: false,
        failure: None,
        oauth_url: oauth_url(&server.config),
        server: server.clone(),
    });
    let (client, caps, tools) = Client::connect("life", &config, None, state).unwrap();
    let entries = registry
        .entries(&server, &client.instructions, tools)
        .unwrap();
    let mut definitions = Value::new_array();
    registry.insert(entries, &mut definitions);
    registry.insert_connection(Connection {
        config_order: 0,
        server,
        client,
        resources: caps.has_key("resources"),
    });
    registry.register_resources(&mut definitions);
    registry
}

fn handshake_count(state: &Path) -> usize {
    fs::read_to_string(state.join("inits"))
        .map(|text| text.lines().count())
        .unwrap_or(0)
}

#[test]
fn dropped_connection_reconnects_on_next_call() {
    let state = unique("dropped");
    let _cleanup = Cleanup(state.clone());
    let mut registry = lifecycle_registry(&state);
    let cancel = Cancellation::default();
    let first = registry
        .call("mcp__life__probe", object! {label:"first"}, &cancel, |_| {
            Ok(())
        })
        .unwrap();
    assert_eq!(first["content"][0]["text"], "first");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !registry.connections[0].client.peer_exited() {
        assert!(Instant::now() < deadline, "peer did not exit");
        std::thread::sleep(Duration::from_millis(5));
    }
    let second = registry
        .call(
            "mcp__life__probe",
            object! {label:"second"},
            &cancel,
            |_| Ok(()),
        )
        .unwrap();
    assert_eq!(second["content"][0]["text"], "second");
    assert_eq!(handshake_count(&state), 2);
}

#[test]
fn transient_http_connections_retry_but_permanent_failures_do_not() {
    assert!(
        curl_available(),
        "the MCP HTTP transport requires the curl executable"
    );
    let server = HttpServer::start("transient");
    let config = server.config();
    let (_, _, tools) = Client::connect("fake", &config, None, &server.dir).unwrap();
    assert!(tools.iter().any(|tool| tool["name"] == "probe"));
    assert_eq!(server.count("inits"), 2);

    let server = HttpServer::start("permanent");
    let config = server.config();
    let error = Client::connect("fake", &config, None, &server.dir)
        .err()
        .expect("permanent failure");
    assert!(error.to_string().contains("status 400"), "{error}");
    assert_eq!(server.count("inits"), 1);
}

#[test]
fn resource_reads_retry_after_transient_http_errors_but_tool_calls_do_not() {
    assert!(
        curl_available(),
        "the MCP HTTP transport requires the curl executable"
    );
    let server = HttpServer::start("resource-retry");
    let mut registry = http_registry(&server);
    let cancel = Cancellation::default();
    let resource = registry
        .call(
            "read_mcp_resource",
            object! {server:"docs",uri:"docs://a"},
            &cancel,
            |_| Ok(()),
        )
        .unwrap();
    assert_eq!(resource["structuredContent"]["contents"][0]["text"], "ok");
    assert_eq!(server.count("resource-reads"), 2);
    let error = registry
        .call("mcp__docs__probe", object! {label:"x"}, &cancel, |_| Ok(()))
        .unwrap_err();
    assert!(error.to_string().contains("status 502"), "{error}");
    assert_eq!(server.count("tool-calls"), 1);
}

#[test]
fn oauth_rejection_asks_for_sign_in() {
    check_rejected_auth("fake", None);
}

#[test]
fn provider_auth_asks_for_the_provider_login() {
    check_rejected_auth("radius", Some("radius"));
}

fn check_rejected_auth(name: &str, provider: Option<&str>) {
    isolated_agent(|dir| {
        fs::write(
            dir.join("models.json"),
            r#"{"providers":{"radius":{"apiKey":"dummy"}}}"#,
        )
        .unwrap();
        fs::write(
            dir.join("auth.json"),
            r#"{"radius":{"type":"api_key","key":"tok"}}"#,
        )
        .unwrap();
        let peer = HttpServer::start("oauth");
        let mut config = peer.config();
        if let Some(provider) = provider {
            config["auth"] = object! {provider:provider};
        }
        let mut registry = Registry::default();
        registry.cwd = peer.dir.clone();
        registry.extension_servers = Some(ExtensionServers::default());
        let server = list::Server {
            name: name.into(),
            config,
            scope: "global",
            source: "test".into(),
        };
        assert_eq!(oauth_url(&server.config).is_none(), provider.is_some());
        registry.connect_servers(
            vec![(0, server)],
            &mut Value::new_array(),
            &mut Vec::new(),
            false,
        );
        assert_eq!(
            registry.status().unwrap(),
            format!("{name}: needs sign-in, run /mcp login {name} (direct)")
        );
        let requests = fs::read_to_string(peer.dir.join("requests")).unwrap();
        let init: Vec<_> = requests
            .lines()
            .map(|s| json::parse(s).unwrap())
            .filter(|row| row["method"] == "initialize")
            .collect();
        assert_eq!(init.len(), 1);
        assert_eq!(
            init[0]["authorization"].as_str(),
            provider.map(|_| "Bearer tok")
        );
        let expected = provider.map_or_else(
            || "Run /mcp to sign in.".to_owned(),
            |p| format!("Run /login {p} to sign in."),
        );
        assert_eq!(
            registry.ensure_connection(name).unwrap_err(),
            format!("MCP server \"{name}\" requires sign-in. {expected}")
        );
    });
}

#[test]
fn server_log_messages_are_appended() {
    isolated_agent(|dir| {
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/mcp_extension.py"
        );
        let config = object! {command:PYTHON,args:[fixture,"stdio"],env:{MCP_STATE:dir.to_string_lossy().into_owned()}};
        let (mut client, _, _) = Client::connect("fake", &config, None, dir).unwrap();
        client
            .request(
                "tools/call",
                object! {name:"probe",arguments:{label:"write-log"}},
            )
            .unwrap();
        let text = fs::read_to_string(dir.join("mcp.log")).unwrap();
        let mut lines: Vec<String> = Vec::new();
        for line in text.lines() {
            if let Some((_, message)) = line.split_once(" [fake] ") {
                lines.push(message.to_owned());
            } else {
                let previous = lines.last_mut().expect("continuation follows a log line");
                previous.push('\n');
                previous.push_str(line);
            }
        }
        assert_eq!(lines, ["warning db: slow\n    query", "error {\"code\":7}"]);
    });
}

#[test]
fn oauth_client_secret_is_resolved_lazily() {
    assert!(
        curl_available(),
        "the MCP HTTP transport requires the curl executable"
    );
    let server = HttpServer::start("ok");
    let mut config = server.config();
    config["oauth"] = object! {clientSecret:"!exit 1"};
    let (mut client, _, _) = Client::connect("fake", &config, None, &server.dir).unwrap();
    let result = client
        .request("tools/call", object! {name:"probe", arguments:{label:"ok"}})
        .unwrap();
    assert_eq!(result["content"], array![object! {"type":"text",text:"ok"}]);
    let url = super::super::http::server_url(config["url"].as_str().unwrap()).unwrap();
    let store = super::super::oauth_store::Store::new("fake", &url).unwrap();
    let error = store.resolve_settings(&config["oauth"]).unwrap_err();
    assert_eq!(
        error.to_string(),
        "Failed to resolve MCP server \"fake\" oauth.clientSecret from shell command: exit 1"
    );
}

fn section_for(servers: &[(&str, Option<&str>, Option<&str>, Option<&str>)]) -> Option<String> {
    let mut registry = Registry::default();
    for (name, description, exposure, instructions) in servers {
        let mut config = object! {command:"x"};
        if let Some(description) = description {
            config["description"] = (*description).into();
        }
        if let Some(exposure) = exposure {
            config["exposure"] = (*exposure).into();
        }
        let entry = list::Server::registered(&object! {name:*name,config:config}).unwrap();
        registry.update_server_listing(&entry, *instructions);
    }
    let mut sections = Value::new_object();
    registry.append_servers_section(&mut sections);
    sections["mcp_servers"].as_str().map(|text| {
        text.strip_prefix("<mcp_servers>\n")
            .unwrap()
            .strip_suffix("\n</mcp_servers>")
            .unwrap()
            .to_owned()
    })
}

#[test]
fn servers_section_lists_reachable_servers() {
    let section = section_for(&[
        ("docs", Some("Docs search.\nMore."), None, None),
        ("later", None, Some("deferred"), None),
        ("direct", Some("Declared."), Some("direct"), None),
        ("plain", None, None, Some("From instructions.")),
    ])
    .unwrap();
    assert_eq!(
        section.split('\n').skip(1).collect::<Vec<_>>(),
        [
            "- mcp__docs (codemode): Docs search.",
            "- mcp__later (tool_search)",
            "- mcp__plain (codemode): From instructions."
        ]
    );
    assert!(section_for(&[("direct", Some("Declared."), Some("direct"), None)]).is_none());
}

#[test]
fn servers_section_shortens_descriptions_to_fit() {
    let names: Vec<String> = (0..40).map(|index| format!("server{index}")).collect();
    let descriptions = "x".repeat(400);
    let entries: Vec<_> = names
        .iter()
        .map(|name| (name.as_str(), Some(descriptions.as_str()), None, None))
        .collect();
    let section = section_for(&entries).unwrap();
    assert!(
        section.chars().count() <= 4096,
        "{}",
        section.chars().count()
    );
    assert_eq!(section.split('\n').count(), 41);
    assert!(section.contains("- mcp__server39 (codemode): x"));
}

#[test]
fn servers_section_omits_servers_that_do_not_fit() {
    let names: Vec<String> = (0..200)
        .map(|index| format!("server-with-a-long-name-{index}"))
        .collect();
    let entries: Vec<_> = names
        .iter()
        .map(|name| (name.as_str(), Some("desc"), None, None))
        .collect();
    let section = section_for(&entries).unwrap();
    assert!(
        section.chars().count() <= 4096,
        "{}",
        section.chars().count()
    );
    let lines: Vec<_> = section.split('\n').collect();
    let last = lines.last().unwrap();
    let regex =
        regex_lite::Regex::new(r"^- … (\d+) more servers; find their tools with searchTools\(\)$")
            .unwrap();
    let omitted: usize = regex
        .captures(last)
        .unwrap_or_else(|| panic!("unexpected last line: {last}"))[1]
        .parse()
        .unwrap();
    assert_eq!(lines.len() - 2 + omitted, 200);
}
