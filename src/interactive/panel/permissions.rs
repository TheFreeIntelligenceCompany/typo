//! Section 7: what Typo may do without asking. Changes are `/permissions` commands.

use super::view::{Item, Line, Tone, dim, plain};
use super::{Act, Action, Ctx};
use crate::permissions::{PermissionMode, PermissionPolicy, PermissionRule};

pub(crate) const MODES: [PermissionMode; 4] =
    [PermissionMode::Unrestricted, PermissionMode::Auto, PermissionMode::Ask, PermissionMode::ReadOnly];

fn rule_text(rule: &PermissionRule) -> String {
    let tool = if rule.tool == "*" { "any tool" } else { &rule.tool };
    match (&rule.command, &rule.path) {
        (Some(command), _) => format!("{tool}: {command}"),
        (None, Some(path)) => format!("{tool}: {path}"),
        (None, None) => tool.to_owned(),
    }
}

/// Beside a mode's name: what it means, or that this project's files choose it.
fn mode_note(policy: &PermissionPolicy, mode: PermissionMode, classifier: bool) -> String {
    if policy.project_mode == Some(mode) && mode != PermissionMode::Unrestricted {
        return "set by this project".to_owned();
    }
    mode.about(classifier).to_owned()
}

/// Why a new run here may not start in the mode that was saved.
fn project_line(policy: &PermissionPolicy) -> Option<Line> {
    let mode = policy.project_mode.filter(|mode| *mode != PermissionMode::Unrestricted)?;
    Some(plain(format!("This project's files start Typo in {} or a stricter mode, also when you saved another one.", mode.named())))
}

/// The rule lists, in the order shown.
fn rule_groups(policy: &PermissionPolicy) -> [(&'static str, (Tone, &'static str), &[PermissionRule]); 3] {
    [
        ("Never allowed", (Tone::Bad, "✗"), &policy.deny),
        ("Always asks", (Tone::Warn, "?"), &policy.ask),
        ("Always allowed", (Tone::Good, "✓"), &policy.allow),
    ]
}

/// The row shows one clipped line, so the whole rule and its reason go here.
fn rule_lines(policy: &PermissionPolicy, id: &str) -> Vec<Line> {
    let rule = id.split_once(':').and_then(|(group, at)| {
        let (_, _, rules) = rule_groups(policy).into_iter().find(|g| g.0 == group)?;
        rules.get(at.parse::<usize>().ok()?)
    });
    let Some(rule) = rule else { return Vec::new() };
    let mut lines = vec![plain(rule_text(rule))];
    lines.extend(rule.reason.iter().map(|reason| plain(format!("Reason: {reason}"))));
    lines.push(plain(""));
    lines
}

pub(super) fn items(ctx: &Ctx) -> Vec<Item> {
    let policy = &ctx.src.policy;
    let mut items = Vec::new();
    if policy.broken.is_some() {
        items.push(Item {
            id: "broken".into(),
            group: "Needs you".into(),
            mark: (Tone::Bad, "!"),
            title: "permissions.json is broken".into(),
            note: (Tone::Bad, "tools blocked".into()),
            actions: vec![Action::open("open"), Action::new("R", "read it again", Act::Command("/permissions reload".into()))], meter: None
        });
    }
    let save = Action::new("S", "keep for next time", Act::Command("/permissions save".into()));
    items.extend(MODES.map(|mode| {
        let on = mode == policy.mode;
        let mut actions = Vec::new();
        if on {
            actions.push(save.clone());
        } else {
            actions.push(Action::new("Enter", "choose", Act::Command(format!("/permissions {}", mode.as_str()))));
        }
        Item {
            id: mode.as_str().into(),
            group: "What may Typo do without asking?".into(),
            mark: if on { (Tone::Good, "✓") } else { (Tone::Dim, " ") },
            title: mode.named(),
            note: (if on { Tone::Good } else { Tone::Dim }, mode_note(policy, mode, ctx.src.classifier)),
            actions, meter: None
        }
    }));
    let mut allowed: Vec<&String> = policy.session_allowed_tools.iter().collect();
    allowed.sort();
    items.extend(allowed.into_iter().map(|tool| Item {
        id: format!("tool:{tool}"),
        group: "You allowed for this session".into(),
        mark: (Tone::Good, "✓"),
        title: tool.clone(),
        actions: vec![Action::new("X", "ask again", Act::Command(format!("/permissions forget {tool}")))],
        ..Item::default()
    }));
    for (group, mark, rules) in rule_groups(policy) {
        items.extend(rules.iter().enumerate().map(|(i, rule)| Item {
            id: format!("{group}:{i}"),
            group: group.into(),
            mark,
            title: rule_text(rule),
            note: (Tone::Dim, rule.reason.clone().unwrap_or_default()),
            actions: vec![Action::open("open"), Action::new("R", "read rules again", Act::Command("/permissions reload".into()))], meter: None
        }));
    }
    items
}

pub(super) fn detail(ctx: &Ctx, id: &str) -> Vec<Line> {
    let rules = || {
        let file = crate::resources::agent_dir().map(|d| crate::interactive::startup::display_path(&d.join("permissions.json"))).unwrap_or_default();
        let mut lines = rule_lines(&ctx.src.policy, id);
        lines.push(dim(format!("A rule from {file} or this project. Edit the file to change it.")));
        lines
    };
    let more = match id {
        "unrestricted" => "Fastest. Only your deny and ask rules and the block on credential files still apply.",
        "auto" if !ctx.src.classifier => "No classifier is connected, so Typo asks about every edit and command you have not allowed. Run typo classify --list to see the models you can connect.",
        "auto" => "A small model looks at each edit and command, and asks you when it may do harm.",
        "ask" => "You see each edit and command before it happens. Typo may answer routine questions from its own agents for you. You can allow one tool for the rest of the session.",
        "read-only" => "For questions and reviews. Typo can read and search, and nothing else.",
        "broken" => return vec![(Tone::Bad, ctx.src.policy.broken.clone().unwrap_or_default()), plain(""), plain("Every tool is blocked until it is fixed.")],
        _ if id.starts_with("tool:") => return vec![plain(if ctx.src.policy.ask.is_empty() {
            "It runs without asking until you exit Typo."
        } else {
            "It runs without asking until you exit Typo, except where a rule under Always asks matches."
        })],
        _ => return rules(),
    };
    let mut lines = vec![plain(more), plain(""), dim("A choice lasts until you exit. S on the one in use keeps it for every new session.")];
    lines.splice(1..1, project_line(&ctx.src.policy));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mode_held_by_the_project_or_without_a_classifier_says_so() {
        let mut policy = PermissionPolicy::default();
        assert!(project_line(&policy).is_none());
        assert_eq!(mode_note(&policy, PermissionMode::Auto, true), "asks if in doubt");
        assert_eq!(mode_note(&policy, PermissionMode::Auto, false), "asks: no classifier");
        policy.require_project_mode(PermissionMode::ReadOnly);
        assert_eq!(mode_note(&policy, PermissionMode::ReadOnly, true), "set by this project");
        assert!(project_line(&policy).unwrap().1.contains("start Typo in Look only (read-only)"));
    }

    #[test]
    fn a_rule_is_shown_whole_in_its_detail() {
        let reason = "never wipe folders from here, it destroys work";
        let policy = PermissionPolicy {
            deny: vec![PermissionRule {
                tool: "bash".into(),
                command: Some("rm -rf *".into()),
                path: None,
                reason: Some(reason.into()),
            }],
            ..PermissionPolicy::default()
        };
        let text: Vec<String> = rule_lines(&policy, "Never allowed:0").into_iter().map(|l| l.1).collect();
        assert_eq!(text[..2], ["bash: rm -rf *".to_owned(), format!("Reason: {reason}")]);
        assert!(rule_lines(&policy, "Always asks:0").is_empty());
    }
}
