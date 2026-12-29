//! Where the spending limit is enforced: before a model request and before an agent starts.
use super::Agent;
use crate::events::Events;
use crate::spend_limit::{Run, dollars, left};

const STOP: &str = "Stop here";

impl Agent {
    /// Everything this session has spent, as the footer counts it: saved entries plus what
    /// agents have spent that no entry holds yet.
    pub(crate) fn session_spent(&self) -> f64 {
        let id = self.session.as_ref().and_then(|s| s.header["id"].as_str()).unwrap_or_default();
        self.saved_spend() + self.agents_uncounted() + self.aside.unsaved_cost(id)
    }

    fn saved_spend(&self) -> f64 {
        self.session.as_ref().map_or(0.0, |session| crate::usage::saved_cost(&session.transcript))
    }

    /// The limit as Aside's background requests check it.
    pub(super) fn aside_spend_gate(&self) -> Option<crate::aside::SpendGate> {
        let (_, _, ceiling) = self.spend_state()?;
        Some(crate::aside::SpendGate { saved: self.saved_spend(), baseline: self.spend_baseline, ceiling })
    }

    fn agents_uncounted(&self) -> f64 {
        self.subagents.uncounted_usage(false).and_then(|u| u["cost"]["total"].as_f64()).unwrap_or(0.0)
    }

    /// The state for the current session: what "Continue" and "Stop" answered.
    fn spend_run(&self) -> std::sync::MutexGuard<'_, Run> {
        let id = self.session.as_ref().and_then(|s| s.header["id"].as_str()).unwrap_or_default();
        let mut run = self.spend.lock().unwrap_or_else(|e| e.into_inner());
        if run.session != id {
            *run = Run { session: id.to_owned(), told: run.told, ..Run::default() };
        }
        run
    }

    /// The amount spent since `spend_baseline` and where to pause, when a limit is set.
    fn spend_state(&self) -> Option<(f64, f64, f64)> {
        let limit = self.settings.spend_limit?;
        let spent = (self.session_spent() - self.spend_baseline).max(0.0);
        let ceiling = self.spend_run().ceiling.unwrap_or(limit);
        Some((spent, limit, ceiling))
    }

    /// The limit is reached and applies to the current model. For requests Typo starts on
    /// its own, which are skipped rather than asked about.
    pub(crate) fn over_spend_limit(&self) -> bool {
        self.spend_applies() && self.spend_state().is_some_and(|(spent, _, ceiling)| spent >= ceiling)
    }

    /// A new message from the user: ask again if the limit is still reached.
    pub(crate) fn new_spend_run(&self) {
        self.spend_run().stopped = None;
    }

    /// What was said when this run stopped at the limit.
    pub(crate) fn spend_stopped(&self) -> Option<String> {
        self.spend_run().stopped.clone()
    }

    /// The limit changed: forget earlier answers.
    pub(crate) fn set_spend_limit(&mut self, limit: Option<f64>) {
        self.settings.spend_limit = limit;
        *self.spend.lock().unwrap_or_else(|e| e.into_inner()) = Run::default();
    }

    /// An agent's limit is the money its parent has left, counted from now.
    pub(crate) fn set_child_spend_limit(&mut self, left: Option<f64>) {
        self.spend_baseline = self.session_spent();
        self.set_spend_limit(left.filter(|left| left.is_finite()));
    }

    /// The money agents started now may spend. `None` when no limit is set anywhere; endless
    /// when `--spend-limit off` removed the one in settings, which agents would read again.
    pub(super) fn spend_left_for_agents(&self) -> Option<f64> {
        if self.settings.spend_limit.is_none() {
            return self.args.spend_limit.is_some().then_some(f64::INFINITY);
        }
        // This model costs nothing, so an agent on it must start. One billed per token gets
        // next to nothing, and stops after its first request.
        let least = if self.spend_applies() { 0.0 } else { 0.000_01 };
        // Agents' unsaved spending is taken off when each one starts.
        self.spend_state().map(|(spent, _, ceiling)| left(spent, ceiling).max(least) + self.agents_uncounted())
    }

    fn spend_applies(&self) -> bool {
        let Some(connection) = &self.connection else { return false };
        match crate::footer::not_billed(connection, &self.prompt_resources.providers) {
            None => true,
            // A router can report a charge for a model that lists no price.
            Some((_, true)) => self.session.iter().flat_map(|s| &s.transcript).any(|entry| {
                let message = &entry["message"];
                message["provider"] == connection.provider.as_str()
                    && message["model"] == connection.model.as_str()
                    && message["usage"]["cost"]["total"].as_f64().is_some_and(|c| c > 0.0)
            }),
            Some((_, false)) => false,
        }
    }

    /// Say once that the limit cannot apply to the current model.
    pub(crate) fn tell_spend_gap(&self, sink: &Events) -> Result<(), crate::Error> {
        if self.settings.spend_limit.is_none() || self.subagents.config.depth > 0 || self.spend_applies() {
            return Ok(());
        }
        let Some(connection) = &self.connection else { return Ok(()) };
        let Some((why, _)) = crate::footer::not_billed(connection, &self.prompt_resources.providers) else {
            return Ok(());
        };
        if std::mem::replace(&mut self.spend_run().told, true) {
            return Ok(());
        }
        let text = format!("The spending limit does not apply here: {why}. It applies to models billed per token.");
        match sink.mode() {
            "tui" => {
                let markdown = crate::interactive::markdown::Markdown::for_agent(self);
                sink.notice(&crate::interactive::notice_text(&markdown, &text))
            }
            "print" | "json" => {
                eprintln!("{text}");
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Pause before spending more. With someone to ask, ask; otherwise, or on "Stop here"
    /// or Esc, return what to say.
    pub(crate) fn check_spend_limit(&self, sink: &Events) -> Result<(), String> {
        let Some((spent, limit, ceiling)) = self.spend_state() else { return Ok(()) };
        if spent < ceiling || !self.spend_applies() || sink.cancel.aborted() {
            return Ok(());
        }
        if let Some(said) = self.spend_stopped() {
            return Err(said);
        }
        let spent_shown = if spent < 0.001 { crate::usage::money(spent) } else { dollars(spent) };
        let child = self.subagents.config.depth > 0;
        let amounts = format!(
            "this session has spent {spent_shown} and the limit is {}",
            dollars(limit)
        );
        #[cfg(any(unix, windows))]
        if !child && sink.mode() == "tui" && self.interactive_prompt_available {
            let more = format!("Continue, and ask again after another {}", dollars(limit));
            // "Stop here" is preselected: an Enter typed too early spends nothing.
            let answer = crate::session_picker::select_dialog_inner(
                "Spending limit reached",
                Some(&format!("This session has spent {spent_shown} and the limit is {}.", dollars(limit))),
                &[&more, STOP],
                Some(1),
                true,
                None,
                None,
                true, // the conversation stays in view
            );
            if answer.ok().flatten().as_deref() == Some(more.as_str()) {
                self.spend_run().ceiling = Some(spent + limit);
                return Ok(());
            }
        }
        let said = if child {
            "stopped at the spending limit".to_owned()
        } else {
            let change = if matches!(sink.mode(), "tui") {
                "Change it in /settings under Spending limit per session.".to_owned()
            } else {
                format!("Change it with --spend-limit or {} in settings.json.", crate::spend_limit::KEY)
            };
            format!("Stopped at the spending limit: {amounts}. {change}")
        };
        self.spend_run().stopped = Some(said.clone());
        Err(said)
    }
}
