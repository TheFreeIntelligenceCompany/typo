use super::*;
use std::sync::{Arc, Mutex};
pub(super) struct Selection<'a> {
    pub connection: &'a mut Option<Connection>,
    pub session: Option<&'a mut session::Session>,
    pub extensions: &'a crate::extensions::Extensions,
    pub providers: &'a crate::catalog::ProviderRegistrations,
}
impl Selection<'_> {
    pub(super) fn describe(connection: Option<&Connection>) -> Value {
        connection.map_or_else(
            || {
                object! {
                    id:"unknown",name:"unknown",api:"unknown",provider:"unknown",baseUrl:"",
                    reasoning:false,input:Value::new_array(),
                    cost:object! {input:0,output:0,cacheRead:0,cacheWrite:0},
                    contextWindow:0,maxTokens:0
                }
            },
            Connection::description,
        )
    }
    pub fn thinking(&self) -> &'static str {
        self.connection.as_ref().map_or("off", |c| c.thinking)
    }
    pub fn set_thinking(&mut self, requested: &str) -> Result<Option<Value>, Error> {
        let level = self
            .connection
            .as_ref()
            .map_or("off", |c| crate::thinking::clamp(&c.descriptor, requested));
        let previous = self.thinking();
        if previous == level {
            return Ok(None);
        }
        if let Some(session) = self.session.as_mut() {
            session.record_thinking(level)?;
        }
        if let Some(connection) = self.connection.as_mut() {
            connection.thinking = level;
        }
        self.extensions.update_thinking(level)?;
        Ok(Some(
            object! {"type":"thinking_level_select",level:level,previousLevel:previous},
        ))
    }
    pub fn switch_model(
        &mut self,
        model: &Value,
        level: Option<&str>,
        source: &str,
    ) -> Result<Vec<Value>, Error> {
        let next = Connection::load(
            model["provider"].as_str().ok_or("Missing provider")?,
            model["id"].as_str().ok_or("Missing model id")?,
            None,
            self.providers,
        )?;
        self.switch_connection(next, level, source)
    }
    pub(super) fn switch_extension_model(
        &mut self,
        model: &Value,
    ) -> Result<Option<Vec<Value>>, Error> {
        let next = Connection::catalog_model(model, self.providers)?;
        if next.preflight().is_err() {
            return Ok(None);
        }
        self.switch_connection(next, None, "set").map(Some)
    }
    pub(super) fn switch_connection(
        &mut self,
        mut next: Connection,
        level: Option<&str>,
        source: &str,
    ) -> Result<Vec<Value>, Error> {
        // A model without thinking shows "off" but must not forget the level in use.
        let carried = self.connection.as_ref().and_then(|c| c.kept_thinking);
        next.thinking = crate::thinking::clamp(
            &next.descriptor,
            level
                .or(next.model_default_thinking.as_deref())
                .or(carried)
                .or(next.global_thinking.as_deref())
                // The first model of a session starts at the level a restart would give it,
                // not at the "off" that stands for having no model.
                .unwrap_or(self.connection.as_ref().map_or("medium", |c| c.thinking)),
        );
        if next.descriptor["reasoning"] != true {
            next.kept_thinking = carried.or_else(|| {
                self.connection.as_ref().filter(|c| c.descriptor["reasoning"] == true).map(|c| c.thinking)
            });
        }
        let old_level = self.thinking();
        let session = self.session.as_mut().ok_or("Missing session")?;
        session.select_model(&next.provider, &next.model)?;
        if next.thinking != old_level {
            session.record_thinking(next.thinking)?;
        }
        let mut events = Vec::new();
        if next.thinking != old_level {
            events.push(object! {"type":"thinking_level_select",level:next.thinking,previousLevel:old_level});
        }
        if self
            .connection
            .as_ref()
            .is_none_or(|c| c.provider != next.provider || c.model != next.model)
        {
            events.push(object! {"type":"model_select",model:next.description(),source:source,previousModel:Self::describe(self.connection.as_ref())});
        }
        *self.connection = Some(next);
        self.extensions.update_thinking(self.thinking())?;
        Ok(events)
    }
}

#[derive(Default)]
pub(super) struct PendingSelection {
    pub model: Option<Connection>,
    pub thinking: Option<&'static str>,
}

/// The server changes the durable session and publishes the latest selection while
/// the worker retains the connection it used to start the current request.
pub(crate) struct ActiveRun {
    pub(crate) journal: session::RunJournal,
    pub(crate) preflight_turns: Option<crate::rpc::PreflightTurns>,
    connection: Option<Connection>,
    warmer: Arc<crate::cache_warmer::CacheWarmer>,
    changes: Arc<Mutex<PendingSelection>>,
    extensions: crate::extensions::Extensions,
    resources: Arc<PromptResources>,
    subagents: Arc<crate::subagent::SubagentManager>,
}
impl ActiveRun {
    pub(crate) fn begin(agent: &mut Agent) -> Self {
        let changes = Arc::new(Mutex::new(PendingSelection::default()));
        agent.rpc_selection = Some(changes.clone());
        Self {
            journal: agent.session.as_mut().unwrap().begin_run_journal(),
            preflight_turns: None,
            connection: agent.connection.clone(),
            warmer: agent.cache_warmer.clone(),
            changes,
            extensions: agent.extensions.clone(),
            resources: agent.prompt_resources.clone(),
            subagents: agent.subagents.clone(),
        }
    }
    pub(crate) fn listens(&self, event: &str) -> bool {
        self.extensions.listens(event)
    }
    pub(crate) fn rename(&self, name: &str) -> Result<Value, Error> {
        let mut session = self.journal.writer.lock().unwrap();
        session.rename(name)?;
        self.extensions.update_session_name(&session)?;
        Ok(session.transcript.last().unwrap()["name"].clone())
    }
    pub(crate) fn append_extension_entry(&self, entry: Value) -> Result<(), Error> {
        self.append_extension_entry_value(entry).map(|_| ())
    }
    /// Append an extension entry and return the saved entry. Live interactive
    /// commands need the stored identity while the turn worker is busy.
    pub(crate) fn append_extension_entry_value(&self, entry: Value) -> Result<Value, Error> {
        let update_name = entry["type"] == "session_info";
        let mut writer = self.journal.writer.lock().unwrap();
        writer.append_extension_entry(entry)?;
        if update_name {
            self.extensions.update_session_name(&writer)?;
        }
        Ok(writer.transcript.last().cloned().unwrap_or(Value::Null))
    }
    /// The model description and branch window the turn started with, which is
    /// what an extension command sees while the worker is still running.
    pub(crate) fn model_description(&self) -> Value {
        Selection::describe(self.connection.as_ref())
    }
    pub(crate) fn thinking(&self) -> &'static str {
        self.connection.as_ref().map_or("off", |c| c.thinking)
    }
    /// The level `Shift+Tab` moves to, if the model has levels.
    pub(crate) fn next_thinking(&self) -> Option<&'static str> {
        let connection = self.connection.as_ref()?;
        crate::thinking::next(&connection.descriptor, connection.thinking)
    }
    pub(crate) fn context_window(&self, session: &session::Session) -> Option<u64> {
        crate::context::model_window(
            &self.connection.as_ref()?.descriptor,
            crate::session::branch_entries_value(
                &session.transcript,
                Some(session.leaf_id().clone()),
            ),
            &self.resources.providers,
        )
    }
    pub(crate) fn cache_read_price(&self, provider: &str, model: &str) -> f64 {
        if let Some(connection) = &self.connection
            && connection.provider == provider
            && connection.model == model
        {
            return connection.descriptor["cost"]["cacheRead"]
                .as_f64()
                .unwrap_or(0.);
        }
        crate::catalog::script_models(
            "chat",
            Some(provider),
            Some(model),
            false,
            &self.resources.providers,
        )
        .ok()
        .and_then(|mut matches| matches.pop())
        .and_then(|candidate| candidate["cost"]["cacheRead"].as_f64())
        .unwrap_or(0.)
    }
    pub(crate) fn selected_name(&self) -> Option<String> {
        self.connection
            .as_ref()
            .map(|connection| format!("{}/{}", connection.provider, connection.model))
    }
    pub(crate) fn cache_warming_status(&self, mode: &str) -> Value {
        self.warmer.status(mode)
    }
    pub(crate) fn set_thinking(&mut self, level: &str) -> Result<Option<Value>, Error> {
        let event = self.change(|selection| selection.set_thinking(level))?;
        if event.is_some() {
            self.changes.lock().unwrap().thinking = Some(self.thinking());
        }
        Ok(event)
    }
    pub(crate) fn switch_model(
        &mut self,
        model: &Value,
        level: Option<&str>,
        source: &str,
    ) -> Result<Vec<Value>, Error> {
        let events = self.change(|selection| selection.switch_model(model, level, source))?;
        self.publish_model_change(&events);
        Ok(events)
    }
    pub(crate) fn apply_extension_model(
        &mut self,
        model: &Value,
    ) -> Result<Option<(Value, Vec<Value>)>, Error> {
        let Some(events) = self.change(|selection| selection.switch_extension_model(model))? else {
            return Ok(None);
        };
        self.publish_model_change(&events);
        Ok(Some((
            Selection::describe(self.connection.as_ref()),
            events,
        )))
    }
    fn publish_model_change(&self, events: &[Value]) {
        if events.iter().any(|e| e["type"] == "model_select") {
            self.warmer.cancel("conversation context changed");
        }
        // Agents the running turn continues must follow this choice at once.
        if let Some(connection) = &self.connection {
            self.subagents.note_provider_switch(&connection.provider);
        }
        *self.changes.lock().unwrap() = PendingSelection {
            model: self.connection.clone(),
            thinking: None,
        };
    }
    fn change<T>(
        &mut self,
        apply: impl FnOnce(&mut Selection<'_>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut writer = self.journal.writer.lock().unwrap();
        apply(&mut Selection {
            connection: &mut self.connection,
            session: Some(&mut writer),
            extensions: &self.extensions,
            providers: &self.resources.providers,
        })
    }
    pub(crate) fn sync_extension_model(&mut self, connection: Connection) {
        self.connection = Some(connection);
    }
}
