//! The builtin llama.cpp router provider, its HTTP client and persisted model catalog.
pub(crate) mod watch;
use crate::{Error, resources};
use json::{JsonValue as Value, object};
use std::{io::Write, path::Path, process::Stdio};

pub(crate) const ID: &str = "llama.cpp";
pub(crate) const DEFAULT_URL: &str = "http://127.0.0.1:8080";

pub(crate) fn handles_command(text: &str) -> bool {
    text == "/llama" || text.starts_with("/llama ")
}
pub(crate) fn command() -> Value {
    object! {name:"llama",description:"Manage llama.cpp router models",source:"extension",sourceInfo:{path:"builtin:llama.cpp",source:"builtin",scope:"temporary",origin:"top-level"}}
}
/// `normalize` for an address a person typed, where the scheme may be left out.
pub(crate) fn typed_url(value: &str) -> Result<String, Error> {
    let value = value.trim();
    // `localhost:8080` would otherwise parse with the scheme `localhost`.
    normalize(&if value.starts_with("http:/") || value.starts_with("https:/") || value.contains("://") { value.to_owned() } else { format!("http://{value}") })
}
pub(crate) fn normalize(value: &str) -> Result<String, Error> {
    let mut url = url::Url::parse(value.trim())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("Server URL must use http or https".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Use the optional API key field for server credentials".into());
    }
    url.set_fragment(None);
    url.set_query(None);
    let base = url.as_str().trim_end_matches('/');
    Ok(base.strip_suffix("/v1").unwrap_or(base).to_owned())
}

#[derive(Clone)]
pub(crate) struct Client {
    pub(crate) url: String,
    key: Option<String>,
    cancel: Option<crate::provider::Cancellation>,
}
impl Client {
    pub(crate) fn new(url: &str, key: Option<String>) -> Result<Self, Error> {
        Ok(Self {
            url: normalize(url)?,
            key,
            cancel: None,
        })
    }
    pub(crate) fn configured(record: &Value) -> Result<Option<Self>, Error> {
        let url = record["env"]["LLAMA_BASE_URL"]
            .as_str()
            .filter(|v| !v.trim().is_empty())
            .map(str::to_owned)
            .or_else(|| {
                std::env::var("LLAMA_BASE_URL")
                    .ok()
                    .filter(|v| !v.trim().is_empty())
            });
        let Some(url) = url else { return Ok(None) };
        let key = record["key"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| std::env::var("LLAMA_API_KEY").ok())
            .filter(|v| !v.is_empty());
        Ok(Some(Self::new(&url, key)?))
    }
    /// `configured`, for callers that send the key: an `auth.json` record holds
    /// a key template, such as `$NAME`, not the key itself.
    pub(crate) fn with_stored_key(record: &Value) -> Result<Option<Self>, Error> {
        let mut record = record.clone();
        if let Some(spec) = record["key"].as_str().filter(|s| !s.is_empty()) {
            record["key"] =
                crate::connection::resolve_value(spec, &record["env"], true)?.into();
        }
        Self::configured(&record)
    }
    pub(crate) fn inference_key(&self) -> &str {
        self.key.as_deref().unwrap_or("local")
    }
    pub(crate) fn request(&self, path: &str, body: Option<&Value>) -> Result<Value, Error> {
        if self.cancel.as_ref().is_some_and(|c| c.aborted()) {
            return Err("Request was aborted".into());
        }
        let mut cmd = crate::process_env::command("curl");
        cmd.args([
            "--disable",
            "--silent",
            "--show-error",
            "--globoff",
            "--max-time",
            "15",
            "--config",
            "-",
            "--write-out",
            "\n%{http_code}",
            "--url",
        ])
        .arg(format!("{}{path}", self.url));
        let mut config = String::from("header = \"Accept: application/json\"\n");
        if let Some(key) = &self.key {
            if key.chars().any(char::is_control) {
                return Err("Invalid llama.cpp API key".into());
            }
            config.push_str(&format!(
                "header = {}\n",
                crate::provider::config_value(&format!("Authorization: Bearer {key}"))
            ));
        }
        if let Some(body) = body {
            config.push_str(&format!(
                "header = \"Content-Type: application/json\"\ndata-binary = {}\n",
                crate::provider::config_value(&body.dump())
            ));
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let sent = child
            .stdin
            .take()
            .ok_or("Missing HTTP input")?
            .write_all(config.as_bytes());
        let output = crate::catalog::refresh_output(child, self.cancel.as_ref())?;
        if !output.status.success() {
            return Err("Could not connect to the server.".into());
        }
        sent?;
        let response = String::from_utf8(output.stdout)?;
        let (payload, status) = response
            .rsplit_once('\n')
            .ok_or("Missing llama.cpp HTTP status")?;
        let status = status.trim().parse::<u16>()?;
        if !(200..300).contains(&status) {
            let parsed = json::parse(payload).unwrap_or(Value::Null);
            return Err(parsed["error"]["message"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("llama.cpp returned HTTP {status}"))
                .into());
        }
        if payload.trim().is_empty() {
            Ok(Value::Null)
        } else {
            Ok(json::parse(payload)?)
        }
    }
    pub(crate) fn list(&self, reload: bool) -> Result<Vec<Value>, Error> {
        let result = self.request(
            if reload {
                "/models?reload=1"
            } else {
                "/models"
            },
            None,
        )?;
        if !result["data"].is_array() {
            return Err("llama.cpp returned an invalid model catalog".into());
        }
        if !result["data"]
            .members()
            .all(|m| m["id"].is_string() && m["status"]["value"].is_string())
        {
            return Err("Server is not running in llama.cpp router mode".into());
        }
        Ok(result["data"].members().cloned().collect())
    }
    pub(crate) fn refresh(&self, dir: &Path, catalog: &[Value]) -> Result<(), Error> {
        self.refresh_at(dir, catalog, crate::session::millis())
    }
    fn refresh_at(&self, dir: &Path, catalog: &[Value], started: u64) -> Result<(), Error> {
        let previous = resources::config(dir, "models-store.json")?;
        let old: &Value = &previous[ID]["models"];
        let mut models = Vec::new();
        let preset = |m: &Value| m["source"] == "preset" && m["status"]["value"] == "unloaded";
        let autoload = catalog.iter().any(preset)
            && self
                .request("/props", None)
                .is_ok_and(|r| r["models_autoload"] == true);
        for m in catalog {
            let status = m["status"]["value"].as_str();
            if !(matches!(status, Some("loaded" | "sleeping"))
                || autoload && preset(m) && m["status"]["failed"] != true)
            {
                continue;
            }
            let id = m["id"].as_str().unwrap_or_default();
            let cached = old
                .members()
                .find(|model| model["id"] == id)
                .and_then(|v| v["contextWindow"].as_u64());
            let args = m["status"]["args"]
                .members()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>();
            let window = m["meta"]["n_ctx"]
                .as_u64()
                .filter(|&n| n > 0)
                .or_else(|| {
                    args.windows(2).find_map(|pair| {
                        matches!(pair[0], "--ctx-size" | "-c" | "-ctx")
                            .then(|| pair[1].parse::<u64>().ok().filter(|&n| n > 0))
                            .flatten()
                    })
                })
                .or(cached)
                .or_else(|| m["meta"]["n_ctx_train"].as_u64().filter(|&n| n > 0))
                .unwrap_or(128000);
            let reasoning = if status == Some("loaded") {
                let p = url::form_urlencoded::Serializer::new(String::new())
                    .append_pair("model", id)
                    .append_pair("autoload", "false")
                    .finish();
                self.request(&format!("/props?{p}"), None)?["chat_template"]
                    .as_str()
                    .is_some_and(|s| s.contains("enable_thinking"))
            } else {
                false
            };
            let classifier = object! {"type":"classifier",id:id,name:id,api:"llama-cpp-classify",provider:ID,baseUrl:self.url.as_str(),input:["text"],cost:{input:0,output:0,cacheRead:0,cacheWrite:0},contextWindow:window};
            let mut chat = classifier.clone();
            chat["type"] = "chat".into();
            chat["api"] = "openai-completions".into();
            chat["baseUrl"] = format!("{}/v1", self.url).into();
            chat["maxTokens"] = window.into();
            chat["reasoning"] = reasoning.into();
            chat["compat"] = object! {supportsStore:false,supportsDeveloperRole:false,supportsReasoningEffort:false,supportsUsageInStreaming:true,supportsStrictMode:false,maxTokensField:"max_tokens"};
            if reasoning {
                chat["thinkingLevelMap"] =
                    object! {off:"off",minimal:null,low:null,medium:"medium",high:null,xhigh:null};
                chat["compat"]["thinkingFormat"] = "qwen-chat-template".into();
            }
            if m["architecture"]["input_modalities"]
                .members()
                .any(|v| v == "image")
            {
                chat["input"].push("image")?;
            }
            models.push(chat);
            models.push(classifier);
        }
        resources::update_json(dir, "models-store.json", |v| {
            if !self.cancel.as_ref().is_some_and(|c| c.aborted())
                && v[ID]["checkedAt"].as_u64().unwrap_or(0) <= started
            {
                v[ID] = object! {models:models,checkedAt:started};
            }
            Ok(())
        })?;
        Ok(())
    }
}
pub(crate) fn restore(dir: &Path, store: &Value, config: &mut Value) -> Result<(), Error> {
    let record = resources::auth_config(dir)?;
    let client = Client::configured(&record[ID]).ok().flatten();
    let provider = &mut config["providers"][ID];
    let mut cached = store[ID]["models"]
        .members()
        .filter(|m| {
            m["provider"] == ID
                && m["id"].is_string()
                && matches!(
                    (m["type"].as_str().unwrap_or("chat"), m["api"].as_str()),
                    ("chat", Some("openai-completions"))
                        | ("classifier", Some("llama-cpp-classify"))
                )
        })
        .filter(|m| {
            !provider["models"].members().any(|v| {
                v["id"] == m["id"]
                    && v["type"].as_str().unwrap_or("chat") == m["type"].as_str().unwrap_or("chat")
            })
        })
        .cloned()
        .collect::<Vec<_>>();
    if let Some(client) = client {
        for entry in &mut cached {
            entry["baseUrl"] = if entry["type"] == "classifier" {
                client.url.clone().into()
            } else {
                format!("{}/v1", client.url).into()
            }
        }
        if !provider["baseUrl"].is_string() {
            provider["baseUrl"] = format!("{}/v1", client.url).into();
        }
    } else if !provider["baseUrl"].is_string() {
        provider["baseUrl"] = format!("{DEFAULT_URL}/v1").into();
    }
    cached.extend(provider["models"].members().cloned());
    provider["models"] = cached.into();
    if !provider["name"].is_string() {
        provider["name"] = ID.into()
    }
    provider["llamaRouter"] = true.into();
    Ok(())
}
pub(crate) fn refresh_scoped(
    registry: &crate::catalog::ProviderRegistrations,
    cancel: &crate::provider::Cancellation,
) -> Result<(), Error> {
    if cancel.aborted() || !registry.llama || !registry.matches(ID, &Value::Null) {
        return Ok(());
    }
    let dir = resources::agent_dir()?;
    let auth = resources::auth_config(&dir)?;
    if let Some(mut client) = Client::with_stored_key(&auth[ID])? {
        client.cancel = Some(cancel.clone());
        let started = crate::session::millis();
        client.refresh_at(&dir, &client.list(false)?, started)?;
    }
    Ok(())
}

pub(crate) fn refresh_stored(
    registry: &crate::catalog::ProviderRegistrations,
) -> Result<(), Error> {
    if !registry.llama || !registry.matches(ID, &Value::Null) {
        return Ok(());
    }
    let dir = resources::agent_dir()?;
    let auth = resources::auth_config(&dir)?;
    let record = &auth[ID];
    if record["type"] != "api_key"
        || record["env"]["LLAMA_BASE_URL"]
            .as_str()
            .is_none_or(|v| v.trim().is_empty())
    {
        return Ok(());
    }
    if let Some(client) = Client::with_stored_key(record)? {
        client.refresh(&dir, &client.list(false)?)?
    }
    Ok(())
}

#[cfg(test)]
mod key_tests {
    use super::*;

    #[test]
    fn a_stored_key_template_is_resolved_before_it_is_sent() {
        let record = object! {type:"api_key", key:"$LLAMA_TOKEN", env:{LLAMA_BASE_URL:"http://127.0.0.1:8080", LLAMA_TOKEN:"abc"}};
        let client = Client::with_stored_key(&record).unwrap().unwrap();
        assert_eq!(client.inference_key(), "abc");
    }
}

#[cfg(test)]
mod address_tests {
    #[test]
    fn a_typed_host_and_port_is_an_http_address() {
        for typed in ["localhost:8080", "127.0.0.1:8080", " http://127.0.0.1:8080/v1 ", "http:/127.0.0.1:8080"] {
            assert!(super::typed_url(typed).unwrap().ends_with(":8080"), "{typed}");
        }
        assert!(super::typed_url("ftp://host").is_err());
    }
}
