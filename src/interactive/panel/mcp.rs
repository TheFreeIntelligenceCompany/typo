//! Section 5: MCP servers. Every action is a `/mcp` command.

use super::view::{Item, Line, Tone, dim, head, plain};
use super::{Act, Action, Ctx};
use crate::mcp::ServerView;

fn command(key: &'static str, label: &str, what: &str, server: &ServerView) -> Action {
    Action::new(key, label, Act::Command(format!("/mcp {what} {}", server.name)))
}

pub(super) fn items(ctx: &Ctx) -> Vec<Item> {
    let mut items: Vec<Item> = ctx
        .src
        .mcp
        .iter()
        .map(|s| {
            let mut actions = vec![Action::open("open")];
            if s.disabled {
                actions.push(command("Space", "turn on", "enable", s));
            } else {
                if s.can_sign_in {
                    // The fix for a server that waits for it is one key away.
                    actions[0] = command("Enter", "sign in", "login", s);
                } else if s.can_sign_out {
                    actions.push(command("O", "sign out", "logout", s));
                }
                actions.push(command("R", "reconnect", "reconnect", s));
                actions.push(command("Space", "turn off", "disable", s));
            }
            let (tone, mark) = match () {
                () if s.disabled => (Tone::Dim, "○"),
                () if s.error.is_some() => (Tone::Bad, "!"),
                () if s.connected => (Tone::Good, "●"),
                () => (Tone::Warn, "●"),
            };
            let tools = if s.connected { format!(" · {} {}", s.tools.len(), if s.tools.len() == 1 { "tool" } else { "tools" }) } else { String::new() };
            Item { id: s.name.clone(), group: "MCP servers".into(), mark: (tone, mark), title: s.name.clone(), note: (tone, format!("{}{tools}", s.state)), actions, meter: None }
        })
        .collect();
    items.extend(ctx.src.mcp_errors.iter().enumerate().map(|(i, e)| Item {
        id: format!("error:{i}"),
        group: "Problems".into(),
        mark: (Tone::Bad, "!"),
        title: e.rsplit('/').next().unwrap_or(e).to_owned(),
        actions: vec![Action::open("open")],
        ..Item::default()
    }));
    items
}

pub(super) fn detail(ctx: &Ctx, id: &str) -> Vec<Line> {
    if let Some(error) = id.strip_prefix("error:").and_then(|i| ctx.src.mcp_errors.get(i.parse::<usize>().ok()?)) {
        return vec![(Tone::Bad, error.clone())];
    }
    let Some(s) = ctx.src.mcp.iter().find(|s| s.name == id) else { return Vec::new() };
    let mut lines = vec![dim(format!("Runs {}", s.runs)), dim(format!("Set in {}", crate::interactive::startup::display_path(s.source.as_ref())))];
    if let Some(error) = &s.error {
        lines.extend([plain(""), head("Error")]);
        lines.extend(error.lines().map(|l| (Tone::Bad, l.to_owned())));
    } else if s.can_sign_in {
        lines.extend([plain(""), plain("Signing in opens your browser. Esc cancels it.")]);
    } else if s.disabled {
        lines.extend([plain(""), plain("Turned off. Typo does not start it or see its tools.")]);
    }
    if s.connected {
        lines.extend([plain(""), head("Tools")]);
        lines.extend(s.tools.iter().map(|t| plain(format!("  {t}"))));
        if s.tools.is_empty() {
            lines.push(dim("  It offers no tools."));
        }
    }
    lines
}

pub(super) fn empty(ctx: &Ctx) -> Vec<Line> {
    let mut lines = vec![
        plain("No MCP servers yet."),
        plain(""),
        dim("They give Typo more tools, such as a browser or an issue tracker. Press N and say what to connect, or add one in the chat:"),
        plain("  /mcp add <name> <command or URL>"),
    ];
    if !ctx.src.trusted {
        lines.extend([plain(""), (Tone::Warn, "This project is not trusted, so its own servers are ignored. /trust changes that.".to_owned())]);
    }
    lines
}
