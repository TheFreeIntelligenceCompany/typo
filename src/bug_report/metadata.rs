//! Diagnostic metadata for bug reports. Only explicit fields enter the bundle.
use crate::{Error, agent::Agent, catalog, resources, session};
use json::{JsonValue as Value, object};
use regex_lite::Regex;
use std::{env, path::Path, sync::LazyLock};
use url::Url;

const REDACTED: &str = "<redacted>";
fn sensitive(key: &str) -> bool {
    static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:^|[-_])(api[-_]?key|secret|token|password|passwd|credential|authorization|cookie)(?:$|[-_])").unwrap()
    });
    let mut normalized = String::with_capacity(key.len());
    let mut previous_lower = false;
    for c in key.chars() {
        if previous_lower && c.is_ascii_uppercase() {
            normalized.push('_');
        }
        normalized.push(c);
        previous_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
    }
    PATTERN.is_match(&normalized)
}

fn redact_url(raw: &str) -> String {
    // Package sources may wrap a URL in another scheme, e.g. git:https://...
    if let Some((scheme, inner)) = raw.split_once(':')
        && let Some((nested, _)) = inner.split_once("://")
        && !nested.is_empty()
        && !scheme.is_empty()
        && scheme
            .bytes()
            .chain(nested.bytes())
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-'))
    {
        return format!("{scheme}:{}", redact_url(inner));
    }
    let Ok(mut url) = Url::parse(raw) else {
        return raw.into();
    };
    let userinfo = !url.username().is_empty() || url.password().is_some();
    let mut changed = false;
    let mut params = Vec::new();
    for (key, value) in url.query_pairs() {
        if sensitive(&key) {
            changed = true;
            if !params.iter().any(|(existing, _)| existing == &key) {
                params.push((key.into_owned(), REDACTED.into()));
            }
        } else {
            params.push((key.into_owned(), value.into_owned()));
        }
    }
    if !changed && !userinfo {
        return raw.into();
    }
    if userinfo {
        let _ = url.set_username("");
        let _ = url.set_password(None);
    }
    if changed {
        url.query_pairs_mut().clear().extend_pairs(params);
    }
    url.to_string()
}

fn redact(v: &Value) -> Value {
    if let Some(text) = v.as_str() {
        return redact_url(text).into();
    }
    if v.is_array() {
        return v.members().map(redact).collect::<Vec<_>>().into();
    }
    if v.is_object() {
        let mut out = Value::new_object();
        for (k, v) in v.entries() {
            out[k] = if !v.is_null() && sensitive(k) {
                REDACTED.into()
            } else {
                redact(v)
            };
        }
        return out;
    }
    v.clone()
}

fn settings(mut v: Value) -> Value {
    v.remove("trackingId");
    v.remove("deviceId");
    redact(&v)
}

fn environment() -> Value {
    let var = |k: &str| env::var(k).ok().filter(|v| !v.is_empty());
    let uname = |opt: &str| {
        std::process::Command::new("/usr/bin/uname")
            .arg(opt)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_owned())
    };
    let mut names: Vec<_> = env::vars_os()
        .filter_map(|(k, _)| k.into_string().ok().filter(|k| k.starts_with("PI_")))
        .collect();
    names.sort();
    let platform = match env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        v => v,
    };
    let arch = match env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        "x86" => "ia32",
        v => v,
    };
    object! {version:env!("CARGO_PKG_VERSION"), userAgent:concat!("typo/", env!("CARGO_PKG_VERSION")),runtime:"rust",platform:platform,arch:arch,osRelease:uname("-r"),osVersion:uname("-v"),shell:var("SHELL").and_then(|s|s.rsplit(['/', '\\']).next().filter(|s|!s.is_empty()).map(str::to_owned)),terminal:{
        term:var("TERM"),program:var("TERM_PROGRAM"),programVersion:var("TERM_PROGRAM_VERSION"),colorterm:var("COLORTERM"),tmux:var("TMUX").is_some(),ssh:["SSH_CONNECTION","SSH_CLIENT","SSH_TTY"].iter().any(|s|var(s).is_some()),ci:var("CI").is_some()
    },piEnvironmentVariables:names}
}

fn header_names(v: &Value) -> Vec<&str> {
    let mut names: Vec<_> = v.entries().map(|(name, _)| name).collect();
    names.sort();
    names
}

fn diagnostics(session_id: &Value, entries: &[Value], crashes: &Value) -> Value {
    let mut assistant = Vec::new();
    let mut count = 0;
    for e in entries {
        let m = &e["message"];
        if e["type"] != "message" || m["role"] != "assistant" {
            continue;
        }
        count += 1;
        if m["diagnostics"].is_empty()
            && !matches!(m["stopReason"].as_str(), Some("error" | "aborted"))
            && m["errorMessage"].as_str().is_none_or(str::is_empty)
        {
            continue;
        }
        let mut row = object! {entryId:e["id"].clone(),timestamp:e["timestamp"].clone(),diagnostics: if m["diagnostics"].is_array(){m["diagnostics"].clone()}else{Value::new_array()}};
        for key in [
            "provider",
            "model",
            "api",
            "stopReason",
            "rawStopReason",
            "errorMessage",
        ] {
            if m.has_key(key) {
                row[key] = m[key].clone();
            }
        }
        assistant.push(row);
    }
    let crashes: Vec<_> = crashes
        .members()
        .filter(|r| r["timestamp"].is_string() && r["message"].is_string())
        .map(|r| {
            let mut r = r.clone();
            r.remove("notified");
            r
        })
        .collect();
    object! {schemaVersion:1,sessionId:session_id.clone(),entryCount:entries.len(),assistantMessageCount:count,assistant:assistant,crashes:crashes}
}

pub(super) fn collect(
    agent: &Agent,
    id: &str,
    hint: Option<&str>,
    include_session: bool,
    include_summary: bool,
) -> Result<(Value, Value), Error> {
    let session = agent.session.as_ref().ok_or("Missing session")?;
    let dir = resources::agent_dir()?;
    let cwd = env::current_dir()?;
    let mut info = object! {id:session.header["id"].clone(),included:include_session,summaryIncluded:include_summary,messageCount:agent.message_count()};
    if include_session {
        info["cwd"] = cwd.to_string_lossy().as_ref().into();
    }
    let mut model = Value::Null;
    let mut provider = Value::Null;
    if let Some(conn) = &agent.connection {
        let descriptor = &conn.descriptor;
        model = object! {provider:conn.provider.as_str(),id:conn.model.as_str(),name:descriptor["name"].as_str().unwrap_or(&conn.model),headerNames:conn.configured_header_names()};
        for key in [
            "api",
            "baseUrl",
            "reasoning",
            "input",
            "contextWindow",
            "maxTokens",
            "samplingParams",
            "compat",
            "thinkingLevelMap",
        ] {
            model[key] = redact(&descriptor[key]);
        }
        let (config, registered) = agent
            .prompt_resources
            .providers
            .describe_provider(&dir, &conn.provider)?;
        let cfg = &config;
        let auth = resources::usable_auth_config(&dir)?;
        let record = &auth[conn.provider.as_str()];
        let mut auth_types = Vec::new();
        if conn.provider != "openai-codex"
            && (catalog::env_name(&conn.provider).is_some()
                || cfg["apiKey"].is_string()
                || !cfg["oauth"].is_object())
        {
            auth_types.push("api_key");
        }
        if crate::extensions::oauth::supported(&conn.provider, cfg) {
            auth_types.push("oauth");
        }
        let configured = catalog::has_credentials(&conn.provider, cfg, record, true);
        let status = if conn.runtime_key_supplied() {
            object! {configured:true,source:"runtime"}
        } else if record.is_object() {
            object! {configured:true,source:"stored"}
        } else if cfg["apiKey"].is_string() && configured {
            object! {configured:true,source:"config"}
        } else if configured {
            object! {configured:true,source:"environment",label:catalog::env_name(&conn.provider)}
        } else {
            object! {configured:false}
        };
        provider = object! {id:conn.provider.as_str(),name:cfg["name"].as_str().unwrap_or_else(||crate::provider_names::display_name(&conn.provider)),baseUrl:redact(&cfg["baseUrl"]),headerNames:header_names(&cfg["headers"]),authTypes:auth_types,authStatus:status,usingOAuth:conn.native_or_extension_oauth_active(),registeredByExtension:registered};
    }
    let registration = agent.extension_commands().report_extensions()?;
    let extensions:Vec<_>=registration["extensions"].members().map(|e|object!{path:e["path"].clone(),source:redact(&e["source"]),scope:e["scope"].clone(),origin:e["origin"].clone(),hidden:e["hidden"]==true}).collect();
    let project = if agent.prompt_resources.trusted {
        resources::config(&cwd.join(".pi"), "settings.json")?
    } else {
        Value::new_object()
    };
    let meta = object! {schemaVersion:1,id:id,createdAt:session::timestamp(session::millis()),hint:hint.map(str::trim).filter(|s|!s.is_empty()),environment:environment(),session:info,model:model,provider:provider,thinkingLevel:agent.thinking(),extensions:extensions,extensionErrors:registration["errors"].clone(),settings:{global:settings(resources::config(&dir,"settings.json")?),project:settings(project)}};
    Ok((
        meta,
        diagnostics(
            &session.header["id"],
            &session.transcript,
            &read_crashes(&dir),
        ),
    ))
}

fn read_crashes(dir: &Path) -> Value {
    std::fs::read_to_string(dir.join("crashes.json"))
        .ok()
        .and_then(|s| json::parse(&s).ok())
        .unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strips_userinfo_and_secret_query_parameters_including_package_urls() {
        assert_eq!(
            redact_url("https://user:pwd@proxy.example:8080/"),
            "https://proxy.example:8080/"
        );
        assert_eq!(
            redact_url("git:https://pat@github.com/org/repo"),
            "git:https://github.com/org/repo"
        );
        assert_eq!(
            redact_url("https://api.example/v1?api-key=abc&model=x&api-key=duplicate#path"),
            "https://api.example/v1?api-key=%3Credacted%3E&model=x#path"
        );
        assert_eq!(
            redact_url("https://example.invalid/path?q=a%20b"),
            "https://example.invalid/path?q=a%20b"
        );
    }
    #[test]
    fn redacts_recursive_settings_and_preserves_counts() {
        let input = object! {apiKey:"fixture",headers:{Authorization:"Bearer fixture","X-Trace":"1"},deviceId:"unique device",trackingId:"unique tracking",compaction:{reserveTokens:16384,keepRecentTokens:20000},extension:[{session_cookie:"fixture",dbPassword:"fixture",token:Value::Null}],baseUrl:"https://me:fixture@example.com/"};
        assert_eq!(
            settings(input),
            object! {apiKey:REDACTED,headers:{Authorization:REDACTED,"X-Trace":"1"},compaction:{reserveTokens:16384,keepRecentTokens:20000},extension:[{session_cookie:REDACTED,dbPassword:REDACTED,token:Value::Null}],baseUrl:"https://example.com/"}
        );
    }
    #[test]
    fn diagnostics_keep_errors_and_crashes_without_turn_content() {
        let entries = [
            object! {"type":"message",message:{role:"user",content:"private prompt"}},
            object! {"type":"message",id:"ok",message:{role:"assistant",stopReason:"stop",content:"private answer"}},
            object! {"type":"message",id:"aborted",timestamp:"now",message:{role:"assistant",stopReason:"aborted",rawStopReason:"cancelled",content:"private partial"}},
            object! {"type":"message",id:"details",message:{role:"assistant",provider:"p",model:"m",errorMessage:"failed",diagnostics:[{"stage":"connect"}]}},
            object! {"type":"label","label":"private label"},
        ];
        let out = diagnostics(
            &Value::from("session"),
            &entries,
            &json::array![{"timestamp":"now","message":"boom","notified":true},{"unrelated":"ignored"}],
        );
        assert_eq!(out["entryCount"], 5);
        assert_eq!(out["assistantMessageCount"], 3);
        assert_eq!(out["assistant"].len(), 2);
        assert_eq!(out["assistant"][0]["rawStopReason"], "cancelled");
        assert_eq!(out["assistant"][1]["diagnostics"][0]["stage"], "connect");
        assert_eq!(
            out["crashes"],
            json::array![{"timestamp":"now","message":"boom"}]
        );
        assert!(!out.dump().contains("private"));
    }
}
