//! Section 8: what this session used, and what it cost.

use super::view::{Item, Line, Tone, dim, head, plain};
use super::{Action, Ctx};
use crate::usage::{format_count, format_tokens, money};

const BAR: usize = 24;

/// `━━━━━━━━────────────────   33%`: the same hairline as `/provider`.
fn bar(part: f64, whole: f64) -> String {
    let share = if whole > 0.0 { (part / whole).clamp(0.0, 1.0) } else { 0.0 };
    format!("{}  {:>3.0}%", crate::balance::meter(share * 100.0, BAR), share * 100.0)
}

/// Muted while healthy, warning under 25% left, error under 10%.
pub(crate) fn tone(left: f64) -> Tone {
    match crate::balance::level(left) {
        crate::balance::Level::Healthy => Tone::Dim,
        crate::balance::Level::Low => Tone::Warn,
        crate::balance::Level::Critical => Tone::Bad,
    }
}

/// `76% left`, `under 1% left`, `used up`: never a bare number, which does not say of what.
fn left_words(left: f64) -> String {
    match left {
        l if l <= 0.0 => "used up".to_owned(),
        l if l < 1.0 => "under 1% left".to_owned(),
        l if l > 99.0 && l < 100.0 => "over 99% left".to_owned(),
        l => format!("{l:.0}% left"),
    }
}

/// A subscription's limits as `/provider` shows them: name and what is left, the
/// hairline, then when it runs out or comes back.
/// `grow` is how far the hairlines have grown in, from 0 to 1.
pub(crate) fn plan_lines(plan: &crate::plan_usage::Plan, width: usize, now: u64, offset: i64, grow: f64) -> Vec<Line> {
    let mut lines = Vec::new();
    for window in &plan.windows {
        let left = crate::balance::left(window, now);
        let tone = tone(left);
        let value = left_words(left);
        let name = window.name();
        let pad = width.saturating_sub(crate::width::visible_width(&name) + value.len()).max(2);
        let back = (window.resets > now).then_some(window.resets);
        let (when, about) = (|at| crate::balance::when(at, now, offset), |at| crate::balance::about(at, now, offset));
        let when = match (crate::balance::runs_out(window, now), back) {
            (Some(out), Some(back)) => format!("Runs out around {}, back {}", about(out), when(back)),
            (None, Some(back)) if left >= 100.0 => format!("Full until {}", about(back)),
            (None, Some(back)) => format!("Back to full {}", when(back)),
            _ if window.resets > 0 => "Back to full now".to_owned(),
            _ => "Reset time not given".to_owned(),
        };
        lines.extend([plain(format!("{name}{}{value}", " ".repeat(pad))), (tone, crate::balance::meter(left * grow, width)), dim(when), plain("")]);
    }
    if plan.reset_credits > 0 {
        let times = if plan.reset_credits == 1 { "once".to_owned() } else { format!("{} times", plan.reset_credits) };
        lines.push(plain(format!("You can reset these limits early {times}, in Codex with /usage.")));
    }
    lines
}

/// The list row of a subscription: its tightest limit, and when a used up one is back.
pub(crate) fn plan_row(plan: &crate::plan_usage::Plan, now: u64, offset: i64) -> Option<(f64, String, Tone)> {
    let window = crate::balance::tightest(&plan.windows, now)?;
    let left = crate::balance::left(window, now);
    let words = match left {
        l if l <= 0.0 && window.resets > now => format!("used up until {}", crate::balance::about(window.resets, now, offset)),
        l => left_words(l),
    };
    Some((left, words, tone(left)))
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

/// The title of a figures key (`provider` or `provider#account`): the provider, and the
/// account's saved name when it has several. None for an account that is no longer saved.
fn plan_name(key: &str) -> Option<String> {
    let dir = crate::resources::agent_dir().ok();
    plan_title(key, |provider| dir.as_ref().map(|dir| crate::accounts::of_provider(dir, provider)))
}

fn plan_title(key: &str, accounts_of: impl Fn(&str) -> Option<crate::accounts::Accounts>) -> Option<String> {
    let (provider, id) = key.split_once('#').unwrap_or((key, crate::accounts::FIRST));
    let label = match provider {
        crate::plan_usage::CODEX => "Codex",
        crate::claude_code::PROVIDER => "Claude",
        other => other,
    };
    match accounts_of(provider).filter(|_| crate::accounts::several(provider)) {
        Some(accounts) => accounts.list.iter().any(|a| a.id == id).then(|| crate::accounts::label(label, &accounts, id)),
        None => Some(label.to_owned()),
    }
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
    let now = crate::session::millis() / 1000;
    items.extend(crate::plan_usage::all().into_iter().filter_map(|(provider, plan)| {
        let (left, value, tone) = plan_row(&plan, now, crate::session::local_utc_offset_ms().unwrap_or(0))?;
        let title = plan_name(&provider)?;
        Some(Item { note: (tone, value), meter: Some(left), ..row(&format!("plan:{provider}"), "Subscriptions", &title, String::new()) })
    }));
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
                lines.push((Tone::Dim, if spent > 0.0 { bar(*cost, spent) } else { bar(*tokens as f64, used as f64) }));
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
                lines.extend([head(format!("{name}  {}", format_count(n))), (Tone::Dim, bar(n as f64, all)), dim(about), plain("")]);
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
            let Some((_, plan)) = crate::plan_usage::all().into_iter().find(|(name, _)| Some(name.as_str()) == id.strip_prefix("plan:")) else { return Vec::new() };
            plan_lines(&plan, 46, crate::session::millis() / 1000, crate::session::local_utc_offset_ms().unwrap_or(0), 1.0)
        }
        _ => {
            let models = models(ctx);
            let Some((_, tokens, cost, known)) = models.iter().find(|m| Some(m.0.as_str()) == id.strip_prefix("model:")) else { return Vec::new() };
            let (spent, used): (f64, u64) = (models.iter().map(|m| m.2).sum(), models.iter().map(|m| m.1).sum());
            vec![
                head(format!("Cost  {}", price(*cost, *known))),
                (Tone::Dim, bar(*cost, spent)),
                plain(""),
                head(format!("Tokens  {}", format_count(*tokens))),
                (Tone::Dim, bar(*tokens as f64, used as f64)),
            ]
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_bar_shows_small_shares_and_never_overflows() {
        assert!(super::bar(0.0, 0.0).ends_with("  0%") && !super::bar(0.0, 5.0).contains('━'));
        assert_eq!(super::bar(1.0, 1000.0).matches('━').count(), 1);
        assert_eq!(super::bar(9.0, 3.0).matches('━').count(), super::BAR);
        assert!(!super::bar(1.0, 2.0).contains('█'));
    }

    #[test]
    fn plans_show_what_is_left_in_quiet_colours() {
        use super::Tone;
        let window = |minutes, used, resets| crate::plan_usage::Window { key: (minutes, String::new()), used, resets };
        let plan = crate::plan_usage::Plan { windows: vec![window(300, 91.0, 28_000), window(10_080, 40.0, 0)], reset_credits: 0 };
        assert_eq!(super::plan_row(&plan, 19_000, 0), Some((9.0, "9% left".to_owned(), Tone::Bad)));
        let row = |used, resets| super::plan_row(&crate::plan_usage::Plan { windows: vec![window(300, used, resets)], reset_credits: 0 }, 0, 0).unwrap().1;
        assert_eq!(row(100.0, 10 * 86_400), "used up until January 11");
        assert_eq!(row(100.0, 0), "used up");
        assert_eq!(row(99.7, 0), "under 1% left");
        let lines = super::plan_lines(&plan, 40, 19_000, 0, 1.0);
        assert_eq!(super::plan_lines(&plan, 40, 19_000, 0, 0.0)[1].1, "─".repeat(40));
        assert_eq!(lines[0].1, format!("5 hours{}9% left", " ".repeat(40 - 7 - 7)));
        assert_eq!((lines[1].0, lines[1].1.chars().count()), (Tone::Bad, 40));
        // The window began at 10_000 s; 91% used 9_000 s later runs out at 19_890 s, 05:31.
        assert_eq!(lines[2].1, "Runs out around 05:31, back at 07:46");
        assert_eq!((lines[4].1.as_str(), lines[5].0), (format!("Week{}60% left", " ".repeat(40 - 4 - 8)).as_str(), Tone::Dim));
        assert_eq!(lines[6].1, "Reset time not given");
        assert_eq!(super::tone(20.0), Tone::Warn);
        // A reset a week or more away is a date in words, not a log file's.
        let week = crate::plan_usage::Plan { windows: vec![window(10_080, 40.0, 10 * 86_400)], reset_credits: 0 };
        assert_eq!(super::plan_lines(&week, 40, 0, 0, 1.0)[2].1, "Back to full on January 11");
        // Every form of a day, after "back", "around" and "until".
        let day = 86_400;
        let five_hours = |used, resets| crate::plan_usage::Plan { windows: vec![window(300, used, resets)], reset_credits: 0 };
        let full = |resets| super::plan_lines(&five_hours(0.0, resets), 40, 0, 0, 1.0)[2].1.clone();
        let back = |resets| super::plan_lines(&five_hours(50.0, resets), 40, 0, 0, 1.0)[2].1.clone();
        assert_eq!(back(3600), "Back to full at 01:00");
        assert_eq!(back(day + 9 * 3600), "Back to full tomorrow at 09:00");
        assert_eq!(back(2 * day + 3600), "Back to full on Saturday");
        assert_eq!(back(400 * day), "Back to full on February 5, 1971");
        assert_eq!(full(3600), "Full until 01:00");
        assert_eq!(full(day + 9 * 3600), "Full until 09:00 tomorrow");
        assert_eq!(full(2 * day + 3600), "Full until Saturday");
        assert_eq!(full(10 * day), "Full until January 11");
        // A week from Thursday 00:00, 40% used by Saturday 00:00: at that pace out on Tuesday.
        let fast = crate::plan_usage::Plan { windows: vec![window(10_080, 40.0, 7 * day)], reset_credits: 0 };
        assert_eq!(super::plan_lines(&fast, 40, 2 * day, 0, 1.0)[2].1, "Runs out around Tuesday, back on Thursday");
        let today = crate::plan_usage::Plan { windows: vec![window(10_080, 90.0, 7 * day)], reset_credits: 0 };
        assert_eq!(super::plan_lines(&today, 40, 4 * day, 0, 1.0)[2].1, "Runs out around 10:40, back on Thursday");
    }

    #[test]
    fn plan_rows_do_not_round_partial_availability_to_full() {
        let row = |used| {
            super::plan_row(
                &crate::plan_usage::Plan {
                    windows: vec![crate::plan_usage::Window {
                        key: (300, String::new()),
                        used,
                        resets: 0,
                    }],
                    reset_credits: 0,
                },
                0,
                0,
            )
            .unwrap()
            .1
        };

        assert_eq!(row(0.5), "over 99% left");
        assert_eq!(row(0.01), "over 99% left");
        assert_eq!(row(0.0), "100% left");
    }
}

#[cfg(test)]
mod plan_title_tests {
    use crate::accounts::{Account, Accounts, FIRST};

    #[test]
    fn a_subscription_row_names_its_provider_and_account() {
        let codex = Accounts::of(vec![
            Account { id: "c1".into(), name: "personal".into(), dir: None },
            Account { id: "c2".into(), name: "work".into(), dir: None },
        ], "c1".into());
        let claude = Accounts::of(vec![Account { id: FIRST.into(), name: "main".into(), dir: None }], FIRST.into());
        let of = |provider: &str| Some(if provider == "openai-codex" { codex.clone() } else { claude.clone() });
        assert_eq!(super::plan_title("openai-codex#c2", of).as_deref(), Some("Codex · work"));
        assert_eq!(super::plan_title("openai-codex#c1", of).as_deref(), Some("Codex · personal"));
        assert_eq!(super::plan_title("claude-code", of).as_deref(), Some("Claude"));
        assert_eq!(super::plan_title("openai-codex#gone", of), None, "a removed account has no row");
    }
}
