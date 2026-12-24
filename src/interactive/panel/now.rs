//! Section 1: what needs the user, what is running, and where this session stands.

use super::view::{Item, Line, Tone, dim, head, plain};
use super::{Act, Action, Ctx, Section};
use crate::tasks_loop::TodoStatus;

pub(super) fn items(ctx: &Ctx) -> Vec<Item> {
    let mut items = Vec::new();
    let src = ctx.src;
    let mut need = |id: &str, title: String, note: (Tone, String), actions: Vec<Action>| {
        items.push(Item { id: id.to_owned(), group: "Needs you", mark: (Tone::Warn, "●"), title, note, actions });
    };
    for (id, question) in &ctx.waiting {
        need(&format!("ask:{id}"), question.clone(), (Tone::Warn, "waiting".into()), vec![Action::new("Enter", "answer", Act::Answer)]);
    }
    if src.policy.broken.is_some() {
        need("broken", "permissions.json is broken".into(), (Tone::Bad, "tools blocked".into()), vec![Action::go("open", Section::Permissions, "broken")]);
    }
    for server in src.mcp.iter().filter(|s| s.needs_attention()) {
        need(
            &format!("mcp:{}", server.name),
            format!("MCP server {}", server.name),
            (if server.error.is_some() { Tone::Bad } else { Tone::Warn }, server.state.into()),
            vec![Action::go("open", Section::Mcp, &server.name)],
        );
    }

    let mut running = |id: String, mark: (Tone, &'static str), title: String, note: (Tone, String), actions: Vec<Action>| {
        items.push(Item { id, group: "Running", mark, title, note, actions });
    };
    if let Some(goal) = src.goal.lock().unwrap().as_ref() {
        running(
            "goal".into(),
            (Tone::Good, "◎"),
            format!("Goal: {}", first(&goal.objective)),
            (Tone::Dim, format!("step {} of {}", goal.continuations_used + 1, goal.max_continuations + 1)),
            vec![Action::open("read"), Action::new("X", "clear goal", Act::ClearGoal).ask("Clear this goal?", "Typo stops following up on it. The current turn finishes.", "clear")],
        );
    }
    let todos = src.todos.lock().unwrap();
    let done = todos.items.iter().filter(|t| t.status == TodoStatus::Done).count();
    if done < todos.items.len() {
        running(
            "todos".into(),
            (Tone::Good, "≡"),
            "Task list".into(),
            (Tone::Dim, format!("{done} of {} done", todos.items.len())),
            vec![Action::open("read")],
        );
    }
    drop(todos);
    let counts = crate::interactive::tasks::Counts::of(&src.subagents.snapshot().records);
    if counts.working > 0 {
        let noun = if counts.working == 1 { "agent" } else { "agents" };
        running(
            "agents".into(),
            (Tone::Warn, "●"),
            format!("{} {noun}", counts.working),
            (Tone::Warn, "working".into()),
            vec![Action::go("watch", Section::Agents, "")],
        );
    }
    for shell in crate::background_shells::manager().list().into_iter().filter(|s| s.status.is_running()) {
        running(
            format!("shell:{}", shell.id),
            (Tone::Good, "$"),
            first(&shell.command),
            (Tone::Dim, crate::background_shells::format_runtime(shell.elapsed())),
            vec![
                Action::open("output"),
                Action::new("X", "stop", Act::StopShell(shell.id.clone())).ask("Stop this command?", &first(&shell.command), "stop"),
            ],
        );
    }
    let ran = !items.iter().any(|i| i.group == "Running");
    for shell in crate::background_shells::manager().list().into_iter().filter(|s| !s.status.is_running()) {
        items.push(Item {
            id: format!("shell:{}", shell.id),
            group: "Ended",
            mark: (Tone::Dim, "$"),
            title: first(&shell.command),
            note: (Tone::Dim, shell.status.label()),
            actions: vec![Action::open("output")],
        });
    }
    if ran {
        let title = if src.busy() { "Typo is answering" } else { "Nothing is running" };
        // Above the ended commands, so "Running" keeps its place.
        let at = items.iter().position(|i| i.group == "Ended").unwrap_or(items.len());
        items.insert(at, Item {
            id: "idle".into(),
            group: "Running",
            mark: if src.busy() { (Tone::Good, "●") } else { (Tone::Dim, "○") },
            title: title.into(),
            ..Item::default()
        });
    }

    let mut here = |id: &str, title: &str, note: (Tone, String), action: Action| {
        items.push(Item { id: id.into(), group: "This session", mark: (Tone::Dim, "·"), title: title.into(), note, actions: vec![action] });
    };
    let changes = match &ctx.git.status {
        Some(Ok(s)) if s.files.is_empty() => (Tone::Dim, "no changes".to_owned()),
        Some(Ok(s)) => (Tone::Plain, match s.files.len() + s.more {
            1 => "1 file not committed".to_owned(),
            n => format!("{n} files not committed"),
        }),
        Some(Err(_)) => (Tone::Dim, "no git here".to_owned()),
        None => (Tone::Dim, "…".to_owned()),
    };
    here("changes", "Git changes", changes, Action::go("open", Section::Changes, ""));
    here(
        "permissions",
        "Permissions",
        (Tone::Plain, super::permissions::sentence(src.policy.mode).to_owned()),
        Action::go("open", Section::Permissions, src.policy.mode.as_str()),
    );
    here("cost", "Cost", (Tone::Plain, dollars(src.cost.total + agents_cost(ctx))), Action::open("by model"));
    items
}

pub(super) fn detail(ctx: &Ctx, id: &str) -> Vec<Line> {
    let src = ctx.src;
    match id.split_once(':').unwrap_or((id, "")) {
        ("ask", _) => vec![plain("It is waiting for your answer. Answering shows exactly what it wants to do, and lets you allow or deny it.")],
        ("mcp", name) => super::mcp::detail(ctx, name),
        ("broken", _) => vec![(Tone::Bad, src.policy.broken.clone().unwrap_or_default())],
        ("goal", _) => src.goal.lock().unwrap().as_ref().map_or_else(Vec::new, |g| vec![plain(g.objective.clone())]),
        ("todos", _) => src
            .todos
            .lock()
            .unwrap()
            .items
            .iter()
            .map(|t| match t.status {
                TodoStatus::Done => (Tone::Dim, format!("✓ {}", t.title)),
                TodoStatus::InProgress => (Tone::Good, format!("● {}", t.title)),
                TodoStatus::Blocked => (Tone::Warn, format!("! {} (blocked)", t.title)),
                TodoStatus::Pending => (Tone::Plain, format!("○ {}", t.title)),
            })
            .collect(),
        ("shell", id) => match crate::background_shells::manager().get(id) {
            Some(shell) => {
                let mut lines = vec![dim(shell.cwd.display().to_string()), head(format!("$ {}", shell.command)), plain("")];
                if shell.output_lines.is_empty() {
                    lines.push(dim("No output yet."));
                }
                // The newest output first is what people look for; the rest scrolls.
                let skip = shell.output_lines.len().saturating_sub(300);
                lines.extend(shell.output_lines.into_iter().skip(skip).map(plain));
                lines
            }
            None => vec![dim("It has ended.")],
        },
        ("agents", _) => vec![plain("Watch what each agent does, send it a message, or stop it.")],
        ("idle", _) if src.busy() => vec![plain("Its answer appears in the chat.")],
        ("idle", _) => vec![plain("Ask for something in the chat. Agents, background commands and goals show up here while they run.")],
        ("changes", _) => match &ctx.git.status {
            Some(Ok(s)) => {
                let mut lines = vec![dim(s.branch.clone())];
                lines.extend(s.files.iter().take(40).map(|f| plain(f.path.clone())));
                lines
            }
            Some(Err(e)) => vec![dim(e.clone())],
            None => vec![dim("Reading…")],
        },
        ("permissions", _) => vec![plain("What Typo may do without asking you first.")],
        ("cost", _) => {
            let mut models = src.cost.models.clone();
            let agents = agents_cost(ctx);
            if agents > 0.0 {
                match models.iter_mut().find(|m| m.0 == super::source::AGENTS) {
                    Some(line) => line.2 += agents,
                    None => models.push((super::source::AGENTS.to_owned(), 0, agents)),
                }
            }
            let mut lines: Vec<Line> = models
                .iter()
                .map(|(name, tokens, cost)| {
                    let tokens = if *tokens > 0 { format!("  {} tokens", crate::usage::format_tokens(*tokens)) } else { String::new() };
                    plain(format!("{}  {name}{tokens}", dollars(*cost)))
                })
                .collect();
            if lines.is_empty() {
                lines.push(dim("Nothing spent yet."));
            }
            lines
        }
        _ => Vec::new(),
    }
}

/// Spent by agents and not yet written to the session.
fn agents_cost(ctx: &Ctx) -> f64 {
    ctx.src.subagents.uncounted_usage(false).and_then(|u| u["cost"]["total"].as_f64()).unwrap_or(0.0)
}

pub(super) fn first(text: &str) -> String {
    text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_owned()
}

fn dollars(cost: f64) -> String {
    crate::usage::money(cost)
}
