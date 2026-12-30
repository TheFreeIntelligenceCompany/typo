//! MCP OAuth state names and legacy migration follow Pi 1.0's credential store.
use crate::{Error, resources};
use json::JsonValue as Value;
use sha2::{Digest, Sha256};
use std::{fs, io, path::PathBuf};

const FILE: &str = "mcp-auth.json";

fn has_state(value: &Value) -> bool {
    !value.is_null()
        && value.as_bool() != Some(false)
        && value.as_str() != Some("")
        && value.as_f64() != Some(0.0)
}

#[derive(Clone)]
pub(super) struct Store {
    name: String,
    dir: PathBuf,
    key: String,
    legacy: String,
}
impl Store {
    pub fn new(name: &str, url: &url::Url) -> Result<Self, Error> {
        Ok(Self {
            name: name.to_owned(),
            dir: resources::agent_dir()?,
            key: format!("mcp__{}|{url}", name.replace('-', "_")),
            legacy: url.to_string(),
        })
    }
    /// Resolve command and environment references only when OAuth settings are requested.
    pub(super) fn resolve_settings(&self, settings: &Value) -> Result<Value, Error> {
        let mut resolved = settings.clone();
        if let Some(spec) = settings["clientSecret"].as_str() {
            resolved["clientSecret"] = crate::connection::resolve_described(
                spec,
                &Value::Null,
                false,
                &format!("MCP server \"{}\" oauth.clientSecret", self.name),
            )?
            .into();
        }
        Ok(resolved)
    }

    fn states(&self) -> Result<Value, Error> {
        let path = self.dir.join(FILE);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Value::new_object()),
            Err(e) => return Err(e.into()),
        };
        if text.trim().is_empty() {
            return Ok(Value::new_object());
        }
        let doc = json::parse(text.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(if doc.is_object() {
            doc
        } else {
            Value::new_object()
        })
    }

    pub fn token_fingerprint(&self) -> Result<Option<[u8; 32]>, Error> {
        let doc = self.states()?;
        let state = if doc[&self.key].is_null() {
            &doc[&self.legacy]
        } else {
            &doc[&self.key]
        };
        let tokens = &state["tokens"];
        Ok((!tokens.is_null()).then(|| Sha256::digest(tokens.dump().as_bytes()).into()))
    }
    pub(super) fn load(&self) -> Result<Value, Error> {
        let mut doc = self.states()?;
        if !has_state(&doc[&self.key]) && has_state(&doc[&self.legacy]) {
            doc = resources::update_json_if(
                &self.dir,
                FILE,
                || self.states(),
                |doc| {
                    if has_state(&doc[&self.key]) || !has_state(&doc[&self.legacy]) {
                        return Ok(false);
                    }
                    doc[&self.key] = doc.remove(&self.legacy);
                    Ok(true)
                },
            )?;
        }
        Ok(doc.remove(&self.key))
    }

    pub fn token(&self) -> Result<Option<String>, Error> {
        Ok(Self::access_token(&self.load()?))
    }

    fn access_token(state: &Value) -> Option<String> {
        state["tokens"]["access_token"]
            .as_str()
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    }

    pub fn request_token(&self, settings: &Value) -> Result<Option<String>, Error> {
        let state = self.load()?;
        let token = Self::access_token(&state);
        if let Some(expires) = state["tokensExpireAt"].as_f64()
            && state["tokens"]["refresh_token"].is_string()
            && expires
                <= std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_secs_f64()
                    * 1000.
                    + 30_000.
        {
            // If proactive renewal fails, the resource server can still accept the old token.
            if let Ok(Some(new)) = self.refresh(token.as_deref(), settings, None) {
                return Ok(Some(new));
            }
            return self.token();
        }
        Ok(token)
    }
    pub fn refresh(
        &self,
        stale: Option<&str>,
        settings: &Value,
        hint: Option<&url::Url>,
    ) -> Result<Option<String>, Error> {
        let current = self.token()?;
        if current.as_deref() != stale {
            return Ok(current);
        }
        let initial = self.states()?;
        if initial[&self.key]["tokens"]["refresh_token"]
            .as_str()
            .is_none()
        {
            return Ok(None);
        }
        // Serialize exchanges for this account. A rotated grant can only be used once.
        let hash = format!("{:x}", Sha256::digest(self.key.as_bytes()));
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.dir.join(format!("mcp-refresh-{}.lock", &hash[..16])))?;
        lock.lock()?;
        let doc = self.states()?;
        let state = &doc[&self.key];
        let current = state["tokens"]["access_token"].as_str();
        if stale != current {
            return Ok(current.map(str::to_owned));
        }
        let settings = self.resolve_settings(settings)?;
        let _renewal = crate::oauth_http::Renewal::begin(&self.dir);
        let Some(exchange) = super::oauth_refresh::exchange(&self.legacy, state, &settings, hint)?
        else {
            return Ok(None);
        };
        let save = || resources::update_json_if(
            &self.dir,
            FILE,
            || self.states(),
            |doc| {
                // A concurrent sign-in or logout wins over this response.
                if doc[&self.key] != *state {
                    return Ok(false);
                }
                let entry = &mut doc[&self.key];
                entry.remove("tokensExpireAt");
                use super::oauth_refresh::Exchange;
                match &exchange {
                    Exchange::InvalidGrant => {
                        entry.remove("tokens");
                    }
                    Exchange::InvalidClient => {
                        for name in [
                            "tokens",
                            "clientInformation",
                            "discovery",
                            "codeVerifier",
                            "oauthState",
                        ] {
                            entry.remove(name);
                        }
                    }
                    Exchange::Renewed { tokens, discovery } => {
                        if let Some(seconds) = tokens["expires_in"].as_f64() {
                            let now = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)?
                                .as_secs_f64();
                            entry["tokensExpireAt"] = ((now + seconds) * 1000.).floor().into();
                        }
                        if let Some(discovery) = discovery {
                            entry["discovery"] = discovery.clone();
                        }
                        entry["tokens"] = tokens.clone();
                    }
                }
                Ok(true)
            },
        );
        // The old token may be used up: a writer that is in the way must not cost the new one.
        let mut doc = save();
        for _ in 0..25 {
            if doc.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
            doc = save();
        }
        let doc = doc?;
        Ok(doc[&self.key]["tokens"]["access_token"]
            .as_str()
            .map(str::to_owned))
    }
    pub(super) fn save_login(&self, original: &Value, mut next: Value) -> Result<(), Error> {
        if let Some(seconds) = next["tokens"]["expires_in"].as_f64() {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs_f64();
            next["tokensExpireAt"] = ((now + seconds) * 1000.).floor().into();
        }
        resources::update_json_if(
            &self.dir,
            FILE,
            || self.states(),
            |doc| {
                if &doc[&self.key] != original {
                    return Err("OAuth credentials changed during sign-in. Run login again.".into());
                }
                doc[&self.key] = next;
                Ok(true)
            },
        )?;
        Ok(())
    }
    pub fn remove(&self) -> Result<bool, Error> {
        let states = self.states()?;
        if !states.has_key(&self.key) && !states.has_key(&self.legacy) {
            return Ok(false);
        }
        let mut found = false;
        resources::update_json_if(
            &self.dir,
            FILE,
            || self.states(),
            |doc| {
                let key = if doc.has_key(&self.key) {
                    &self.key
                } else {
                    &self.legacy
                };
                found = doc.has_key(key);
                if found {
                    doc.remove(key);
                }
                Ok(found)
            },
        )?;
        Ok(found)
    }
}

pub(super) fn validate_settings(cfg: &json::JsonValue) -> Result<(), String> {
    if !cfg.is_object() {
        return Err("oauth must be an object".into());
    }
    for key in ["clientId", "clientSecret", "scope"] {
        if cfg.has_key(key) && !cfg[key].is_string() {
            return Err(format!("oauth.{key} must be a string"));
        }
    }
    if cfg.has_key("clientName")
        && cfg["clientName"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty())
    {
        return Err("oauth.clientName must be a non-empty string".into());
    }
    let port = cfg["callbackPort"].as_u16().filter(|&p| p > 0);
    if cfg.has_key("callbackPort") && port.is_none() {
        return Err("oauth.callbackPort must be a port number".into());
    }
    if cfg.has_key("callbackUrl") {
        let uri=cfg["callbackUrl"].as_str().and_then(|s|url::Url::parse(s).ok())
            .filter(|u|u.scheme()=="http" && super::http::is_loopback(u) && u.query().is_none() && u.fragment().is_none())
            .ok_or("oauth.callbackUrl must be an http URI on localhost, 127.0.0.1, or [::1] without query or fragment")?;
        if let (Some(url_port), Some(port)) = (uri.port(), port)
            && url_port != port
        {
            return Err("oauth.callbackUrl and oauth.callbackPort name different ports".into());
        }
    }
    if cfg.has_key("authServerMetadataUrl")
        && !cfg["authServerMetadataUrl"]
            .as_str()
            .and_then(|s| super::http::server_url(s).ok())
            .is_some_and(|u| super::http::secure_endpoint(&u))
    {
        return Err("oauth.authServerMetadataUrl must be an https URL, or http on localhost, 127.0.0.1, or [::1]".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;
    #[test]
    fn competing_accounts_claim_legacy_credentials_once() {
        let mut nonce = [0u8; 16];
        getrandom::getrandom(&mut nonce).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "typo-legacy-{:032x}",
            u128::from_ne_bytes(nonce)
        ));
        fs::create_dir(&dir).unwrap();
        let legacy = "https://mcp.example/";
        let mut states = Value::new_object();
        states[legacy] = object! {tokens:{access_token:"fixture",refresh_token:"fixture-refresh"}};
        fs::write(dir.join(FILE), states.dump()).unwrap();
        let gate = std::sync::Barrier::new(8);
        let results = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..8)
                .map(|i| {
                    let store = Store {
                        name: "fixture".into(),
                        dir: dir.clone(),
                        key: format!("mcp__{i}|{legacy}"),
                        legacy: legacy.into(),
                    };
                    let gate = &gate;
                    scope.spawn(move || {
                        let observed = store.token_fingerprint();
                        gate.wait();
                        assert!(observed.unwrap().is_some());
                        (store.key.clone(), store.token().unwrap())
                    })
                })
                .collect();
            workers
                .into_iter()
                .map(|w| w.join().unwrap())
                .collect::<Vec<_>>()
        });
        let owners: Vec<_> = results
            .iter()
            .filter(|(_, token)| token.as_deref() == Some("fixture"))
            .collect();
        assert_eq!(owners.len(), 1);
        let saved = json::parse(&fs::read_to_string(dir.join(FILE)).unwrap()).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[owners[0].0.as_str()], states[legacy]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn validates_callback_ports_and_metadata_origins() {
        for cfg in [
            object! {callbackUrl:"http://[::1]:8765/cb",callbackPort:8765},
            object! {authServerMetadataUrl:"https://auth.example/metadata"},
        ] {
            validate_settings(&cfg).unwrap();
        }
        for cfg in [
            object! {callbackUrl:"http://localhost:8765/cb",callbackPort:9876},
            object! {callbackUrl:"http://localhost@remote.example/cb"},
            object! {callbackUrl:"http://localhost/cb?x=1"},
            object! {authServerMetadataUrl:"http://example.com/metadata"},
            object! {callbackPort:65536},
            object! {callbackPort:0},
            object! {clientName:" "},
        ] {
            assert!(validate_settings(&cfg).is_err(), "{cfg}");
        }
    }
}
