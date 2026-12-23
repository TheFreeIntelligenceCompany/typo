//! Section 7: what Typo may do without asking. Changes are `/permissions` commands.

use super::view::{Item, Line, Tone, dim, plain};
use super::{Act, Action, Ctx};
use crate::permissions::{PermissionMode, PermissionRule};

pub(crate) const MODES: [PermissionMode; 4] =
    [PermissionMode::Unrestricted, PermissionMode::Auto, PermissionMode::Ask, PermissionMode::ReadOnly];

/// The mode in plain words, everywhere the same.
pub(crate) fn sentence(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Unrestricted => "Run everything without asking",
        PermissionMode::Ask => "Ask before edits and commands",
        PermissionMode::Auto => "Ask only when it looks risky",
        PermissionMode::ReadOnly => "Look only: no edits, no commands",
    }
}

fn rule_text(rule: &PermissionRule) -> String {
    let tool = if rule.tool == "*" { "any tool" } else { &rule.tool };
    match (&rule.command, &rule.path) {
        (Some(command), _) => format!("{tool}: {command}"),
        (None, Some(path)) => format!("{tool}: {path}"),
        (None, None) => tool.to_owned(),
    }
}

pub(super) fn items(ctx: &Ctx) -> Vec<Item> {
    let policy = &ctx.src.policy;
    let mut items = Vec::new();
    if policy.broken.is_some() {
        items.push(Item {
            id: "broken".into(),
            group: "Needs you",
            mark: (Tone::Bad, "!"),
            title: "permissions.json is broken".into(),
            note: (Tone::Bad, "tools blocked".into()),
            actions: vec![Action::open("read"), Action::new("R", "read it again", Act::Command("/permissions reload".into()))],
        });
    }
    let save = Action::new("S", "keep for next time", Act::Command("/permissions save".into()));
    items.extend(MODES.map(|mode| {
        let on = mode == policy.mode;
        let mut actions = Vec::new();
        if on {
            actions.push(save.clone());
        } else {
            actions.push(Action::new("Enter", "use this", Act::Command(format!("/permissions {}", mode.as_str()))));
        }
        Item {
            id: mode.as_str().into(),
            group: "What may Typo do without asking?",
            mark: if on { (Tone::Good, "●") } else { (Tone::Dim, "○") },
            title: sentence(mode).into(),
            note: if on { (Tone::Good, "on".into()) } else { (Tone::Dim, String::new()) },
            actions,
        }
    }));
    let mut allowed: Vec<&String> = policy.session_allowed_tools.iter().collect();
    allowed.sort();
    items.extend(allowed.into_iter().map(|tool| Item {
        id: format!("tool:{tool}"),
        group: "You allowed for this session",
        mark: (Tone::Good, "✓"),
        title: tool.clone(),
        actions: vec![Action::new("X", "ask again", Act::Command(format!("/permissions forget {tool}")))],
        ..Item::default()
    }));
    for (group, mark, rules) in [
        ("Never allowed", (Tone::Bad, "✗"), &policy.deny),
        ("Always asks", (Tone::Warn, "?"), &policy.ask),
        ("Always allowed", (Tone::Good, "✓"), &policy.allow),
    ] {
        items.extend(rules.iter().enumerate().map(|(i, rule)| Item {
            id: format!("{group}:{i}"),
            group,
            mark,
            title: rule_text(rule),
            note: (Tone::Dim, rule.reason.clone().unwrap_or_default()),
            actions: vec![Action::new("R", "read rules again", Act::Command("/permissions reload".into()))],
        }));
    }
    items
}

pub(super) fn detail(ctx: &Ctx, id: &str) -> Vec<Line> {
    let rules = || {
        let file = crate::resources::agent_dir().map(|d| crate::interactive::startup::display_path(&d.join("permissions.json"))).unwrap_or_default();
        vec![plain(format!("A rule from {file} or this project. Edit the file to change it."))]
    };
    let more = match id {
        "unrestricted" => "Fastest. Only your deny rules and the block on credential files still apply.",
        "auto" => "A small model looks at each edit and command, and asks you when it may do harm.",
        "ask" => "You see each edit and command before it happens. You can allow one tool for the rest of the session.",
        "read-only" => "For questions and reviews. Typo can read and search, and nothing else.",
        "broken" => return vec![(Tone::Bad, ctx.src.policy.broken.clone().unwrap_or_default()), plain(""), plain("Every tool is blocked until it is fixed.")],
        _ if id.starts_with("tool:") => return vec![plain("It runs without asking until you exit Typo.")],
        _ => return rules(),
    };
    let mut lines = vec![plain(more), plain(""), dim("A choice lasts until you exit. S on the one in use keeps it for every new session.")];
    lines.extend(ctx.src.as_of());
    lines
}
