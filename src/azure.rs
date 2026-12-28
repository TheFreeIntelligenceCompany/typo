//! Azure OpenAI Responses deployment and endpoint configuration.
use crate::Error;
use json::JsonValue as Value;

fn setting(name: &str, env: &Value) -> Option<String> {
    env[name]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| std::env::var(name).ok().filter(|s| !s.trim().is_empty()))
}

pub fn deployment(model: &str, env: &Value) -> String {
    setting("AZURE_OPENAI_DEPLOYMENT_NAME_MAP", env)
        .as_deref()
        .into_iter()
        .flat_map(|map| map.split(','))
        .filter_map(|pair| pair.trim().split_once('='))
        .filter(|(key, value)| key.trim() == model && !value.trim().is_empty())
        .map(|(_, value)| value.trim())
        .next_back()
        .unwrap_or(model)
        .to_owned()
}

pub fn endpoint(config: Option<&str>, env: &Value) -> Result<String, Error> {
    let base = if let Some(base) = setting("AZURE_OPENAI_BASE_URL", env) {
        base
    } else if let Some(resource) = setting("AZURE_OPENAI_RESOURCE_NAME", env) {
        if resource.contains(['.', '/', ':']) {
            return Err("AZURE_OPENAI_RESOURCE_NAME is a resource's name, such as my-resource, not an address. Put an address in AZURE_OPENAI_BASE_URL.".into());
        }
        format!("https://{resource}.openai.azure.com/openai/v1")
    } else {
        config.filter(|s| !s.is_empty()).ok_or("Azure OpenAI base URL is required. Set AZURE_OPENAI_BASE_URL or AZURE_OPENAI_RESOURCE_NAME, or pass azureBaseUrl, azureResourceName, or model.baseUrl.")?.to_owned()
    };
    response_url(
        &base,
        setting("AZURE_OPENAI_API_VERSION", env)
            .as_deref()
            .unwrap_or("v1"),
    )
}

fn response_url(base: &str, version: &str) -> Result<String, Error> {
    let invalid = || format!("Invalid Azure OpenAI base URL: {base}");
    let mut url = url::Url::parse(base.trim().trim_end_matches('/')).map_err(|_| invalid())?;
    let host = url.host_str().ok_or_else(invalid)?;
    let azure = [
        ".openai.azure.com",
        ".cognitiveservices.azure.com",
        ".ai.azure.com",
    ]
    .iter()
    .any(|suffix| host.ends_with(suffix));
    if azure
        && matches!(
            url.path().trim_end_matches('/'),
            "" | "/openai" | "/openai/v1/responses"
        )
    {
        url.set_path("/openai/v1");
        url.set_query(None);
    }

    // The pinned SDK appends the resource to the normalized base string before
    // parsing its query. On a proxy base with a query the suffix is query data.
    let mut url = url::Url::parse(&format!("{}/responses", url.as_str().trim_end_matches('/')))?;
    let mut params = Vec::<(String, String)>::new();
    for (key, value) in url
        .query_pairs()
        .chain(std::iter::once(("api-version".into(), version.into())))
    {
        if let Some((_, previous)) = params.iter_mut().find(|(name, _)| name == &key) {
            *previous = value.into_owned();
        } else {
            params.push((key.into_owned(), value.into_owned()));
        }
    }
    // The SDK spreads URLSearchParams into a JS object before serializing.
    // Array-index keys enumerate first, followed by other keys in input order.
    params.sort_by_key(|(key, _)| {
        key.parse::<u32>()
            .ok()
            .filter(|index| key == &index.to_string())
            .unwrap_or(u32::MAX)
    });
    let query = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(params)
        .finish()
        .replace('+', "%20")
        .replace('*', "%2A")
        .replace("%7E", "~");
    url.set_query(Some(&query));
    Ok(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_not_taken_as_a_resource_name() {
        for given in ["https://foo.openai.azure.com", "foo.openai.azure.com"] {
            let error = endpoint(None, &json::object! {AZURE_OPENAI_RESOURCE_NAME:given}).unwrap_err().to_string();
            assert!(error.contains("AZURE_OPENAI_BASE_URL"), "{error}");
        }
    }
    #[test]
    fn azure_hosts_and_proxy_paths() {
        for path in ["", "/", "/openai", "/openai/v1/responses/?ignored=yes"] {
            assert_eq!(
                response_url(&format!("https://r.openai.azure.com{path}"), "v1").unwrap(),
                "https://r.openai.azure.com/openai/v1/responses?api-version=v1"
            );
        }
        assert_eq!(
            response_url(
                "https://proxy.invalid/gateway/?route=x&api-version=old",
                "preview 2"
            )
            .unwrap(),
            "https://proxy.invalid/gateway/?route=x&api-version=preview%202"
        );
        // Loopback fixture bases keep the /responses suffix and version query.
        assert_eq!(
            response_url("http://127.0.0.1:9999", "v1").unwrap(),
            "http://127.0.0.1:9999/responses?api-version=v1"
        );
    }
}
