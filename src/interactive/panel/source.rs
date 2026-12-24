//! What the panel reads: handles that stay live, and facts copied from the agent.
//! While a turn runs the agent is busy, so the copies are from when the turn started.

use super::view::Line;
use crate::agent::Agent;
use crate::permissions::PermissionPolicy;
use crate::tasks_loop::{CronScheduler, GoalState, TodoList};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub(crate) struct Skill {
    pub name: String,
    pub description: String,
    pub path: String,
    pub group: &'static str,
}

/// The one Cost line for everything the chat's own model did not spend.
pub(crate) const AGENTS: &str = "agents, tools and summaries";

#[derive(Clone, Default)]
pub(crate) struct Cost {
    pub total: f64,
    /// Model, tokens, dollars; the most expensive first.
    pub models: Vec<(String, u64, f64)>,
}

impl Cost {
    pub(crate) fn of(entries: &[json::JsonValue]) -> Self {
        let report = crate::usage::Report::from_entries(entries, |_, _| 0.0);
        let mut models: Vec<(String, u64, f64)> = Vec::new();
        // What agents spent is recorded in two places; a person reads one line.
        let mut agents = (AGENTS.to_owned(), 0, 0.0);
        for m in report.models {
            if matches!(m.name.as_str(), "Tools/summaries" | "typo/subagents") {
                agents.1 += m.tokens;
                agents.2 += m.cost;
            } else {
                models.push((m.name, m.tokens, m.cost));
            }
        }
        if agents.1 > 0 || agents.2 > 0.0 {
            models.push(agents);
        }
        Self { total: models.iter().map(|m| m.2).sum(), models }
    }
}

#[derive(Clone)]
pub(crate) struct Source {
    pub subagents: Arc<crate::subagent::SubagentManager>,
    pub todos: Arc<Mutex<TodoList>>,
    pub goal: Arc<Mutex<Option<GoalState>>>,
    pub crons: Arc<Mutex<CronScheduler>>,
    pub cwd: PathBuf,
    pub mcp: Vec<crate::mcp::ServerView>,
    pub mcp_errors: Vec<String>,
    pub skills: Vec<Skill>,
    pub skill_problems: Vec<(String, String)>,
    pub policy: PermissionPolicy,
    pub trusted: bool,
    pub cost: Cost,
    /// Set while a turn runs; true once it ended.
    pub turn: Option<Arc<AtomicBool>>,
    /// The chat holds an unsent message, which a due `/loop` prompt waits for.
    pub drafting: bool,
}

impl Source {
    pub(crate) fn from_agent(agent: &Agent) -> Self {
        let skills = &agent.prompt_resources.skills;
        let (mcp, mcp_errors) = agent.mcp_view();
        Self {
            subagents: agent.subagents.clone(),
            todos: agent.todos.clone(),
            goal: agent.goal.clone(),
            crons: agent.crons.clone(),
            cwd: agent.settings.shell.cwd.clone(),
            mcp,
            mcp_errors,
            skills: skills.metadata().iter().map(skill).collect(),
            skill_problems: skills
                .diagnostics()
                .iter()
                .map(|d| (d.message.clone(), d.path.display().to_string()))
                .collect(),
            policy: agent.permissions.clone(),
            trusted: agent.prompt_resources.trusted,
            cost: Cost::default(),
            turn: None,
            drafting: false,
        }
    }

    pub(crate) fn busy(&self) -> bool {
        self.turn.is_some()
    }

    /// The turn ended, or between turns a `/loop` prompt is due. Both wait for the panel.
    pub(crate) fn must_leave(&self) -> bool {
        match &self.turn {
            Some(done) => done.load(Ordering::SeqCst),
            None => !self.drafting && self.crons.lock().unwrap().has_due(crate::session::millis()),
        }
    }

    /// Said where copied facts may be behind.
    pub(crate) fn as_of(&self) -> Option<Line> {
        self.busy().then(|| super::view::dim("A change made here applies after the current reply finishes."))
    }
}

fn skill(meta: &json::JsonValue) -> Skill {
    let text = |key: &str| meta[key].as_str().unwrap_or_default().to_owned();
    let info = &meta["sourceInfo"];
    Skill {
        name: text("name"),
        description: text("description"),
        path: text("filePath"),
        group: if info["origin"] == "package" {
            "From packages"
        } else {
            match info["scope"].as_str() {
                Some("project") => "This project",
                Some("user") => "Yours",
                _ => "This session",
            }
        },
    }
}
