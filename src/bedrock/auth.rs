//! Bedrock endpoint selection and curl's AWS Signature Version 4 transport.
use crate::{Error, provider::config_value};
use json::JsonValue as Value;
use std::{collections::BTreeMap, fs, path::PathBuf, time::Duration};
use url::Url;

use super::env_value as setting;

fn valid_region(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn arn_region(model: &str) -> Option<&str> {
    let mut parts = model.split(':');
    let partition = parts
        .next()
        .filter(|p| *p == "arn")
        .and_then(|_| parts.next())?;
    if !(partition == "aws" || partition.starts_with("aws-")) || parts.next()? != "bedrock" {
        return None;
    }
    parts.next().filter(|region| valid_region(region))
}

fn host_region(url: &Url) -> Option<&str> {
    let host = url.host_str()?;
    let host = host
        .strip_prefix("bedrock-runtime.")
        .or_else(|| host.strip_prefix("bedrock-runtime-fips."))?;
    host.strip_suffix(".amazonaws.com")
        .or_else(|| host.strip_suffix(".amazonaws.com.cn"))
        .filter(|s| valid_region(s))
}

fn profile_section(env: &Value, config: bool) -> BTreeMap<String, String> {
    let name = setting(env, "AWS_PROFILE")
        .or_else(|| setting(env, "AWS_DEFAULT_PROFILE"))
        .unwrap_or_else(|| "default".into());
    let (path_var, file_name) = if config {
        ("AWS_CONFIG_FILE", "config")
    } else {
        ("AWS_SHARED_CREDENTIALS_FILE", "credentials")
    };
    let path = setting(env, path_var).map(PathBuf::from).or_else(|| {
        Some(
            PathBuf::from(setting(env, "HOME")?)
                .join(".aws")
                .join(file_name),
        )
    });
    let mut fields = BTreeMap::new();
    let Some(contents) = path.and_then(|p| fs::read_to_string(p).ok()) else {
        return fields;
    };
    let target = if config && name != "default" {
        format!("profile {name}")
    } else {
        name
    };
    let mut active = false;
    for line in contents.lines().map(str::trim) {
        if line.starts_with('[') {
            active = line
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .is_some_and(|s| s.trim() == target);
        } else if active
            && !line.starts_with(['#', ';'])
            && let Some((k, v)) = line.split_once('=')
        {
            fields.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }
    fields
}

fn region(
    env: &Value,
    arn: Option<&str>,
    host: Option<&str>,
    prefer_endpoint: bool,
) -> Result<String, Error> {
    let value = arn
        .map(str::to_owned)
        .or_else(|| setting(env, "AWS_REGION"))
        .or_else(|| setting(env, "AWS_DEFAULT_REGION"))
        .or_else(|| host.filter(|_| prefer_endpoint).map(str::to_owned))
        .or_else(|| {
            if setting(env, "AWS_PROFILE").is_some() || host.is_none() {
                profile_section(env, true).remove("region")
            } else {
                None
            }
        })
        .or_else(|| host.map(str::to_owned))
        .unwrap_or_else(|| "us-east-1".into());
    if !valid_region(&value) {
        return Err("Invalid Amazon Bedrock region".into());
    }
    Ok(value)
}

pub(crate) fn endpoint(base: Option<&str>, model: &str, env: &Value) -> Result<String, Error> {
    let base = base.filter(|s| !s.is_empty()).map(Url::parse).transpose()?;
    if let Some(base) = &base
        && (!matches!(base.scheme(), "http" | "https")
            || base.host_str().is_none()
            || !base.username().is_empty()
            || base.password().is_some())
    {
        return Err("Expected an HTTP(S) Bedrock endpoint".into());
    }
    if base.as_ref().is_some_and(crate::interactive::crosses_internet_in_clear) {
        return Err("This Bedrock address is http, which would send your AWS sign-in unprotected over the internet. Use https.".into());
    }
    let host = base.as_ref().and_then(host_region);
    let ambient_profile = setting(&Value::Null, "AWS_PROFILE").is_some();
    let preserve = host.is_none()
        || (setting(env, "AWS_REGION").is_none()
            && setting(env, "AWS_DEFAULT_REGION").is_none()
            && !ambient_profile);
    let selected = region(env, arn_region(model), host, preserve)?;
    let mut url = if let Some(base) = base.filter(|_| preserve) {
        base
    } else {
        let suffix = if selected.starts_with("cn-") {
            "amazonaws.com.cn"
        } else {
            "amazonaws.com"
        };
        Url::parse(&format!("https://bedrock-runtime.{selected}.{suffix}"))?
    };
    let mut encoded = String::new();
    for b in model.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(b))
        } else {
            use std::fmt::Write;
            write!(encoded, "%{b:02X}")?;
        }
    }
    url.set_path(&format!(
        "{}/model/{encoded}/converse-stream",
        url.path().trim_end_matches('/')
    ));
    url.set_fragment(None);
    Ok(url.into())
}

struct Credentials {
    id: String,
    secret: String,
    token: Option<String>,
}

impl Credentials {
    fn from_pair(
        id: Option<String>,
        secret: Option<String>,
        token: Option<String>,
    ) -> Option<Self> {
        Some(Self {
            id: id.filter(|s| !s.is_empty())?,
            secret: secret.filter(|s| !s.is_empty())?,
            token: token.filter(|s| !s.is_empty()),
        })
    }
    fn profile(env: &Value) -> Option<Self> {
        let mut fields = profile_section(env, true);
        fields.extend(profile_section(env, false));
        Self::from_pair(
            fields.remove("aws_access_key_id"),
            fields.remove("aws_secret_access_key"),
            fields
                .remove("aws_session_token")
                .or_else(|| fields.remove("aws_security_token")),
        )
    }
    fn ambient(env: &Value) -> Option<Self> {
        Self::from_pair(
            setting(env, "AWS_ACCESS_KEY_ID"),
            setting(env, "AWS_SECRET_ACCESS_KEY"),
            setting(env, "AWS_SESSION_TOKEN"),
        )
    }
    fn chain(env: &Value) -> Result<Self, Error> {
        // AWS CLI v2 resolves SSO, assume-role, web identity, container and credential_process profiles.
        let mut command = crate::process_env::command("aws");
        command.args(["configure", "export-credentials", "--format", "process"]);
        for (name, value) in env.entries() {
            if name.starts_with("AWS_")
                && let Some(value) = value.as_str()
            {
                command.env(name, value);
            }
        }
        if let Some(profile) = setting(env, "AWS_PROFILE") {
            command.args(["--profile", &profile]);
        }
        let response=crate::connection::bounded_command(command,Duration::from_secs(15)).map_err(|_|"Could not resolve AWS credentials. Configure an AWS profile or access keys, or install AWS CLI v2 for the credential provider chain.")?;
        let value =
            json::parse(&response).map_err(|_| "Invalid AWS credential provider response")?;
        Self::from_pair(
            value["AccessKeyId"].as_str().map(str::to_owned),
            value["SecretAccessKey"].as_str().map(str::to_owned),
            value["SessionToken"].as_str().map(str::to_owned),
        )
        .ok_or_else(|| "AWS credential provider returned incomplete access keys".into())
    }
}

pub(crate) fn configured(env: &Value) -> bool {
    setting(env, "AWS_BEDROCK_SKIP_AUTH").as_deref() == Some("1")
        || [
            "AWS_BEARER_TOKEN_BEDROCK",
            "AWS_PROFILE",
            "AWS_CONTAINER_CREDENTIALS_RELATIVE_URI",
            "AWS_CONTAINER_CREDENTIALS_FULL_URI",
            "AWS_WEB_IDENTITY_TOKEN_FILE",
        ]
        .iter()
        .any(|key| setting(env, key).is_some())
        || Credentials::ambient(env).is_some()
        || Credentials::profile(env).is_some()
}

pub(crate) fn transport(env: &Value, url: &str, bearer: bool) -> Result<String, Error> {
    let skip = setting(env, "AWS_BEDROCK_SKIP_AUTH").as_deref() == Some("1");
    let mut config = String::new();
    if setting(env, "AWS_BEDROCK_FORCE_HTTP1").as_deref() == Some("1") {
        config.push_str("http1.1\n");
    }
    if bearer && !skip {
        return Ok(config);
    }
    let creds = if skip {
        Credentials {
            id: "dummy-access-key".into(),
            secret: "dummy-secret-key".into(),
            token: None,
        }
    } else if env["AWS_PROFILE"].as_str().is_some_and(|s| !s.is_empty()) {
        Credentials::profile(env).map_or_else(|| Credentials::chain(env), Ok)?
    } else {
        Credentials::ambient(env)
            .or_else(|| Credentials::profile(env))
            .map_or_else(|| Credentials::chain(env), Ok)?
    };
    if creds.id.contains(':')
        || [&creds.id, &creds.secret]
            .into_iter()
            .chain(creds.token.iter())
            .any(|part| part.chars().any(char::is_control))
    {
        return Err("Invalid AWS credentials".into());
    }
    let url = Url::parse(url)?;
    let model = url
        .path()
        .rsplit_once("/model/")
        .and_then(|(_, p)| p.strip_suffix("/converse-stream"))
        .unwrap_or("");
    let model = model.replace("%3A", ":");
    let region = region(env, arn_region(&model), host_region(&url), true)?;
    config.push_str(&format!(
        "aws-sigv4 = {}\nuser = {}\n",
        config_value(&format!("aws:amz:{region}:bedrock")),
        config_value(&format!("{}:{}", creds.id, creds.secret))
    ));
    if let Some(token) = creds.token {
        config.push_str(&format!(
            "header = {}\n",
            config_value(&format!("X-Amz-Security-Token: {token}"))
        ));
    }
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;

    fn isolated() -> Value {
        object! {HOME:"",AWS_REGION:"",AWS_DEFAULT_REGION:"",AWS_BEARER_TOKEN_BEDROCK:"",
        AWS_PROFILE:"",AWS_DEFAULT_PROFILE:"",AWS_CONFIG_FILE:"",AWS_SHARED_CREDENTIALS_FILE:"",
        AWS_ACCESS_KEY_ID:"",AWS_SECRET_ACCESS_KEY:"",AWS_SESSION_TOKEN:"",
        AWS_BEDROCK_SKIP_AUTH:"",AWS_BEDROCK_FORCE_HTTP1:"",AWS_WEB_IDENTITY_TOKEN_FILE:"",
        AWS_CONTAINER_CREDENTIALS_RELATIVE_URI:"",AWS_CONTAINER_CREDENTIALS_FULL_URI:""}
    }

    #[test]
    fn routes_regional_fips_china_custom_and_arn_models() {
        let mut env = isolated();
        let fips = "https://bedrock-runtime-fips.us-east-1.amazonaws.com";
        assert_eq!(
            endpoint(Some(fips), "a:b", &env).unwrap(),
            format!("{fips}/model/a%3Ab/converse-stream")
        );
        env["AWS_REGION"] = "cn-north-1".into();
        assert_eq!(
            endpoint(Some(fips), "a", &env).unwrap(),
            "https://bedrock-runtime.cn-north-1.amazonaws.com.cn/model/a/converse-stream"
        );
        let arn = "arn:aws-us-gov:bedrock:us-gov-west-1:123456:inference-profile/a+b";
        let url = endpoint(Some("https://proxy.invalid/v1?test=yes"), arn, &env).unwrap();
        assert_eq!(
            url,
            "https://proxy.invalid/v1/model/arn%3Aaws-us-gov%3Abedrock%3Aus-gov-west-1%3A123456%3Ainference-profile%2Fa%2Bb/converse-stream?test=yes"
        );
        env["AWS_BEDROCK_SKIP_AUTH"] = "1".into();
        assert!(
            transport(&env, &url, true)
                .unwrap()
                .contains("aws:amz:us-gov-west-1:bedrock")
        );
        assert!(endpoint(Some("file:///example"), "a", &env).is_err());
    }

    #[test]
    fn signing_respects_profile_precedence_bearer_and_skip_auth() {
        let mut nonce = [0; 16];
        getrandom::getrandom(&mut nonce).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "pi-bedrock-profile-{:032x}",
            u128::from_be_bytes(nonce)
        ));
        fs::create_dir(&dir).unwrap();
        let mut env = isolated();
        assert!(!configured(&env));
        let url = "https://proxy.invalid/model/a/converse-stream";
        assert_eq!(transport(&env, url, true).unwrap(), "");
        env["AWS_ACCESS_KEY_ID"] = "ambient-id".into();
        env["AWS_SECRET_ACCESS_KEY"] = "ambient-secret".into();
        env["AWS_SESSION_TOKEN"] = "ambient-token".into();
        assert!(configured(&env));
        let ambient = transport(&env, url, false).unwrap();
        assert!(
            ambient.contains("user = \"ambient-id:ambient-secret\"")
                && ambient.contains("X-Amz-Security-Token: ambient-token")
        );
        let credentials = dir.join("credentials");
        fs::write(&credentials,"[other]\naws_access_key_id=ignored\n[named]\naws_access_key_id=profile-id\naws_secret_access_key=profile-secret\naws_session_token=profile-token\n").unwrap();
        let config = dir.join("config");
        fs::write(&config, "[profile named]\nregion=eu-west-3\n").unwrap();
        env["AWS_SHARED_CREDENTIALS_FILE"] = credentials.to_str().unwrap().into();
        env["AWS_CONFIG_FILE"] = config.to_str().unwrap().into();
        env["AWS_PROFILE"] = "named".into();
        let signed = transport(&env, url, false).unwrap();
        assert!(
            signed.contains("aws:amz:eu-west-3:bedrock")
                && signed.contains("user = \"profile-id:profile-secret\"")
                && signed.contains("X-Amz-Security-Token: profile-token")
                && !signed.contains("ambient")
        );
        env["AWS_BEDROCK_FORCE_HTTP1"] = "1".into();
        assert_eq!(transport(&env, url, true).unwrap(), "http1.1\n");
        env["AWS_BEDROCK_SKIP_AUTH"] = "1".into();
        let skipped = transport(&env, url, true).unwrap();
        assert!(
            skipped.contains("dummy-access-key:dummy-secret-key")
                && !skipped.contains("profile-secret")
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
