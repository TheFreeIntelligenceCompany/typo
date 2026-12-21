use crate::{
    Error,
    freepi::{
        self, credentials,
        http::{self, HttpRequest},
    },
    provider::Cancellation,
    resources,
};
use json::{JsonValue as Value, object};

const MAX_CONTENT_BYTES: usize = 64 * 1024;
const MAX_RESOURCE_HANDLE: usize = 420;
const MAX_RESPONSE_BYTES: usize = 128 * 1024;
const MAX_HEADER_BYTES: usize = 16 * 1024;

pub(super) fn valid_id(value: &str) -> bool {
    if value.is_empty() || value.len() > 64 {
        return false;
    }
    let mut previous_hyphen = true;
    for byte in value.bytes() {
        match byte {
            b'a'..=b'z' | b'0'..=b'9' => previous_hyphen = false,
            b'-' if !previous_hyphen => previous_hyphen = true,
            _ => return false,
        }
    }
    !previous_hyphen
}

pub(super) fn valid_release(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

pub(super) fn valid_profile(value: &str) -> bool {
    value.len() == 24
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

pub(super) fn valid_resource(value: &str) -> bool {
    if value.len() > MAX_RESOURCE_HANDLE {
        return false;
    }
    let Some((release, rest)) = value.split_once('/') else {
        return false;
    };
    let Some((id, name)) = rest.split_once('/') else {
        return false;
    };
    valid_release(release) && valid_id(id) && valid_resource_name(name)
}

fn valid_resource_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && !name.contains("..")
        && !name.split('/').any(str::is_empty)
        && name.bytes().enumerate().all(|(index, byte)| {
            byte.is_ascii_alphanumeric() || (index > 0 && matches!(byte, b'_' | b'.' | b'/' | b'-'))
        })
}

pub(super) fn validate_reply(reply: &Value, selector: &Value) -> bool {
    let Some(selector) = selector_kind(selector) else {
        return false;
    };
    if !reply.is_object() {
        return false;
    }
    match reply["kind"].as_str() {
        Some("none") => true,
        Some("names") => {
            matches!(selector, Selector::Names)
                && reply["names"].is_array()
                && reply["names"].len() <= 512
                && reply["names"]
                    .members()
                    .all(|name| name.as_str().is_some_and(valid_id))
        }
        Some("choices") => {
            matches!(selector, Selector::Query)
                && reply["choices"].is_array()
                && reply["choices"].len() <= 3
                && reply["choices"].members().all(valid_choice)
        }
        Some(kind @ ("skill" | "resource")) => {
            let Some(id) = reply["id"].as_str().filter(|id| valid_id(id)) else {
                return false;
            };
            let Some(release) = reply["release"]
                .as_str()
                .filter(|release| valid_release(release))
            else {
                return false;
            };
            let Some(content) = reply["content"].as_str() else {
                return false;
            };
            if content.trim().is_empty() || content.len() > MAX_CONTENT_BYTES {
                return false;
            }
            match selector {
                Selector::Id {
                    id: expected,
                    release: pinned,
                } => {
                    kind == "skill"
                        && id == expected
                        && pinned.is_none_or(|p| p == release)
                        && valid_guide(reply, release)
                }
                Selector::Query => kind == "skill" && valid_guide(reply, release),
                Selector::Resource { handle } => {
                    kind == "resource"
                        && valid_resource(handle)
                        && reply["name"].as_str().is_some_and(valid_resource_name)
                        && handle
                            == format!(
                                "{release}/{id}/{}",
                                reply["name"].as_str().unwrap_or_default()
                            )
                }
                Selector::Names => false,
            }
        }
        _ => false,
    }
}

fn valid_choice(value: &Value) -> bool {
    value.is_object()
        && value["id"].as_str().is_some_and(valid_id)
        && value["description"]
            .as_str()
            .is_some_and(|text| text.chars().count() <= 1024)
}

fn valid_guide(value: &Value, release: &str) -> bool {
    valid_choice(value)
        && value["variant"].is_string()
        && value["resources"].is_array()
        && value["resources"].len() <= 64
        && value["resources"].members().all(|resource| {
            if !resource.is_object() {
                return false;
            }
            let Some(name) = resource["name"]
                .as_str()
                .filter(|name| valid_resource_name(name))
            else {
                return false;
            };
            let expected = format!(
                "{release}/{}/{name}",
                value["id"].as_str().unwrap_or_default()
            );
            resource["handle"].as_str() == Some(expected.as_str())
        })
}

enum Selector<'a> {
    Query,
    Id {
        id: &'a str,
        release: Option<&'a str>,
    },
    Resource {
        handle: &'a str,
    },
    Names,
}

fn selector_kind(selector: &Value) -> Option<Selector<'_>> {
    if !selector.is_object() {
        return None;
    }
    let keys = ["query", "id", "resource", "names"];
    let selected: Vec<&str> = keys
        .iter()
        .copied()
        .filter(|key| selector.has_key(key))
        .collect();
    if selected.len() != 1 {
        return None;
    }
    let release = selector["release"].as_str();
    if selector.has_key("release") && !release.is_some_and(valid_release) {
        return None;
    }
    match selected[0] {
        "query" => {
            let query = selector["query"].as_str()?;
            (selector.len() == 1 && !query.trim().is_empty() && query.chars().count() <= 300)
                .then_some(Selector::Query)
        }
        "id" => {
            let id = selector["id"].as_str()?;
            (valid_id(id) && only_keys(selector, &["id", "release"]))
                .then_some(Selector::Id { id, release })
        }
        "resource" => {
            let handle = selector["resource"].as_str()?;
            (valid_resource(handle) && selector.len() == 1).then_some(Selector::Resource { handle })
        }
        "names" => (selector["names"] == true && only_keys(selector, &["names", "release"]))
            .then_some(Selector::Names),
        _ => None,
    }
}

fn only_keys(value: &Value, allowed: &[&str]) -> bool {
    value.entries().all(|(key, _)| allowed.contains(&key))
}

pub(super) fn selector_from_request(request: &Value) -> Option<Value> {
    if !request.is_object() {
        return None;
    }
    let selected: Vec<&str> = ["query", "id", "resource", "names"]
        .iter()
        .copied()
        .filter(|key| request.has_key(key))
        .collect();
    if selected.len() != 1 {
        return None;
    }
    let key = selected[0];
    let mut selector = object! {};
    selector[key] = request[key].clone();
    if request.has_key("release") {
        if !matches!(key, "id" | "names") {
            return None;
        }
        selector["release"] = request["release"].clone();
    }
    selector_kind(&selector)?;
    Some(selector)
}

pub(super) fn lookup(request: &Value, cancel: &Cancellation) -> Result<Value, Error> {
    let selector = selector_from_request(request).ok_or("Invalid skill lookup request")?;
    if !valid_request_fields(request) || cancel.aborted() {
        return Err("Skill lookup request cancelled or invalid".into());
    }

    // Capture one origin and load only credentials bound to that same origin.
    let base = freepi::base_url();
    let parsed = url::Url::parse(&base).map_err(|_| "Skill lookup unavailable")?;
    let has_userinfo = base
        .split_once("://")
        .and_then(|(_, rest)| rest.split('/').next())
        .is_some_and(|authority| authority.contains('@'));
    let host = parsed
        .host_str()
        .unwrap_or_default()
        .trim_matches(['[', ']']);
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host.ends_with(".localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback());
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host().is_none()
        || base.contains(['\\', '\r', '\n', '\0'])
        || has_userinfo
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || parsed.scheme() != "https" && !loopback
    {
        return Err("Skill lookup origin is unavailable".into());
    }
    let agent_dir = resources::agent_dir().map_err(|_| "FreePi sign-in required")?;
    let credential = credentials::load_credential(&agent_dir, &base)
        .ok_or("FreePi sign-in required for skill lookup")?;
    if cancel.aborted() {
        return Err("Request cancelled".into());
    }

    let body = request.dump();
    if body.len() > 16 * 1024 {
        return Err("Invalid skill lookup request".into());
    }
    if body.contains(&credential.token) {
        return Err("Invalid skill lookup request".into());
    }
    let url = format!("{}/tools/skills", base.trim_end_matches('/'));
    let response = http::send_cancellable_bounded(
        &HttpRequest {
            method: "POST",
            url: &url,
            bearer: Some(&credential.token),
            headers: &[],
            body: Some(&body),
            timeout_secs: 4,
            follow_redirects: false,
        },
        || cancel.aborted(),
        MAX_RESPONSE_BYTES,
        MAX_HEADER_BYTES,
    )?;
    if cancel.aborted() {
        return Err("Request cancelled".into());
    }
    if !freepi::credential_current(&base, &credential.token) {
        return Err("FreePi sign-in changed during guide lookup".into());
    }
    if response.body.contains(&credential.token) {
        return Err("Skill lookup response was rejected".into());
    }
    if !(200..300).contains(&response.status) {
        return Err("Skill lookup request failed".into());
    }
    let reply = json::parse(&response.body).map_err(|_| "Skill lookup response was invalid")?;
    if reply.dump().contains(&credential.token) || !validate_reply(&reply, &selector) {
        return Err("Skill lookup response was invalid".into());
    }
    Ok(reply)
}

fn valid_request_fields(request: &Value) -> bool {
    const ALLOWED: &[&str] = &[
        "query", "id", "resource", "names", "release", "client", "tools", "version", "platform",
        "stacks", "model", "profile",
    ];
    request.is_object()
        && only_keys(request, ALLOWED)
        && request["client"] == "cli"
        && (!request.has_key("tools")
            || request["tools"].is_array()
                && request["tools"].len() <= 128
                && request["tools"]
                    .members()
                    .all(|item| bounded_text(item, 128)))
        && (!request.has_key("version") || bounded_text(&request["version"], 64))
        && (!request.has_key("platform") || bounded_text(&request["platform"], 32))
        && (!request.has_key("stacks")
            || request["stacks"].is_array()
                && request["stacks"].len() <= 16
                && request["stacks"]
                    .members()
                    .all(|item| bounded_text(item, 64)))
        && (!request.has_key("model") || bounded_text(&request["model"], 128))
        && (!request.has_key("profile") || request["profile"].as_str().is_some_and(valid_profile))
}

fn bounded_text(value: &Value, max_chars: usize) -> bool {
    value.as_str().is_some_and(|text| {
        !text.is_empty() && text.chars().count() <= max_chars && !text.chars().any(char::is_control)
    })
}

#[cfg(test)]
mod tests {
    use super::{
        selector_from_request, valid_id, valid_profile, valid_release, valid_resource,
        validate_reply,
    };
    use json::{JsonValue as Value, object};

    fn guide(id: &str, release: &str) -> Value {
        object! {
            kind: "skill",
            id: id,
            description: "Use the specialized workflow.",
            release: release,
            variant: "default",
            content: "Follow these steps.",
            resources: [],
        }
    }

    #[test]
    fn validates_identifier_release_profile_and_resource_shapes() {
        let release = "a".repeat(64);
        let profile = "b".repeat(24);
        assert!(valid_id("create-video"));
        assert!(valid_id(&"a".repeat(64)));
        assert!(!valid_id("Create-video"));
        assert!(!valid_id("-bad"));
        assert!(!valid_id(&"a".repeat(65)));

        assert!(valid_release(&release));
        assert!(!valid_release(&"A".repeat(64)));
        assert!(!valid_release(&"a".repeat(63)));
        assert!(valid_profile(&profile));
        assert!(!valid_profile(&"b".repeat(25)));

        assert!(valid_resource(&format!(
            "{release}/create-video/references/camera.md"
        )));
        assert!(!valid_resource(&format!(
            "{release}/create-video/../secret"
        )));
        assert!(!valid_resource(&format!(
            "{release}/create-video//camera.md"
        )));
        assert!(!valid_resource(&format!(
            "{release}/create-video/\\camera.md"
        )));
    }

    #[test]
    fn exact_id_reply_must_match_id_and_optional_release() {
        let release = "a".repeat(64);
        let reply = guide("create-video", &release);
        assert!(validate_reply(&reply, &object! {id:"create-video"}));
        assert!(validate_reply(
            &reply,
            &object! {id:"create-video",release:release.clone()}
        ));
        assert!(!validate_reply(&reply, &object! {id:"freepi-sites"}));
        assert!(!validate_reply(
            &reply,
            &object! {id:"create-video",release:"b".repeat(64)}
        ));
    }

    #[test]
    fn request_selector_requires_one_supported_operation() {
        let request = object! {query:"video workflow",client:"cli",tools:["read"]};
        assert_eq!(
            selector_from_request(&request).unwrap()["query"],
            "video workflow"
        );
        assert!(selector_from_request(&object! {query:"video",id:"create-video"}).is_none());
        assert!(selector_from_request(&object! {resource:"bad"}).is_none());
        assert!(selector_from_request(&object! {names:true,release:"bad"}).is_none());
    }

    #[test]
    fn query_reply_choices_and_names_are_bounded_and_typed() {
        let choices = object! {
            kind:"choices",
            choices:[
                object!{id:"create-video",description:"Create a video"},
                object!{id:"video-toolkit",description:"Work with video files"}
            ]
        };
        assert!(validate_reply(&choices, &object! {query:"video workflow"}));
        assert!(!validate_reply(&choices, &object! {id:"create-video"}));

        let too_many = object! {
            kind:"choices",
            choices:[
                object!{id:"one",description:"one"},
                object!{id:"two",description:"two"},
                object!{id:"three",description:"three"},
                object!{id:"four",description:"four"}
            ]
        };
        assert!(!validate_reply(&too_many, &object! {query:"workflow"}));
        assert!(validate_reply(
            &object! {kind:"names",names:["create-video","freepi-sites"]},
            &object! {names:true}
        ));
        assert!(!validate_reply(
            &object! {kind:"names",names:["Create-video"]},
            &object! {names:true}
        ));
    }

    #[test]
    fn resource_reply_must_match_the_loaded_release_bound_handle() {
        let release = "a".repeat(64);
        let handle = format!("{release}/create-video/references/camera.md");
        let reply = object! {
            kind:"resource",
            id:"create-video",
            release:release.clone(),
            name:"references/camera.md",
            content:"Camera reference contents"
        };
        assert!(validate_reply(&reply, &object! {resource:handle.clone()}));
        assert!(!validate_reply(
            &reply,
            &object! {resource:format!("{release}/freepi-sites/references/camera.md")}
        ));
    }

    #[test]
    fn rejects_empty_or_oversized_guide_content() {
        let release = "a".repeat(64);
        let mut empty = guide("create-video", &release);
        empty["content"] = "".into();
        assert!(!validate_reply(&empty, &object! {id:"create-video"}));

        let mut oversized = guide("create-video", &release);
        oversized["content"] = "x".repeat(65_537).into();
        assert!(!validate_reply(&oversized, &object! {id:"create-video"}));
    }
}
