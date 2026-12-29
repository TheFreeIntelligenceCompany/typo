//! GitHub device authorization and account-specific Copilot model discovery.
use crate::{
    Error, oauth_http,
    provider::{Cancellation, config_value},
};
use json::{JsonValue as Value, object};
use std::time::{Duration, Instant};
use url::Url;

const CLIENT_ID: &str = "Iv1.b507a08c87ecfe98";
const AGENT: &str = "User-Agent: GitHubCopilotChat/0.35.0";
const INDIVIDUAL: &str = "https://api.individual.githubcopilot.com";

fn domain(input: &str) -> Option<String> {
    let value = input.trim();
    Url::parse(&if value.contains("://") {
        value.into()
    } else {
        format!("https://{value}")
    })
    .ok()?
    .host_str()
    .map(str::to_owned)
}
pub(crate) fn base_url(access: &str, enterprise: Option<&str>) -> String {
    if let Some((_, tail)) = access.split_once("proxy-ep=") {
        let host = tail.split(';').next().unwrap_or("");
        if !host.is_empty() {
            return format!(
                "https://{}",
                host.strip_prefix("proxy.")
                    .map(|h| format!("api.{h}"))
                    .unwrap_or_else(|| host.into())
            );
        }
    }
    enterprise
        .and_then(domain)
        .map(|d| format!("https://copilot-api.{d}"))
        .unwrap_or_else(|| INDIVIDUAL.into())
}

struct Reply {
    status: u16,
    reason: String,
    body: String,
    retry: Option<String>,
}
impl Reply {
    fn json(self) -> Result<Value, Error> {
        if !(200..300).contains(&self.status) {
            // A web page says nothing here, and can run to thousands of lines.
            let parsed = json::parse(&self.body).unwrap_or(Value::Null);
            let said = ["error_description", "message", "error"]
                .iter()
                .find_map(|key| parsed[*key].as_str())
                .unwrap_or_else(|| if self.body.trim_start().starts_with('<') { "" } else { self.body.trim() });
            return Err(format!("{} {}: {}", self.status, self.reason, brief(said)).into());
        }
        json::parse(&self.body).map_err(|_| {
            "The server did not answer like GitHub. Check the company address, then run /login again.".into()
        })
    }
}

/// The start of a server's words, on one line.
fn brief(text: &str) -> String {
    let line: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(200).collect();
    if text.chars().count() > 200 { format!("{line}…") } else { line }
}

fn request(
    url: &str,
    headers: &[&str],
    body: Option<&str>,
    timeout: Duration,
    cancel: &mut dyn FnMut() -> bool,
) -> Result<Reply, Error> {
    let mut cfg = format!(
        "url = {}\ninclude\nsuppress-connect-headers\nmax-time = {:.3}\nmax-filesize = 0\n",
        config_value(url),
        timeout.as_secs_f64().max(0.001)
    );
    for h in headers {
        if h.chars().any(char::is_control) {
            return Err("Invalid Copilot HTTP header".into());
        }
        cfg.push_str(&format!("header = {}\n", config_value(h)));
    }
    if let Some(body) = body {
        cfg.push_str(&format!("data-binary = {}\n", config_value(body)))
    }
    let (status, raw) = crate::mcp::post_cancellable(&cfg, cancel)?;
    let (headers, body) = raw
        .split_once("\r\n\r\n")
        .or_else(|| raw.split_once("\n\n"))
        .unwrap_or(("", &raw));
    let mut lines = headers.lines();
    let reason = lines
        .next()
        .and_then(|s| s.splitn(3, ' ').nth(2))
        .unwrap_or("")
        .into();
    let retry = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case("retry-after"))
        .map(|(_, s)| s.trim().into());
    Ok(Reply {
        status,
        reason,
        body: body.into(),
        retry,
    })
}

fn copilot(
    url: &str,
    token: &str,
    policy: bool,
    retry: bool,
    cancel: &mut dyn FnMut() -> bool,
) -> Result<Reply, Error> {
    let bearer = format!("Authorization: Bearer {token}");
    let mut headers = vec![
        AGENT,
        &bearer,
        "Editor-Version: vscode/1.107.0",
        "Editor-Plugin-Version: copilot-chat/0.35.0",
        "Copilot-Integration-Id: vscode-chat",
    ];
    let body = if policy {
        headers.extend([
            "Content-Type: application/json",
            "openai-intent: chat-policy",
            "x-interaction-type: chat-policy",
        ]);
        Some(r#"{"state":"enabled"}"#)
    } else {
        if url.ends_with("/models") {
            headers.push("X-GitHub-Api-Version: 2026-06-01");
        }
        None
    };
    let budget = Duration::from_secs(5);
    let start = Instant::now();
    for n in 0..=2 {
        let timeout = if retry {
            budget.saturating_sub(start.elapsed())
        } else {
            budget
        };
        if timeout.is_zero() {
            return Err("Copilot request timed out".into());
        }
        let reply = request(url, &headers, body, timeout, cancel)?;
        if !retry || n == 2 || reply.status != 429 {
            return Ok(reply);
        }
        let ms = match reply.retry.as_deref() {
            None => Some(f64::from(500 << n)),
            Some(s) => s
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .map(|v| 1000. * v)
                .or_else(|| {
                    crate::provider::classifier_http::date_delay(s, crate::session::millis())
                }),
        };
        let Some(delay) = ms.and_then(|v| Duration::try_from_secs_f64(v.max(0.) / 1000.).ok())
        else {
            return Ok(reply);
        };
        if delay >= budget.saturating_sub(start.elapsed()) {
            return Ok(reply);
        }
        oauth_http::wait(delay, &mut *cancel)?;
    }
    unreachable!()
}

fn exchange(
    github: &str,
    enterprise: Option<&str>,
    cancel: &mut dyn FnMut() -> bool,
) -> Result<Value, Error> {
    let url = format!(
        "https://api.{}/copilot_internal/v2/token",
        enterprise.unwrap_or("github.com")
    );
    let reply = copilot(&url, github, false, false, cancel)?.json()?;
    let access = reply["token"]
        .as_str()
        .ok_or("Invalid Copilot token response fields")?;
    let expiry = reply["expires_at"]
        .as_f64()
        .ok_or("Invalid Copilot token response fields")?;
    let mut stored =
        object! {"type":"oauth",access:access,refresh:github,expires:expiry*1000.-300000.};
    if let Some(name) = enterprise {
        stored["enterpriseUrl"] = name.into()
    }
    Ok(stored)
}

fn model_ids(data: &Value, fallback: bool) -> Result<(Vec<String>, Vec<String>), Error> {
    if !data["data"].is_array() {
        return Err("Invalid Copilot models response".into());
    }
    let models: Vec<_> = data["data"]
        .members()
        .filter(|m| m["id"].is_string() && m["capabilities"]["supports"]["tool_calls"] != false)
        .collect();
    let picker =
        |m: &Value| m["model_picker_enabled"] == true && m["policy"]["state"] != "disabled";
    let fallback = fallback && !models.iter().any(|m| picker(m));
    let mut ids = Vec::new();
    let mut policy = Vec::new();
    for m in models {
        let id = m["id"].as_str().unwrap();
        if picker(m) || (fallback && m["policy"]["state"] == "enabled") {
            ids.push(id.to_owned())
        }
        if m["policy"]["state"] == "unconfigured"
            && (fallback || m["model_picker_enabled"] == true)
            && crate::catalog::provider("github-copilot")
                .is_some_and(|models| models.contains_key(id))
        {
            policy.push(id.to_owned())
        }
    }
    Ok((ids, policy))
}

fn discover(
    record: &Value,
    enable: bool,
    mut notify: impl FnMut() -> Result<(), Error>,
    cancel: &mut dyn FnMut() -> bool,
) -> Result<Vec<String>, Error> {
    let base = base_url(
        record["access"].as_str().unwrap_or(""),
        record["enterpriseUrl"].as_str(),
    );
    let key = record["access"]
        .as_str()
        .ok_or("Missing Copilot access token")?;
    let models = copilot(&format!("{base}/models"), key, false, enable, cancel)?.json()?;
    let (mut ids, policy) = model_ids(&models, base == INDIVIDUAL)?;
    if enable && !policy.is_empty() {
        notify()?;
        for id in policy {
            let mut url = Url::parse(&base)?;
            url.path_segments_mut()
                .map_err(|_| "Invalid Copilot base URL")?
                .extend(["models", &id, "policy"]);
            match copilot(url.as_str(), key, true, true, cancel) {
                Ok(r) if (200..300).contains(&r.status) => ids.push(id),
                Ok(r) if r.status == 429 => break,
                Err(e) if cancel() || e.to_string() == "Login cancelled" => return Err(e),
                _ => {}
            }
        }
    }
    if enable {
        let mut seen = std::collections::HashSet::new();
        ids.retain(|id| seen.insert(id.clone()));
    }
    Ok(ids)
}
pub(crate) fn refresh(record: &Value, cancel: &Cancellation) -> Result<Value, Error> {
    let github = record["refresh"]
        .as_str()
        .ok_or("Missing GitHub refresh token")?;
    let enterprise = record["enterpriseUrl"].as_str().and_then(domain);
    // The exchange is one request (no retry): once sent it runs to its end. The discovery after
    // it is a further request, which the request's cancellation stops.
    let mut next = exchange(github, enterprise.as_deref(), &mut oauth_http::until_sent(|| cancel.aborted()))?;
    next["availableModelIds"] = discover(&next, false, || Ok(()), &mut || cancel.aborted())?.into();
    Ok(next)
}

#[cfg(any(unix, windows))]
pub(crate) fn login(input: &str) -> Result<Option<Value>, Error> {
    use crate::terminal::{Key, Mode, Terminal};
    let enterprise = domain(input);
    if !input.trim().is_empty() && enterprise.is_none() {
        return Err("Invalid GitHub Enterprise URL/domain".into());
    }
    let site = enterprise.as_deref().unwrap_or("github.com");
    let mut term = Terminal::open(Mode::DialogInput)?;
    let mut render = || -> Result<Value, Error> {
        let cancelled = |t: &mut Terminal| {
            matches!(
                t.poll_key(),
                Ok(Some(Key::Interrupt | Key::Cancel | Key::Eof)) | Err(_)
            )
        };
        let form =
            |path: &str, fields: &[(&str, &str)], term: &mut Terminal| -> Result<Value, Error> {
                let data = url::form_urlencoded::Serializer::new(String::new())
                    .append_pair("client_id", CLIENT_ID)
                    .extend_pairs(fields.iter().copied())
                    .finish();
                request(
                    &format!("https://{site}/login/{path}"),
                    &[AGENT, "Content-Type: application/x-www-form-urlencoded"],
                    Some(&data),
                    Duration::from_secs(30),
                    &mut || cancelled(term),
                )?
                .json()
            };
        let device = form("device/code", &[("scope", "read:user")], &mut term)?;
        let field = |k: &str| {
            device[k]
                .as_str()
                .ok_or("Invalid device code response fields")
        };
        let code = field("device_code")?;
        let user: String = field("user_code")?
            .chars()
            .filter(|c| !c.is_control())
            .collect();
        let verification = Url::parse(field("verification_uri")?)
            .ok()
            .filter(|u| matches!(u.scheme(), "https" | "http"))
            .ok_or("Untrusted verification_uri in device code response")?;
        let seconds = |n: f64| Duration::try_from_secs_f64(n.max(0.)).unwrap_or(Duration::MAX);
        let lifetime = seconds(
            device["expires_in"]
                .as_f64()
                .ok_or("Invalid device code response fields")?,
        );
        let mut interval = if device.has_key("interval") {
            seconds(
                device["interval"]
                    .as_f64()
                    .ok_or("Invalid device code response fields")?,
            )
            .max(Duration::from_secs(1))
        } else {
            Duration::from_secs(5)
        };
        let mut prompt = crate::interactive::sign_in::Prompt::device(&mut term, "GitHub Copilot", &verification, &user)?;
        let start = Instant::now();
        let mut slowed = false;
        let github = loop {
            oauth_http::wait(
                interval.min(lifetime.saturating_sub(start.elapsed())),
                || prompt.cancelled(&mut term),
            )?;
            if start.elapsed() >= lifetime {
                return Err(oauth_http::device_timeout("GitHub Copilot", slowed));
            }
            let body = form(
                "oauth/access_token",
                &[
                    ("device_code", code),
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ],
                &mut term,
            )?;
            if let Some(token) = body["access_token"].as_str() {
                break token.to_owned();
            }
            match body["error"].as_str() {
                Some("authorization_pending") => {}
                Some("expired_token") => return Err(oauth_http::device_timeout("GitHub Copilot", slowed)),
                Some("slow_down") => {
                    slowed = true;
                    interval = body["interval"]
                        .as_f64()
                        .filter(|n| *n > 0.)
                        .map(|v| seconds(v).max(Duration::from_secs(1)))
                        .unwrap_or_else(|| interval.saturating_add(Duration::from_secs(5)));
                }
                Some(error) => {
                    return Err(format!(
                        "Device flow failed: {}{}",
                        brief(error),
                        body["error_description"]
                            .as_str()
                            .map(|d| format!(": {}", brief(d)))
                            .unwrap_or_default()
                    )
                    .into());
                }
                None => return Err("Invalid device token response".into()),
            }
        };
        let mut next = exchange(&github, enterprise.as_deref(), &mut || prompt.cancelled(&mut term))?;
        let screen = std::cell::RefCell::new((&mut prompt, &mut term));
        next["availableModelIds"] = discover(
            &next,
            true,
            || {
                let (prompt, term) = &mut *screen.borrow_mut();
                prompt.finish(term, "Enabling models...")
            },
            &mut || {
                let (prompt, term) = &mut *screen.borrow_mut();
                prompt.cancelled(term)
            },
        )?
        .into();
        Ok(next)
    };
    match render() {
        Err(e) if e.to_string() == "Login cancelled" => Ok(None),
        v => v.map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_token_takes_precedence_over_enterprise_domain() {
        assert_eq!(base_url("custom-token", None), INDIVIDUAL);
        assert_eq!(
            base_url("custom-token", Some("https://EXAMPLE.test/tenant")),
            "https://copilot-api.example.test"
        );
        assert_eq!(
            base_url(
                "tid=1;proxy-ep=proxy.business.githubcopilot.com;exp=2",
                Some("example.test")
            ),
            "https://api.business.githubcopilot.com"
        );
    }

    #[test]
    fn picker_models_disable_policy_fallback_and_exclude_non_tool_models() {
        let payload = object! {data:[
            {id:"known-enabled",policy:{state:"enabled"}},
            {id:"picked",model_picker_enabled:true,policy:{state:"enabled"}},
            {id:"disabled",model_picker_enabled:true,policy:{state:"disabled"}},
            {id:"text-only",model_picker_enabled:true,capabilities:{supports:{tool_calls:false}}},
            {id:"claude-fable-5",policy:{state:"unconfigured"}}
        ]};
        for fallback in [true, false] {
            let (ids, policy) = model_ids(&payload, fallback).unwrap();
            assert_eq!(ids, ["picked"]);
            assert!(policy.is_empty());
        }
    }
}

#[cfg(test)]
mod reply_tests {
    use super::Reply;

    #[test]
    fn a_web_page_in_reply_is_not_dumped_on_the_screen() {
        let page = "<html>\n<p>not here</p>\n".repeat(20_000);
        for status in [200, 404] {
            let reply = Reply { status, reason: "Not Found".into(), body: page.clone(), retry: None };
            let said = reply.json().unwrap_err().to_string();
            assert!(said.len() < 300 && !said.contains('<'), "{said}");
        }
        let denied = Reply { status: 401, reason: "Unauthorized".into(), body: r#"{"message":"Bad credentials"}"#.into(), retry: None };
        assert_eq!(denied.json().unwrap_err().to_string(), "401 Unauthorized: Bad credentials");
    }
}
