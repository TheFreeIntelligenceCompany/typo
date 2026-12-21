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
        let ctx = skill_lookup::Context {
            session: self.session.as_ref().ok_or("Missing guide session")?,
            skills: &self.prompt_resources.skills,
            definitions: &self.definitions,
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
        let reply = self.lookup_guide(&object! {id:name}, true, sink);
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
        let Ok(guide) = self.lookup_guide(&object! {id:pin.id.as_str()}, true, sink) else {
            return Ok(());
        };
        if Pin::from_guide(&guide).as_ref() != Some(&pin) {
            return Ok(());
        }
        let content = guide["content"].as_str().unwrap_or_default();
        // Automatic compaction can retain the last guide or tool result.
        if self.messages.members().rev().take(12).any(|m| {
            m["content"].members().any(|block| block["text"] == content)
                || m["content"].as_str().is_some_and(|s| {
                    s.starts_with(&pin.opening_tag()) && s.contains(content)
                        || m["role"] == "tool"
                            && s.len() <= 128 * 1024
                            && json::parse(s).is_ok_and(|value| value == guide)
                })
        }) {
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
