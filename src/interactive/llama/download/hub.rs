//! Hugging Face model search and GGUF quantization metadata.
use crate::Error;
use json::JsonValue as Value;
use regex_lite::Regex;
use std::{collections::BTreeMap, fs, path::PathBuf, sync::LazyLock};
use url::Url;

#[derive(Clone)]
pub(super) struct Hub {
    token: Option<String>,
}
#[derive(Clone)]
pub(super) struct Model {
    pub id: String,
    pub downloads: u64,
}
pub(super) struct Details {
    pub id: String,
    pub gated: Option<String>,
    pub quants: Vec<(String, Option<u64>)>,
}
impl Hub {
    pub(super) fn new() -> Self {
        let token = std::env::var("HF_TOKEN")
            .ok()
            .and_then(|s| token(&s))
            .or_else(|| {
                let paths = [
                    std::env::var_os("HF_TOKEN_PATH").map(PathBuf::from),
                    std::env::var_os("HF_HOME").map(|p| PathBuf::from(p).join("token")),
                    std::env::var_os("XDG_CACHE_HOME")
                        .map(|p| PathBuf::from(p).join("huggingface/token")),
                    std::env::home_dir().map(|p| p.join(".cache/huggingface/token")),
                ];
                paths
                    .into_iter()
                    .flatten()
                    .find_map(|p| token(&fs::read_to_string(p).ok()?))
            });
        Self { token }
    }
    fn request(&self, url: Url, cancel: impl FnMut() -> bool) -> Result<Value, Error> {
        let mut config = format!(
            "url = {}\ninclude\nsuppress-connect-headers\nmax-filesize = 0\n",
            crate::provider::config_value(url.as_str())
        );
        if let Some(secret) = &self.token {
            if secret.chars().any(char::is_control) {
                return Err("Invalid Hugging Face token".into());
            }
            config.push_str(&format!(
                "header = {}\n",
                crate::provider::config_value(&format!("Authorization: Bearer {secret}"))
            ));
        }
        let (status, raw) = crate::mcp::post_cancellable(&config, cancel)
            .map_err(|_| "Failed to reach Hugging Face")?;
        let (headers, body) = raw
            .split_once("\r\n\r\n")
            .or_else(|| raw.split_once("\n\n"))
            .unwrap_or(("", raw.as_str()));
        let payload = json::parse(body).unwrap_or(Value::Null);
        if status == 429 {
            let header = |name: &str| {
                headers
                    .lines()
                    .filter_map(|l| l.split_once(':'))
                    .find(|(k, _)| k.eq_ignore_ascii_case(name))
                    .map(|(_, v)| v.trim())
            };
            let delay = header("retry-after")
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|n| *n > 0)
                .or_else(|| {
                    header("ratelimit")?
                        .split(';')
                        .find_map(|s| s.trim().strip_prefix("t=")?.parse::<u64>().ok())
                })
                .filter(|n| *n > 0);
            return Err(format!(
                "Hugging Face rate limit reached{}",
                delay
                    .map(|n| format!("; retry in {n}s"))
                    .unwrap_or_default()
            )
            .into());
        }
        if !(200..300).contains(&status) {
            return Err(payload["error"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Hugging Face returned HTTP {status}"))
                .into());
        }
        Ok(payload)
    }
    pub(super) fn search(
        &self,
        query: &str,
        cancel: impl FnMut() -> bool,
    ) -> Result<Vec<Model>, Error> {
        let mut url = Url::parse("https://huggingface.co/api/models")?;
        url.query_pairs_mut().extend_pairs([
            ("search", query),
            ("filter", "gguf"),
            ("sort", "downloads"),
            ("direction", "-1"),
            ("limit", "20"),
        ]);
        let payload = self.request(url, cancel)?;
        if !payload.is_array() {
            return Err("Hugging Face returned invalid search results".into());
        }
        Ok(payload
            .members()
            .filter_map(|v| {
                Some(Model {
                    id: v["id"].as_str()?.to_owned(),
                    downloads: v["downloads"].as_u64().unwrap_or_default(),
                })
            })
            .collect())
    }
    pub(super) fn details(&self, id: &str) -> Result<Details, Error> {
        let mut url = Url::parse("https://huggingface.co/api/models")?;
        url.path_segments_mut()
            .map_err(|_| "Invalid Hugging Face URL")?
            .extend(id.split('/'));
        url.query_pairs_mut().append_pair("blobs", "true");
        parse_details(id, &self.request(url, || false)?)
    }
}
fn token(value: &str) -> Option<String> {
    let token = value.trim();
    (!token.is_empty()).then(|| token.to_owned())
}
fn parse_details(id: &str, v: &Value) -> Result<Details, Error> {
    if !v.is_object() {
        return Err("Hugging Face returned invalid model details".into());
    }
    static QUANT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:^|[-_.])((?:UD-)?(?:IQ[0-9](?:_[A-Z0-9]+)+|Q[0-9](?:_[A-Z0-9]+)+|BF16|F16|F32|MXFP[0-9](?:_[A-Z0-9]+)*))$").unwrap()
    });
    static SHARD: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"-[0-9]{5}-OF-[0-9]{5}$").unwrap());
    let mut sizes: BTreeMap<String, Option<u64>> = BTreeMap::new();
    for f in v["siblings"].members() {
        let Some(file) = f["rfilename"].as_str().and_then(|s| s.rsplit('/').next()) else {
            continue;
        };
        let upper = file.to_ascii_uppercase();
        let Some(stem) = upper
            .strip_suffix(".GGUF")
            .filter(|s| !s.starts_with("MMPROJ"))
        else {
            continue;
        };
        let stem = SHARD.replace(stem, "");
        if let Some(q) = QUANT.captures(&stem).and_then(|c| c.get(1)) {
            let size = sizes.entry(q.as_str().into()).or_insert(Some(0));
            *size = size.and_then(|n| n.checked_add(f["size"].as_u64()?));
        }
    }
    let mut quants: Vec<_> = sizes.into_iter().collect();
    quants.sort_by_key(|(s, v)| (s != "Q4_K_M", v.unwrap_or(u64::MAX)));
    Ok(Details {
        id: v["id"].as_str().unwrap_or(id).into(),
        gated: v["gated"]
            .as_str()
            .filter(|s| matches!(*s, "auto" | "manual"))
            .map(str::to_owned),
        quants,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;
    #[test]
    fn aggregates_shard_sizes_omits_projectors_and_ranks_recommended_quantization_first() {
        let data = object! {id:"owner/model",gated:"manual",siblings:[
        {rfilename:"model-q4_k_m-00001-of-00002.gguf",size:100},
        {rfilename:"model-q4_k_m-00002-of-00002.gguf",size:20},
        {rfilename:"folder/model-UD-IQ1_S.gguf",size:15},
        {rfilename:"mmproj-F16.gguf",size:90},
        {rfilename:"model-f32.gguf"},{rfilename:"README.md"}]};
        let details = parse_details("other", &data).unwrap();
        assert_eq!(details.gated.as_deref(), Some("manual"));
        assert_eq!(
            details.quants,
            vec![
                ("Q4_K_M".into(), Some(120)),
                ("UD-IQ1_S".into(), Some(15)),
                ("F32".into(), None)
            ]
        );
    }
}
