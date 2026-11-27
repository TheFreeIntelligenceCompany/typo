//! Cloudflare account and gateway routes for the chat providers.
use crate::Error;
use json::JsonValue;

pub struct Route {
    account: String,
    gateway: Option<String>,
}

impl Route {
    pub fn load(provider: &str, stored_env: &JsonValue) -> Result<Option<Self>, Error> {
        if !matches!(provider, "cloudflare-workers-ai" | "cloudflare-ai-gateway") {
            return Ok(None);
        }
        let required = |name: &str| {
            stored_env[name]
                .as_str()
                .map(str::to_owned)
                .or_else(|| std::env::var(name).ok())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("Set {name} for {provider}"))
        };
        Ok(Some(Self {
            account: required("CLOUDFLARE_ACCOUNT_ID")?,
            gateway: if provider == "cloudflare-ai-gateway" {
                Some(required("CLOUDFLARE_GATEWAY_ID")?)
            } else {
                None
            },
        }))
    }

    pub fn endpoint(&self, url: &str) -> String {
        let url = url.replace("{CLOUDFLARE_ACCOUNT_ID}", &self.account);
        if let Some(gateway) = &self.gateway {
            url.replace("{CLOUDFLARE_GATEWAY_ID}", gateway)
        } else {
            url
        }
    }
}
