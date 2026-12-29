//! Section 8: what this session used, and what it cost.

use super::view::{Item, Line, Tone, dim, head, plain};
use super::{Action, Ctx};
use crate::usage::{format_count, format_tokens, money};

const BAR: usize = 24;

/// `████████░░░░░░░░  33%`
fn bar(part: f64, whole: f64) -> String {
    let share = if whole > 0.0 { (part / whole).clamp(0.0, 1.0) } else { 0.0 };
    // A small share still shows.
    let on = if share > 0.0 { ((share * BAR as f64).round() as usize).max(1) } else { 0 };
    format!("{}{}  {:>3.0}%", "█".repeat(on), "░".repeat(BAR - on), share * 100.0)
}

/// Model, tokens, dollars and whether its price is known; running agents included.
fn models(ctx: &Ctx) -> Vec<(String, u64, f64, bool)> {
    let mut models = ctx.src.cost.models.clone();
    let agents = super::now::agents_cost(ctx);
    if agents > 0.0 {
        match models.iter_mut().find(|m| m.0 == super::source::AGENTS) {
            Some(line) => line.2 += agents,
            None => models.push((super::source::AGENTS.to_owned(), 0, agents)),
        }
    }
    models
        .into_iter()
        .map(|(name, tokens, cost)| {
            let known = cost > 0.0 || tokens == 0 || !crate::footer::price_unknown(&name);
            (name, tokens, cost, known)
        })
        .collect()
}

fn price(cost: f64, known: bool) -> String {
    if known { money(cost) } else { "price not known".to_owned() }
}

pub(super) fn total(ctx: &Ctx) -> String {
    let cost = ctx.src.cost.total + super::now::agents_cost(ctx);
    let unknown = models(ctx).iter().any(|m| !m.3);
    match (unknown, cost > 0.0) {
        (true, true) => format!("{} + unknown", money(cost)),
        (true, false) => "price not known".to_owned(),
        _ => money(cost),
    }
}

fn count(ctx: &Ctx, key: &str) -> u64 {
    ctx.src.cost.stats[key].as_u64().unwrap_or(0)
}

/// Read from the cache, new input, written answers.
fn tokens(ctx: &Ctx) -> (u64, u64, u64) {
    let n = |key: &str| ctx.src.cost.stats["tokens"][key].as_u64().unwrap_or(0);
    (n("cacheRead"), n("input").saturating_add(n("cacheWrite")), n("output"))
}

fn plan_name(provider: &str) -> &'static str {
    if provider == crate::plan_usage::CODEX { "Codex" } else { "Claude" }
}

pub(super) fn items(ctx: &Ctx) -> Vec<Item> {
    let row = |id: &str, group: &'static str, title: &str, note: String| Item {
        id: id.to_owned(),
        group: group.into(),
        mark: (Tone::Dim, "·"),
        title: title.to_owned(),
        note: (Tone::Plain, note),
        actions: vec![Action::open("open")], meter: None
    };
    let (cached, new, output) = tokens(ctx);
    let mut items = vec![
        row("cost", "This session", "Cost", total(ctx)),
        row("tokens", "This session", "Tokens", format_tokens(cached.saturating_add(new).saturating_add(output))),
        row("messages", "This session", "Messages", format_count(count(ctx, "userMessages") + count(ctx, "assistantMessages"))),
        row("session", "This session", "Session", ctx.src.cost.name.clone().unwrap_or_else(|| "not named".to_owned())),
    ];
    items.extend(models(ctx).into_iter().map(|(name, _, cost, known)| row(&format!("model:{name}"), "By model", &name, price(cost, known))));
    items.extend(crate::plan_usage::all().into_iter().map(|(provider, plan)| row(&format!("plan:{provider}"), "Subscriptions", plan_name(provider), crate::plan_usage::short(&plan))));
    if let Some(credits) = &ctx.credits {
        let note = match credits {
            None => "reading…",
            Some(Ok(Some(_))) => "signed in",
            Some(Ok(None)) => "not signed in",
            Some(Err(_)) => "not available",
        };
        items.push(row("credits", "FreePi", "Credits", note.to_owned()));
    }
    items
}

pub(super) fn detail(ctx: &Ctx, id: &str) -> Vec<Line> {
    let (cached, new, output) = tokens(ctx);
    let input = cached.saturating_add(new);
    let all = input.saturating_add(output) as f64;
    match id {
        "cost" => {
            let models = models(ctx);
            if models.is_empty() {
                return vec![dim("Nothing spent yet.")];
            }
            let spent: f64 = models.iter().map(|m| m.2).sum();
            let used: u64 = models.iter().map(|m| m.1).sum();
            let mut lines = vec![dim(if spent > 0.0 { "Share of the cost" } else { "Share of the tokens" }), plain("")];
            for (name, tokens, cost, known) in &models {
                lines.push(head(name.clone()));
                lines.push((Tone::Good, if spent > 0.0 { bar(*cost, spent) } else { bar(*tokens as f64, used as f64) }));
                let tokens = if *tokens > 0 { format!(" · {} tokens", format_tokens(*tokens)) } else { String::new() };
                lines.extend([dim(format!("{}{tokens}", price(*cost, *known))), plain("")]);
            }
            let missed = &ctx.src.cost;
            if missed.misses > 0 {
                let times = if missed.misses == 1 { "once".to_owned() } else { format!("{} times", missed.misses) };
                let cost = if missed.missed_cost >= 0.0001 { format!(", {}", money(missed.missed_cost)) } else { String::new() };
                lines.extend([
                    (Tone::Warn, format!("The provider's cache was missed {times}: {} tokens{cost}", format_count(missed.missed_tokens))),
                    dim("Those tokens were charged again at the full price."),
                ]);
            }
            lines
        }
        "tokens" => {
            let written = ctx.src.cost.stats["tokens"]["cacheWrite"].as_u64().unwrap_or(0);
            let mut lines = Vec::new();
            for (name, n, about) in [
                ("Read from the cache", cached, "Sent before, so providers charge less for it."),
                ("New input", new, "Your messages, files and tool results the model had not seen."),
                ("Output", output, "What the model wrote, thinking included."),
            ] {
                lines.extend([head(format!("{name}  {}", format_count(n))), (Tone::Good, bar(n as f64, all)), dim(about), plain("")]);
            }
            if written > 0 {
                lines.push(dim(format!("{} of the new input was kept in the cache for later.", format_count(written))));
            }
            lines
        }
        "messages" => vec![
            plain(format!("From you      {}", format_count(count(ctx, "userMessages")))),
            plain(format!("From Typo     {}", format_count(count(ctx, "assistantMessages")))),
            plain(format!("Tool calls    {}", format_count(count(ctx, "toolCalls")))),
            plain(format!("Tool results  {}", format_count(count(ctx, "toolResults")))),
            plain(""),
            dim("Each step in which Typo uses a tool counts as a message."),
        ],
        "session" => {
            let file = ctx.src.cost.stats["sessionFile"].as_str().map_or_else(|| "Not saved".to_owned(), |f| crate::interactive::startup::display_path(f.as_ref()));
            vec![
                head("File"),
                plain(file),
                plain(""),
                head("ID"),
                plain(ctx.src.cost.stats["sessionId"].as_str().unwrap_or("").to_owned()),
                plain(""),
                dim("/name gives it a name, /resume opens an earlier one."),
            ]
        }
        "credits" => match &ctx.credits {
            Some(Some(Ok(Some(report)))) => crate::interactive::strip_ansi_and_controls(report, true).lines().map(plain).collect(),
            Some(Some(Ok(None))) => vec![plain("Run /login to see your FreePi credits.")],
            Some(Some(Err(why))) => vec![(Tone::Warn, why.clone())],
            _ => vec![dim("Reading…")],
        },
        _ if id.starts_with("plan:") => {
            let Some((_, plan)) = crate::plan_usage::all().into_iter().find(|(name, _)| Some(*name) == id.strip_prefix("plan:")) else { return Vec::new() };
            let mut lines = Vec::new();
            for window in &plan.windows {
                let used = window.percent();
                let tone = if used >= 90.0 { Tone::Warn } else { Tone::Good };
                lines.extend([head(window.name()), (tone, bar(used, 100.0)), dim(window.resets_text()), plain("")]);
            }
            if plan.reset_credits > 0 {
                let times = if plan.reset_credits == 1 { "once".to_owned() } else { format!("{} times", plan.reset_credits) };
                lines.push(plain(format!("You can reset these limits early {times}, in Codex with /usage.")));
            }
            lines
        }
        _ => {
            let models = models(ctx);
            let Some((_, tokens, cost, known)) = models.iter().find(|m| Some(m.0.as_str()) == id.strip_prefix("model:")) else { return Vec::new() };
            let (spent, used): (f64, u64) = (models.iter().map(|m| m.2).sum(), models.iter().map(|m| m.1).sum());
            vec![
                head(format!("Cost  {}", price(*cost, *known))),
                (Tone::Good, bar(*cost, spent)),
                plain(""),
                head(format!("Tokens  {}", format_count(*tokens))),
                (Tone::Good, bar(*tokens as f64, used as f64)),
            ]
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_bar_shows_small_shares_and_never_overflows() {
        assert!(super::bar(0.0, 0.0).ends_with("  0%") && !super::bar(0.0, 5.0).contains('█'));
        assert_eq!(super::bar(1.0, 1000.0).matches('█').count(), 1);
        assert_eq!(super::bar(9.0, 3.0).matches('█').count(), super::BAR);
    }
}
