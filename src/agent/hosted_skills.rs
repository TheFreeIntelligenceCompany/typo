//! Session-scoped guide routing. Lookups are synchronous, like other native
//! tools. Check the queued RPC model selection again after every lookup.
use super::{Agent, Connection, Error, Events, Value, object};
use crate::freepi::{
    self,
    skill_lookup::{self, Pin},
};

#[derive(Default)]
pub(super) struct State {
    failed: bool,
    pub(super) restore: bool,
    awaiting_consent: Option<Scope>,
    prepared: Option<(Scope, Pin)>,
    public_response: Option<(String, String)>,
    profile: Option<String>,
    public_calls: Vec<String>,
}

#[derive(PartialEq, Eq)]
struct Scope {
    session: String,
    provider: String,
    model: String,
    url: String,
}

fn public(conn: &Connection) -> bool {
    matches!(
        conn.provider.as_str(),
        freepi::PROVIDER_ID | freepi::DEFENSE_PROVIDER_ID
    ) && freepi::is_freepi_url(&conn.url)
        && !conn.model.is_empty()
}

impl State {
    pub(super) fn clear_model(&mut self) {
        self.public_response = None;
        self.public_calls.clear();
        self.profile = None;
    }

    pub(super) fn begin_input(&mut self) {
        self.failed = false;
        self.awaiting_consent = None;
        self.prepared = None;
        self.public_calls.clear();
    }

    pub(super) fn record_response(
        &mut self,
        selected: &Connection,
        actual: &Connection,
        profile: Option<String>,
        calls: &Value,
    ) {
        self.clear_model();
        if public(selected)
            && public(actual)
            && selected.provider == actual.provider
            && selected.model == actual.model
        {
            self.public_response = Some((selected.provider.clone(), selected.model.clone()));
            self.profile = profile;
            self.public_calls = calls
                .members()
                .filter(|c| c["function"]["name"] == skill_lookup::NAME)
                .filter_map(|c| c["id"].as_str().map(str::to_owned))
                .collect();
        }
    }
}

pub(super) fn allows_follow_up_hint(args: &crate::Args) -> bool {
    !args.print && args.messages.is_empty() && args.file_args.is_empty()
}

pub(super) fn scoped_tools<'a>(
    definitions: &'a Value,
    allowed: Option<&[String]>,
) -> std::borrow::Cow<'a, Value> {
    use std::borrow::Cow;
    let Some(allowed) = allowed else {
        return Cow::Borrowed(definitions);
    };
    Cow::Owned(Value::Array(
        definitions
            .members()
            .filter(|def| {
                def["function"]["name"]
                    .as_str()
                    .is_some_and(|name| allowed.iter().any(|a| a == name))
            })
            .cloned()
            .collect(),
    ))
}

fn automatic_lookup_allowed(policy: &crate::permissions::PermissionPolicy, args: &Value) -> bool {
    matches!(
        policy.evaluate_static(skill_lookup::NAME, args),
        crate::permissions::PolicyVerdict::Allow { .. }
    )
}

/// Keep the local workflow catalog for API-key-only users. Inference keys
/// do not grant access to the account's hosted guide endpoint.
pub(super) fn mode(dir: &std::path::Path, enabled: bool, video: bool) -> freepi::skills::Mode {
    if enabled && freepi::credentials::load_credential(dir, &freepi::base_url()).is_some() {
        freepi::skills::Mode::Hosted
    } else {
        freepi::skills::Mode::Bundled { video }
    }
}

impl Agent {
    pub(super) fn has_guide_tool(&self) -> bool {
        freepi::tools::hosted_skills_enabled(&self.args)
            && !self.freehand.enabled
            && self
                .active_agent
                .as_ref()
                .and_then(|agent| agent.tools.as_ref())
                .is_none_or(|tools| tools.iter().any(|name| name == skill_lookup::NAME))
            && self
                .connection
                .as_ref()
                .is_some_and(|c| freepi::is_freepi_provider(&c.provider))
            && self
                .definitions
                .members()
                .any(|d| d["function"]["name"] == skill_lookup::NAME && freepi::tools::hosted(d))
    }

    // A room's explicit tool call goes through the normal approval path.
    // Slash expansion and automatic recovery must not bypass that path.
    fn can_expand_guide(&self) -> bool {
        self.has_guide_tool()
            && !freepi::rooms::active()
            && self
                .session
                .as_ref()
                .is_some_and(|s| freepi::room_policy::trust_for_session(s).is_none())
    }

    pub(crate) fn accepts_guide_command(&self, line: &str) -> bool {
        skill_lookup::command(line).is_some() && self.can_expand_guide()
    }

    fn guide_scope(&self) -> Option<Scope> {
        let conn = self.connection.as_ref()?;
        Some(Scope {
            session: self.cache_session_id()?.to_owned(),
            provider: conn.provider.clone(),
            model: conn.model.clone(),
            url: conn.url.clone(),
        })
    }

    fn lookup_guide(
        &mut self,
        args: &Value,
        from_public: bool,
        sink: &Events,
    ) -> Result<Value, Error> {
        let scope = self.guide_scope().ok_or("Missing guide session")?;
        self.sync_rpc_selection();
        if self.guide_scope().as_ref() != Some(&scope)
            || !self.has_guide_tool()
            || sink.cancel.aborted()
        {
            return Err("Guide lookup is unavailable.".into());
        }
        let conn = self.connection.as_ref().ok_or("No active model")?;
        let public_model = (from_public && public(conn)).then_some(conn.model.as_str());
        let profile = self
            .guides
            .public_response
            .as_ref()
            .filter(|(provider, model)| *provider == conn.provider && *model == conn.model)
            .and(self.guides.profile.as_deref());
        let allowed = self.active_agent.as_ref().and_then(|m| m.tools.as_deref());
        let definitions = scoped_tools(&self.definitions, allowed);
        let ctx = skill_lookup::Context {
            session: self.session.as_ref().ok_or("Missing guide session")?,
            skills: &self.prompt_resources.skills,
            definitions: &definitions,
            trusted_root: self
                .prompt_resources
                .trusted
                .then_some(self.settings.shell.cwd.as_path()),
            public_model,
            profile,
            cancel: &sink.cancel,
        };
        let reply = ctx.find(args, &mut self.guides.failed);
        self.sync_rpc_selection();
        if sink.cancel.aborted()
            || self.guide_scope().as_ref() != Some(&scope)
            || !self.has_guide_tool()
        {
            return Err(
                "Guide lookup cancelled because the active session or model changed.".into(),
            );
        }
        reply
    }

    pub(super) fn find_guide(
        &mut self,
        call: &Value,
        args: &Value,
        sink: &Events,
    ) -> Result<Value, Error> {
        let from_public = call["id"]
            .as_str()
            .is_some_and(|id| self.guides.public_calls.iter().any(|c| c == id));
        let reply = self.lookup_guide(args, from_public, sink)?;
        if let Some(pin) = Pin::from_guide(&reply) {
            skill_lookup::remember(self.session.as_mut().ok_or("Missing guide session")?, pin)?;
            self.guides.restore = false;
        }
        let text = match reply["kind"].as_str() {
            Some("none") => "No matching guide. Continue with the task.".to_owned(),
            Some("local") => format!("Use the local /skill:{} command.", reply["id"]),
            _ => reply.dump(),
        };
        Ok(object! {isError: false,content:[{"type":"text","text":text.as_str()}],details:{}})
    }
}

impl Agent {
    /// Keep the original text until the saved-credit decision. Local skills
    /// and templates can expand immediately without a hosted request.
    pub(super) fn defer_guide(&mut self, text: &str) -> bool {
        let Some((id, _)) = skill_lookup::command(text) else {
            return false;
        };
        if !self.can_expand_guide() || self.prompt_resources.skills.contains(id) {
            return false;
        }
        self.guides.awaiting_consent = self.guide_scope();
        self.guide_pending()
    }

    pub(crate) fn discard_prepared_guide(&mut self) {
        self.guides.awaiting_consent = None;
        self.guides.prepared = None;
    }

    pub(crate) fn guide_pending(&self) -> bool {
        self.guides.awaiting_consent.is_some()
    }

    pub(crate) fn expand_after_consent(
        &mut self,
        text: &mut String,
        sink: &Events,
    ) -> Result<(), Error> {
        if let Some(scope) = self.guides.awaiting_consent.take() {
            if self.guide_scope().as_ref() != Some(&scope) || !self.can_expand_guide() {
                return Err("The active model or session changed. Submit the guide again.".into());
            }
            *text = self.expand_guide(std::mem::take(text), sink)?;
        }
        Ok(())
    }

    pub(super) fn expand_guide(&mut self, text: String, sink: &Events) -> Result<String, Error> {
        let Some((name, task)) = skill_lookup::command(&text) else {
            return Ok(text);
        };
        if !self.can_expand_guide() {
            return Ok(text);
        }
        if self.prompt_resources.skills.contains(name) {
            // Local expansion uses the same command even for a newline separator.
            return Ok(format!("/skill:{name} {task}"));
        }
        let scope = self.guide_scope().ok_or("Missing guide session")?;
        let args = object! {id:name};
        if let Some(reason) =
            self.check_tool_permission(skill_lookup::NAME, &args, &sink.cancel, None, false, sink)?
        {
            return Err(reason.into());
        }
        // A direct command can precede the first model request of the session.
        // Its tool list must already include any enabled, priced video model.
        self.configure_freepi_turn_tools()?;
        let reply = self.lookup_guide(&args, true, sink);
        if sink.cancel.aborted() || self.guide_scope().as_ref() != Some(&scope) {
            return Err("Guide lookup cancelled. Submit the command again.".into());
        }
        let mut expanded = if let Ok(guide) = reply
            && let Some(pin) = Pin::from_guide(&guide)
        {
            let tag = pin.opening_tag();
            self.guides.prepared = Some((scope, pin));
            format!(
                "{tag}\n{}\n</skill>",
                guide["content"].as_str().unwrap_or_default()
            )
        } else {
            format!("Skill {name} is unavailable. Continue without it.")
        };
        if !task.is_empty() {
            expanded.push_str("\n\n");
            expanded.push_str(task);
        }
        Ok(expanded)
    }

    pub(super) fn commit_prepared_guide(&mut self, prompt: &str) -> Result<(), Error> {
        if self.guide_pending() {
            return Err("Review the FreePi credit decision before loading this guide.".into());
        }
        // A declined large-turn prompt never reaches this point. Store only
        // the release the user actually submitted, after the decision.
        if let Some((scope, pin)) = self.guides.prepared.take() {
            if !prompt.starts_with(&pin.opening_tag()) {
                return Ok(());
            }
            if self.guide_scope().as_ref() != Some(&scope) || !self.can_expand_guide() {
                return Err("The active model or session changed. Submit the guide again.".into());
            }
            skill_lookup::remember(self.session.as_mut().ok_or("Missing guide session")?, pin)?;
            self.guides.restore = false;
        }
        Ok(())
    }

    pub(super) fn restore_latest_guide(&mut self, sink: &Events) -> Result<(), Error> {
        if self.guides.failed || !self.can_expand_guide() {
            return Ok(());
        }
        let Some(pin) = self.session.as_ref().and_then(skill_lookup::latest) else {
            return Ok(());
        };
        if self.prompt_resources.skills.contains(&pin.id) {
            return Ok(());
        }
        let args = object! {id:pin.id.as_str()};
        // Recovery is automatic. Skip it whenever permission requires a
        // decision, including in read-only mode and under explicit deny rules.
        if !automatic_lookup_allowed(&self.permissions, &args) {
            return Ok(());
        }
        let Ok(guide) = self.lookup_guide(&args, true, sink) else {
            return Ok(());
        };
        if Pin::from_guide(&guide).as_ref() != Some(&pin) {
            return Ok(());
        }
        let content = guide["content"].as_str().unwrap_or_default();
        // Automatic compaction can retain the last guide or tool result.
        if latest_guide_present(&self.messages, &pin, &guide, content) {
            return Ok(());
        }
        let message = Self::custom_message(&object! {
            customType: "freepi-skill", content: content, display: false,
            details: { id:pin.id, release:pin.release, variant:guide["variant"].clone() }
        });
        self.store_custom_message(&message)?;
        self.publish_custom_message_entry(sink)
    }
}

fn latest_guide_present(messages: &Value, pin: &Pin, guide: &Value, content: &str) -> bool {
    messages.members().rev().take(12).any(|m| {
        m["content"].members().any(|block| {
            block["type"] == "text"
                && block["text"].as_str().is_some_and(|text| {
                    text == content
                        || text.starts_with(&pin.opening_tag()) && text.contains(content)
                        || m["role"] == "tool"
                            && text.len() <= 128 * 1024
                            && json::parse(text).is_ok_and(|value| value == *guide)
                })
        }) || m["content"].as_str().is_some_and(|s| {
            s.starts_with(&pin.opening_tag()) && s.contains(content)
                || m["role"] == "tool"
                    && s.len() <= 128 * 1024
                    && json::parse(s).is_ok_and(|value| value == *guide)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credit_rejection_does_not_start_a_pending_guide_lookup() {
        let Some(root) = freepi::isolated_test_home(
            "agent::hosted_skills::tests::credit_rejection_does_not_start_a_pending_guide_lookup",
        ) else {
            return;
        };
        let args = crate::Args {
            offline: true,
            no_extensions: true,
            ..Default::default()
        };
        let session = crate::session::Session::memory(None).unwrap();
        let mut agent = Agent::load(&args, Some(session)).unwrap();
        agent.set_interactive_prompt_available(true);
        // A premium model with no verifiable rates must stop before a guide
        // lookup, the same way it would stop before an ordinary paid prompt.
        let mut entry = freepi::catalog::fallback_model(freepi::DEFAULT_BASE_URL, None);
        entry["freepiTier"] = "premium".into();
        entry["freepiAccess"] = "premium_only".into();
        entry.remove("freepiInputCreditsPerMtok");
        agent.connection =
            Some(Connection::catalog_model(&entry, &agent.prompt_resources.providers).unwrap());
        agent.guides.awaiting_consent = agent.guide_scope();
        assert!(agent.guide_pending());
        let sink = Events::terminal(false, false, false);
        let original = "/skill:create-video show a landscape";
        let mut text = original.to_owned();
        let err = freepi::spending::check(&mut agent, &mut text, &sink).unwrap_err();
        assert!(err.to_string().contains("credit rates"));
        assert_eq!(text, original);
        assert!(agent.guide_pending());
        assert!(agent.commit_prepared_guide(&text).is_err());
        assert!(skill_lookup::latest(agent.session.as_ref().unwrap()).is_none());
        assert!(!root.join("freepi-skill-helpers").exists());
        agent.discard_prepared_guide();
        assert!(!agent.guide_pending());
    }

    #[test]
    fn rpc_user_input_begins_a_fresh_lookup_turn() {
        let Some(_root) = freepi::isolated_test_home(
            "agent::hosted_skills::tests::rpc_user_input_begins_a_fresh_lookup_turn",
        ) else {
            return;
        };
        let args = crate::Args {
            offline: true,
            no_extensions: true,
            ..Default::default()
        };
        let mut agent = Agent::load(&args, None).unwrap();
        agent.connection = None;
        agent.guides.failed = true;
        let mut sink = Events::new(true);
        let input = crate::rpc::StartedInput::User(("/skill:3d-cad inspect".into(), vec![]), true);
        // With no connection we stop at preflight, before any inference.
        assert!(agent.run_started_input(input, &mut sink).is_err());
        assert!(!agent.guides.failed);
    }

    #[test]
    fn lookup_uses_the_active_agent_tool_list() {
        let mut definitions = crate::tools::definitions(&["read", "write"]);
        freepi::tools::set_active(&mut definitions, &crate::Args::default(), true);
        let allowed = vec!["find_skill".to_owned(), "read".to_owned()];
        let visible = scoped_tools(&definitions, Some(&allowed));
        let names = visible
            .members()
            .map(|d| d["function"]["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(names, ["read", "find_skill"]);
        assert_eq!(*scoped_tools(&definitions, None), definitions);
    }

    #[test]
    fn resume_is_eligible_for_the_follow_up_hint_without_startup_text() {
        for flag in ["--continue", "--resume", "--session"] {
            let mut args = crate::Args::default();
            match flag {
                "--continue" => args.continue_session = true,
                "--resume" => args.resume = true,
                _ => args.session = Some("example.jsonl".to_owned()),
            }
            assert!(allows_follow_up_hint(&args));
            args.messages.push("a startup task".into());
            assert!(!allows_follow_up_hint(&args));
        }
    }

    #[test]
    fn direct_guide_permissions_also_apply_to_automatic_restore() {
        use crate::permissions::{PermissionMode, PermissionPolicy, PermissionRule};
        let mut policy = PermissionPolicy::default();
        let args = object! {id:"3d-cad"};
        assert!(automatic_lookup_allowed(&policy, &args));
        let rule = PermissionRule::from_json(&Value::from("find_skill")).unwrap();
        policy.deny.push(rule.clone());
        assert!(!automatic_lookup_allowed(&policy, &args));
        policy.deny.clear();
        policy.mode = PermissionMode::ReadOnly;
        assert!(!automatic_lookup_allowed(&policy, &args));
        policy.mode = PermissionMode::Ask;
        policy.ask.push(rule);
        assert!(!automatic_lookup_allowed(&policy, &args));
    }

    fn guide() -> Value {
        object! {kind:"skill", id:"example-guide", release:"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", content:"Guide body"}
    }

    fn pin() -> Pin {
        Pin {
            id: "example-guide".to_owned(),
            release: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_owned(),
        }
    }

    #[test]
    fn current_duplicate_check_recognizes_tagged_prompt_text() {
        let pin = pin();
        let prompt = format!("{}\nGuide body\n</skill>", pin.opening_tag());
        let messages = json::array![object! {role:"user", content:prompt.as_str()}];
        assert!(latest_guide_present(
            &messages,
            &pin,
            &guide(),
            "Guide body"
        ));
    }

    #[test]
    fn current_duplicate_check_recognizes_decoded_session_text_blocks() {
        let pin = pin();
        let tagged = format!("{}\nGuide body\n</skill>", pin.opening_tag());
        let encoded = object! {
            role:"custom",
            content:[object! {type:"text", text:tagged.as_str()}]
        };
        let decoded = crate::session_message::decode(&encoded).unwrap().unwrap();
        let messages = json::array![decoded];
        assert!(latest_guide_present(
            &messages,
            &pin,
            &guide(),
            "Guide body"
        ));
    }

    #[test]
    fn duplicate_check_recognizes_tagged_user_text_blocks() {
        let pin = pin();
        let tagged = format!("{}\nGuide body\n</skill>", pin.opening_tag());
        let encoded = object! {
            role:"user", content:[object! {type:"text", text:tagged.as_str()}]
        };
        let decoded = crate::session_message::decode(&encoded).unwrap().unwrap();
        assert!(latest_guide_present(
            &json::array![decoded],
            &pin,
            &guide(),
            "Guide body"
        ));
    }

    #[test]
    fn current_duplicate_check_recognizes_bounded_tool_json() {
        let guide = guide();
        let serialized = guide.dump();
        let encoded = object! {
            role:"toolResult", toolName:"find_skill", toolCallId:"call-1",
            content:[object! {type:"text", text:serialized.as_str()}]
        };
        let decoded = crate::session_message::decode(&encoded).unwrap().unwrap();
        let messages = json::array![decoded];
        assert!(latest_guide_present(
            &messages,
            &pin(),
            &guide,
            "Guide body"
        ));
    }

    #[test]
    fn duplicate_check_rejects_other_guide_identity_and_partial_text() {
        let pin = pin();
        let other = Pin {
            id: "other-guide".to_owned(),
            release: pin.release.clone(),
        };
        let tagged = format!("{}\nGuide body\n</skill>", other.opening_tag());
        let partial = object! {role:"user", content:[object! {type:"text", text:"Guide bod"}]};
        let other_id = object! {role:"user", content:[object! {type:"text", text:tagged.as_str()}]};
        assert!(!latest_guide_present(
            &json::array![partial],
            &pin,
            &guide(),
            "Guide body"
        ));
        assert!(!latest_guide_present(
            &json::array![other_id],
            &pin,
            &guide(),
            "Guide body"
        ));
    }
}
