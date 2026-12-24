//! What an Ollama server really loaded. Ollama cuts a prompt that does not fit its
//! context without saying so, and the model then answers without Typo's instructions.
//! `GET /api/ps` lists the loaded models with their `context_length`.

use json::JsonValue as Value;
use std::{collections::HashSet, sync::Mutex, time::Duration};

/// Below this the instructions, tools and a first exchange do not fit.
pub(crate) const ENOUGH: u64 = 16_000;

/// Servers that answered and are not Ollama: not asked again.
static OTHERS: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Where to ask, for a server on this computer or network. Others are never asked.
fn ps_url(provider: &str, base: &str) -> Option<String> {
    let url = url::Url::parse(base).ok()?;
    let host = url.host_str()?.trim_matches(['[', ']']);
    let near = provider == "ollama"
        || !host.contains(['.', ':'])
        || crate::interactive::is_local_host(host)
        // Tailscale and other carrier-grade NAT addresses.
        || host.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.octets()[0] == 100 && ip.octets()[1] & 0xc0 == 64);
    let root = base.trim_end_matches('/');
    near.then(|| format!("{}/api/ps", root.strip_suffix("/v1").unwrap_or(root)))
}

fn loaded_window(ps: &Value, model: &str) -> Option<u64> {
    let latest = format!("{model}:latest");
    ps["models"]
        .members()
        .find(|entry| [&entry["name"], &entry["model"]].iter().any(|name| **name == model || **name == latest.as_str()))?
        ["context_length"]
        .as_u64()
        .filter(|size| *size > 0)
}

/// The context `model` is loaded with, when its server is Ollama and has it loaded.
/// Nothing is sent but the request for the list, and a failure is only "unknown".
pub(crate) fn context_size(provider: &str, base: &str, model: &str) -> Option<u64> {
    let url = ps_url(provider, base)?;
    if OTHERS.lock().unwrap().get_or_insert_default().contains(&url) {
        return None;
    }
    let (send, answer) = std::sync::mpsc::channel();
    let asked = url.clone();
    std::thread::spawn(move || {
        let _ = send.send(crate::catalog::fetch_endpoint(&asked, &[], &Default::default()).ok());
    });
    // A server that takes this long to list nothing is not asked again: it must not slow each turn.
    let Ok(answered) = answer.recv_timeout(Duration::from_secs(2)) else {
        OTHERS.lock().unwrap().get_or_insert_default().insert(url);
        return None;
    };
    let (status, body) = answered?;
    let ps = json::parse(&body).unwrap_or(Value::Null);
    if status != 200 || !ps["models"].is_array() {
        OTHERS.lock().unwrap().get_or_insert_default().insert(url);
        return None;
    }
    loaded_window(&ps, model)
}

/// Whether the user wrote a context size for this model in models.json.
pub(crate) fn user_sized(config: &Value, provider: &str, model: &str) -> bool {
    let provider = &config["providers"][provider];
    !provider["modelOverrides"][model]["contextWindow"].is_null()
        || provider["models"].members().any(|entry| entry["id"] == model && !entry["contextWindow"].is_null())
}

pub(crate) fn too_small(model: &str, size: u64) -> String {
    format!(
        "Ollama loaded {model} with a context of only {size} tokens. Typo needs more: Ollama cuts off the start of a request that does not fit, so the model can miss its instructions and make up answers. Quit Ollama, start it with OLLAMA_CONTEXT_LENGTH=64000 ollama serve (or raise Context length in the Ollama app's settings), then ask again."
    )
}

#[cfg(test)]
mod tests {
    use json::object;

    #[test]
    fn only_near_servers_are_asked_and_the_address_loses_v1() {
        assert_eq!(super::ps_url("local-11555", "http://localhost:11555/v1").as_deref(), Some("http://localhost:11555/api/ps"));
        assert_eq!(super::ps_url("x", "http://192.168.1.5:8000/v1/").as_deref(), Some("http://192.168.1.5:8000/api/ps"));
        assert!(super::ps_url("x", "http://studio:11434/v1").is_some());
        assert!(super::ps_url("openrouter", "https://openrouter.ai/api/v1").is_none());
        assert!(super::ps_url("openai", "https://api.openai.com/v1").is_none());
    }

    #[test]
    fn the_loaded_context_of_the_model_in_use_is_read() {
        let ps = object! {models:[{name:"qwen:latest",model:"qwen:latest",context_length:32768},{name:"llama3.2:3b",model:"llama3.2:3b",context_length:4096}]};
        assert_eq!(super::loaded_window(&ps, "llama3.2:3b"), Some(4096));
        assert_eq!(super::loaded_window(&ps, "qwen"), Some(32768));
        assert_eq!(super::loaded_window(&ps, "other"), None);
    }

    #[test]
    fn a_context_size_from_settings_is_seen() {
        let config = object! {providers:{p:{models:[{id:"a",contextWindow:8000},{id:"b"}],modelOverrides:{c:{contextWindow:1}}}}};
        assert!(super::user_sized(&config, "p", "a") && super::user_sized(&config, "p", "c"));
        assert!(!super::user_sized(&config, "p", "b") && !super::user_sized(&config, "q", "a"));
    }
}
