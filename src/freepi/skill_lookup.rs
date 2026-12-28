//! FreePi skill lookup command and session pin handling.

mod helpers;
mod wire;

use crate::{Error, freepi, provider::Cancellation, session::Session, skills::Skills};
use json::{JsonValue as Value, object};
use std::path::Path;

pub(crate) const NAME: &str = "find_skill";
const PIN_ENTRY: &str = "freepi_skill_pins";
const MAX_PINS: usize = 16;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Pin {
    pub id: String,
    pub release: String,
}

impl Pin {
    pub(crate) fn from_guide(guide: &Value) -> Option<Self> {
        if guide["kind"] != "skill" {
            return None;
        }
        let pin = Self {
            id: guide["id"].as_str()?.to_owned(),
            release: guide["release"].as_str()?.to_owned(),
        };
        (wire::valid_id(&pin.id) && wire::valid_release(&pin.release)).then_some(pin)
    }

    pub(crate) fn opening_tag(&self) -> String {
        format!(
            "<skill name=\"{}\" location=\"freepi://skills/{}/{}\">",
            self.id, self.release, self.id
        )
    }
}

pub(crate) fn valid_profile(profile: &str) -> bool {
    wire::valid_profile(profile)
}

/// Parse only a complete `/skill:<id>` invocation, retaining its optional
/// multiline user text after the command separator.
pub(crate) fn command(text: &str) -> Option<(&str, &str)> {
    let command = text.trim_start().strip_prefix("/skill:")?;
    let end = command.find(char::is_whitespace).unwrap_or(command.len());
    let id = &command[..end];
    if !wire::valid_id(id) {
        return None;
    }
    let args = if end == command.len() {
        ""
    } else {
        command[end..].trim_start_matches(char::is_whitespace)
    };
    Some((id, args))
}

fn pins(session: &Session) -> Vec<Pin> {
    for entry in session.branch_entries() {
        if entry["type"] != "custom" || entry["customType"] != PIN_ENTRY {
            continue;
        }
        return decode_pins(&entry["data"]["pins"]);
    }
    Vec::new()
}

pub(crate) fn latest(session: &Session) -> Option<Pin> {
    pins(session).pop()
}

pub(crate) fn needs_restore(session: &Session) -> bool {
    let mut newer_compaction = false;
    for entry in session.branch_entries() {
        if entry["type"] == "custom" && entry["customType"] == PIN_ENTRY {
            return newer_compaction;
        }
        newer_compaction |= entry["type"] == "compaction";
    }
    false
}

pub(crate) fn remember(session: &mut Session, pin: Pin) -> Result<(), Error> {
    if !wire::valid_id(&pin.id) || !wire::valid_release(&pin.release) {
        return Err("Invalid skill pin".into());
    }
    let current = move_pin_to_recent(pins(session), pin)
        .map_err(|_| "Skill release conflicts with the session pin")?;
    let data = current
        .into_iter()
        .map(|pin| object! {id:pin.id,release:pin.release})
        .collect();
    session.append_custom(PIN_ENTRY, object! {pins:Value::Array(data)})
}

fn decode_pins(values: &Value) -> Vec<Pin> {
    let Value::Array(values) = values else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for value in values.iter().rev() {
        let Some(id) = value["id"].as_str().filter(|id| wire::valid_id(id)) else {
            continue;
        };
        let Some(release) = value["release"]
            .as_str()
            .filter(|release| wire::valid_release(release))
        else {
            continue;
        };
        if result.iter().any(|pin: &Pin| pin.id == id) {
            continue;
        }
        result.push(Pin {
            id: id.to_owned(),
            release: release.to_owned(),
        });
        if result.len() == MAX_PINS {
            break;
        }
    }
    result.reverse();
    result
}

fn move_pin_to_recent(mut current: Vec<Pin>, pin: Pin) -> Result<Vec<Pin>, ()> {
    if current
        .iter()
        .any(|existing| existing.id == pin.id && existing.release != pin.release)
    {
        return Err(());
    }
    current.retain(|existing| existing.id != pin.id);
    current.push(pin);
    if current.len() > MAX_PINS {
        current.drain(..current.len() - MAX_PINS);
    }
    Ok(current)
}

pub(crate) struct Context<'a> {
    pub session: &'a Session,
    pub skills: &'a Skills,
    pub definitions: &'a Value,
    pub trusted_root: Option<&'a Path>,
    pub public_model: Option<&'a str>,
    pub profile: Option<&'a str>,
    pub cancel: &'a Cancellation,
}

impl Context<'_> {
    pub(crate) fn find(&self, args: &Value, failed: &mut bool) -> Result<Value, Error> {
        if *failed {
            return Err("Skill lookup already failed this turn".into());
        }
        let selector = parse_selector(args)?;
        match &selector {
            Selector::Query(query) | Selector::Id(query) => {
                screen_text(self.session.header["id"].as_str(), query)?;
            }
            Selector::Resource(handle) => {
                let (pin, name) = self.pinned_resource_owner(handle)?;
                screen_text(self.session.header["id"].as_str(), &pin.id)?;
                screen_text(self.session.header["id"].as_str(), name)?;
                if self.skills.contains(&pin.id) {
                    return Ok(object! {kind:"local",id:pin.id});
                }
            }
        }

        match selector {
            Selector::Id(id) => {
                if self.skills.contains(&id) {
                    return Ok(object! {kind:"local",id:id});
                }
                let pinned = pins(self.session).into_iter().find(|pin| pin.id == id);
                if self.public_model.is_none() {
                    let names = self.lookup_names(pinned.as_ref(), failed)?;
                    if !names["names"]
                        .members()
                        .any(|name| name.as_str() == Some(&id))
                    {
                        return Ok(object! {kind:"none"});
                    }
                }
                let mut selector = object! {id:id.clone()};
                if let Some(pin) = &pinned {
                    selector["release"] = pin.release.clone().into();
                }
                let guide = self.lookup(selector, failed, true)?;
                if guide["kind"] == "skill" {
                    self.expand_guide(guide, failed)
                } else {
                    Ok(guide)
                }
            }
            Selector::Query(query) => {
                if self.public_model.is_none() {
                    return self.lookup_names(None, failed);
                }
                let reply = self.lookup(object! {query:query.trim()}, failed, false)?;
                if reply["kind"] == "skill" {
                    if reply["id"]
                        .as_str()
                        .is_some_and(|id| self.skills.contains(id))
                    {
                        return Ok(object! {kind:"local",id:reply["id"].clone()});
                    }
                    self.accept_query_guide(reply, failed)
                } else {
                    Ok(reply)
                }
            }
            Selector::Resource(handle) => self.lookup_pinned_resource(&handle, failed),
        }
    }

    fn lookup_names(&self, pin: Option<&Pin>, failed: &mut bool) -> Result<Value, Error> {
        let mut selector = object! {names:true};
        if let Some(pin) = pin {
            selector["release"] = pin.release.clone().into();
        }
        self.lookup(selector, failed, false)
    }

    fn accept_query_guide(&self, guide: Value, failed: &mut bool) -> Result<Value, Error> {
        let Some(id) = guide["id"].as_str() else {
            return Ok(object! {kind:"none"});
        };
        if let Some(pin) = pins(self.session).into_iter().find(|pin| pin.id == id)
            && needs_pinned_reread(&guide, &pin)
        {
            let pinned = self.lookup(object! {id:pin.id,release:pin.release}, failed, false)?;
            return if pinned["kind"] == "skill" {
                self.expand_guide(pinned, failed)
            } else {
                Ok(object! {kind:"none"})
            };
        }
        self.expand_guide(guide, failed)
    }

    fn pinned_resource_owner<'a>(&self, handle: &'a str) -> Result<(Pin, &'a str), Error> {
        let Some((release, rest)) = handle.split_once('/') else {
            return Err("Load a guide before requesting one of its resources".into());
        };
        let Some((id, name)) = rest.split_once('/') else {
            return Err("Load a guide before requesting one of its resources".into());
        };
        let Some(pin) = pins(self.session)
            .into_iter()
            .find(|pin| pin.id == id && pin.release == release)
        else {
            return Err("Load a guide before requesting one of its resources".into());
        };
        Ok((pin, name))
    }

    fn lookup_pinned_resource(&self, handle: &str, failed: &mut bool) -> Result<Value, Error> {
        if !wire::valid_resource(handle) {
            return Err("Load a guide before requesting one of its resources".into());
        }
        let (pin, _) = self.pinned_resource_owner(handle)?;
        if self.public_model.is_none() {
            let names = self.lookup_names(Some(&pin), failed)?;
            if !names["names"]
                .members()
                .any(|name| name.as_str() == Some(&pin.id))
            {
                return Ok(object! {kind:"none"});
            }
        }
        let guide = self.lookup(
            object! {id:pin.id.clone(),release:pin.release.clone()},
            failed,
            true,
        )?;
        if guide["kind"] == "skill"
            && guide["id"]
                .as_str()
                .is_some_and(|id| self.skills.contains(id))
        {
            return Ok(object! {kind:"local",id:pin.id});
        }
        if guide["kind"] != "skill"
            || !guide["resources"]
                .members()
                .any(|resource| resource["handle"].as_str() == Some(handle))
        {
            return Ok(object! {kind:"none"});
        }
        let resource = self.lookup(object! {resource:handle}, failed, true)?;
        if resource["kind"] == "resource" {
            self.expand_guide(resource, failed)
        } else {
            Ok(resource)
        }
    }

    fn expand_guide(&self, mut guide: Value, failed: &mut bool) -> Result<Value, Error> {
        let content = guide["content"]
            .as_str()
            .ok_or("Skill response has no content")?;
        guide["content"] = match helpers::expand(content) {
            Ok(content) => content.into(),
            Err(_) => {
                *failed = true;
                return Err("Skill helper expansion failed".into());
            }
        };
        Ok(guide)
    }

    fn lookup(
        &self,
        selector: Value,
        failed: &mut bool,
        private_selector_verified: bool,
    ) -> Result<Value, Error> {
        if self.cancel.aborted() {
            return Err("Skill lookup cancelled".into());
        }
        let names = active_public_tools(self.definitions);
        let stacks = if self.public_model.is_some() {
            self.trusted_root
                .map(freepi::skills::stack_names)
                .unwrap_or_default()
                .into_iter()
                .take(16)
                .collect()
        } else {
            Vec::new()
        };
        let Some(request) = build_request(
            selector,
            self.public_model,
            self.profile,
            names,
            stacks,
            private_selector_verified,
        ) else {
            return Err("Skill lookup selector is unavailable in this privacy mode".into());
        };
        match wire::lookup(&request, self.cancel) {
            Ok(value) => Ok(value),
            Err(_) => {
                *failed = true;
                Err("Skill lookup failed".into())
            }
        }
    }
}

fn build_request(
    selector: Value,
    public_model: Option<&str>,
    profile: Option<&str>,
    tools: Vec<&str>,
    stacks: Vec<&str>,
    private_selector_verified: bool,
) -> Option<Value> {
    let mut request =
        normalize_selector(selector, public_model.is_some(), private_selector_verified)?;
    request["client"] = "cli".into();
    request["version"] = freepi::client_version().into();
    request["platform"] = platform().into();
    request["tools"] = Value::Array(tools.into_iter().take(128).map(Value::from).collect());
    request["stacks"] = Value::Array(if public_model.is_some() {
        stacks.into_iter().take(16).map(Value::from).collect()
    } else {
        Vec::new()
    });
    if let Some(model) = public_model
        && !model.is_empty()
        && model.len() <= 128
        && !model.chars().any(char::is_control)
    {
        request["model"] = model.into();
        if let Some(profile) = profile.filter(|profile| wire::valid_profile(profile)) {
            request["profile"] = profile.into();
        }
    }
    Some(request)
}

fn normalize_selector(
    selector: Value,
    public_model: bool,
    private_selector_verified: bool,
) -> Option<Value> {
    let projected = wire::selector_from_request(&selector)?;
    if projected != selector {
        return None;
    }
    if projected.has_key("query") && !public_model {
        return None;
    }
    if projected["query"]
        .as_str()
        .is_some_and(|query| query.chars().any(char::is_control))
    {
        return None;
    }
    if (projected.has_key("id") || projected.has_key("resource"))
        && !public_model
        && !private_selector_verified
    {
        return None;
    }
    Some(projected)
}

fn active_public_tools(definitions: &Value) -> Vec<&str> {
    definitions
        .members()
        .filter_map(|definition| {
            let name = definition["function"]["name"].as_str()?;
            (crate::tools::NAMES.contains(&name) || freepi::tools::hosted(definition))
                .then_some(name)
        })
        .take(128)
        .collect()
}

fn needs_pinned_reread(guide: &Value, pin: &Pin) -> bool {
    guide["id"].as_str() == Some(pin.id.as_str())
        && guide["release"].as_str() != Some(pin.release.as_str())
}

fn screen_text(session_id: Option<&str>, text: &str) -> Result<(), Error> {
    if freepi::shield::lookup_contains_secret(session_id, text)? {
        return Err("Remove credentials from the skill lookup".into());
    }
    Ok(())
}

enum Selector {
    Query(String),
    Id(String),
    Resource(String),
}

fn parse_selector(args: &Value) -> Result<Selector, Error> {
    if !args.is_object() || args.len() != 1 {
        return Err("Provide exactly one of query, id, or resource".into());
    }
    if let Some(query) = args["query"].as_str() {
        let query = query.trim();
        if !query.is_empty() && query.chars().count() <= 300 && !query.chars().any(char::is_control)
        {
            return Ok(Selector::Query(query.to_owned()));
        }
    }
    if let Some(id) = args["id"].as_str().filter(|id| wire::valid_id(id)) {
        return Ok(Selector::Id(id.to_owned()));
    }
    if let Some(resource) = args["resource"]
        .as_str()
        .filter(|resource| wire::valid_resource(resource))
    {
        return Ok(Selector::Resource(resource.to_owned()));
    }
    Err("Provide exactly one valid skill selector".into())
}

fn platform() -> &'static str {
    if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "unknown"
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Pin, build_request, command, decode_pins, latest, move_pin_to_recent, needs_pinned_reread,
        needs_restore, parse_selector, remember, screen_text, valid_profile,
    };
    use crate::freepi::skill_lookup::wire;
    use crate::session::Session;
    use json::object;
    use std::{fs, path::PathBuf};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "typo-skill-pins-{}-{}",
                std::process::id(),
                crate::session::uuid().unwrap()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn parses_only_valid_skill_commands_and_keeps_multiline_text() {
        assert_eq!(
            command("  /skill:create-video\nwith context"),
            Some(("create-video", "with context"))
        );
        assert_eq!(command("/skill:create-video"), Some(("create-video", "")));
        assert!(command("/skill:Bad-name more").is_none());
        assert!(command("/skill:create-video/extra").is_none());
        assert!(command("/skill:create-video-extraordinary\ntext").is_some());
    }

    #[test]
    fn guide_pins_require_valid_kind_id_and_digest() {
        let release = "a".repeat(64);
        let guide = object! {kind:"skill",id:"create-video",release:release.clone()};
        let pin = Pin::from_guide(&guide).unwrap();
        assert_eq!(pin.id, "create-video");
        assert_eq!(pin.release, release);
        assert!(pin.opening_tag().contains("freepi://skills/"));
        assert!(
            Pin::from_guide(&object! {kind:"resource",id:"create-video",release:release}).is_none()
        );
        assert!(!valid_profile("g".repeat(24).as_str()));
        assert!(wire::valid_release(&pin.release));
    }

    #[test]
    fn selectors_are_exclusive_and_credential_screening_fails_closed() {
        assert!(matches!(
            parse_selector(&object! {query:"build a dashboard"}),
            Ok(_)
        ));
        assert!(parse_selector(&object! {query:"one",id:"create-video"}).is_err());
        assert!(parse_selector(&object! {resource:"invalid"}).is_err());
        assert!(screen_text(None, "ordinary lookup words").is_ok());
        // Synthetic credential-shaped text exercises detection without using a credential.
        assert!(screen_text(None, &format!("sk-ant-{}", "A".repeat(32))).is_err());
    }

    #[test]
    fn private_request_boundary_rejects_query_and_unverified_id_context() {
        let request = build_request(
            object! {names:true},
            None,
            Some("0123456789abcdef01234567"),
            vec!["bash"],
            vec!["private-project-stack"],
            false,
        )
        .unwrap();
        assert!(!request.has_key("query"));
        assert!(!request.has_key("model"));
        assert!(!request.has_key("profile"));
        assert!(request["stacks"].is_array());
        assert!(request["stacks"].is_empty());
        assert!(
            build_request(
                object! {query:"private user query"},
                None,
                Some("0123456789abcdef01234567"),
                vec![],
                vec![],
                true,
            )
            .is_none()
        );
        assert!(
            build_request(
                object! {id:"create-video"},
                None,
                None,
                vec![],
                vec![],
                false,
            )
            .is_none()
        );
        assert!(
            build_request(
                object! {names:true,model:"private-model",profile:"0123456789abcdef01234567"},
                None,
                Some("0123456789abcdef01234567"),
                vec![],
                vec![],
                false,
            )
            .is_none()
        );
    }

    #[test]
    fn query_reloads_an_existing_pin_when_service_suggests_another_release() {
        let pin = Pin {
            id: "create-video".into(),
            release: "a".repeat(64),
        };
        let same = object! {kind:"skill",id:"create-video",release:"a".repeat(64)};
        let changed = object! {kind:"skill",id:"create-video",release:"b".repeat(64)};
        assert!(!needs_pinned_reread(&same, &pin));
        assert!(needs_pinned_reread(&changed, &pin));
        assert!(!needs_pinned_reread(
            &object! {kind:"skill",id:"other-skill",release:"b".repeat(64)},
            &pin
        ));
    }

    #[test]
    fn pin_list_keeps_valid_ids_in_lru_order_and_rejects_conflicts() {
        let parsed = json::parse(&format!(
            "{{\"pins\":[{{\"id\":\"old\",\"release\":\"{}\"}},{{\"id\":\"create-video\",\"release\":\"{}\"}},{{\"id\":\"broken\",\"release\":\"bad\"}}]}}",
            "a".repeat(64), "b".repeat(64)
        )).unwrap();
        let pins = decode_pins(&parsed["pins"]);
        assert_eq!(
            pins.iter().map(|pin| pin.id.as_str()).collect::<Vec<_>>(),
            ["old", "create-video"]
        );
        let pin = Pin {
            id: "new-skill".into(),
            release: "c".repeat(64),
        };
        let updated = move_pin_to_recent(pins, pin.clone()).unwrap();
        assert_eq!(updated.last(), Some(&pin));
        assert!(
            move_pin_to_recent(
                updated,
                Pin {
                    id: pin.id,
                    release: "d".repeat(64)
                }
            )
            .is_err()
        );
    }

    #[test]
    fn remembered_pins_round_trip_on_disk_and_follow_the_selected_branch() {
        let root = TempDir::new();
        let mut session = Session::fresh(None, &root.0, Some(&root.0), None).unwrap();
        session
            .record(&object! {role:"user",content:"start a session"})
            .unwrap();
        let before_pin = session.leaf_id().as_str().unwrap().to_owned();
        let pin = Pin {
            id: "create-video".into(),
            release: "a".repeat(64),
        };
        remember(&mut session, pin.clone()).unwrap();
        assert_eq!(latest(&session), Some(pin.clone()));
        let pin_entry = session.leaf_id().as_str().unwrap().to_owned();

        let before = session.branch(Some(&before_pin), &root.0).unwrap();
        assert_eq!(latest(&before), None);
        let selected = session.branch(Some(&pin_entry), &root.0).unwrap();
        assert_eq!(latest(&selected), Some(pin.clone()));

        remember(&mut session, pin.clone()).unwrap();
        let newest = session
            .branch_entries()
            .find(|entry| entry["customType"] == super::PIN_ENTRY)
            .unwrap();
        assert_eq!(newest["data"]["pins"].len(), 1);
        assert!(
            remember(
                &mut session,
                Pin {
                    id: pin.id.clone(),
                    release: "b".repeat(64),
                }
            )
            .is_err()
        );
        assert_eq!(latest(&session), Some(pin.clone()));

        session
            .append_entry(object! {
                type:"compaction",
                summary:"compacted transcript",
                firstKeptEntryId:before_pin,
                tokensBefore:1000,
                usage:{input:10,output:5}
            })
            .unwrap();
        assert!(needs_restore(&session));
        remember(&mut session, pin.clone()).unwrap();
        assert!(!needs_restore(&session));
        let reloaded = Session::load(session.path.clone()).unwrap();
        assert_eq!(latest(&reloaded), Some(pin));
        assert!(!needs_restore(&reloaded));
    }
}
