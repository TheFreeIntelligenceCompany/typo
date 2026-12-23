//! Section 6: skills Typo can use here.

use super::source::Skill;
use super::view::{Item, Line, Tone, dim, plain};
use super::{Act, Action, Ctx};

const MAX: u64 = 64 * 1024;

pub(super) fn items(ctx: &Ctx) -> Vec<Item> {
    const ORDER: [&str; 4] = ["This project", "This session", "Yours", "From packages"];
    let mut skills: Vec<&Skill> = ctx.src.skills.iter().collect();
    skills.sort_by_key(|s| (ORDER.iter().position(|g| *g == s.group), s.name.clone()));
    let mut items: Vec<Item> = skills
        .into_iter()
        .map(|s| Item {
            id: s.path.clone(),
            group: s.group,
            mark: (Tone::Dim, "·"),
            title: s.name.clone(),
            note: (Tone::Dim, super::now::first(&s.description)),
            actions: vec![Action::open("read"), Action::new("U", "use in chat", Act::Draft(format!("/skill:{} ", s.name)))],
        })
        .collect();
    items.extend(ctx.src.skill_problems.iter().map(|(message, path)| Item {
        id: format!("problem:{path}"),
        group: "Not loaded",
        mark: (Tone::Warn, "!"),
        title: path.rsplit('/').take(2).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("/"),
        note: (Tone::Warn, message.clone()),
        actions: vec![Action::open("read")],
    }));
    items
}

pub(super) fn detail(ctx: &Ctx, id: &str) -> Vec<Line> {
    if let Some(path) = id.strip_prefix("problem:") {
        let message = ctx.src.skill_problems.iter().find(|p| p.1 == path).map(|p| p.0.clone()).unwrap_or_default();
        return vec![(Tone::Warn, message), dim(crate::interactive::startup::display_path(path.as_ref()))];
    }
    let Some(skill) = ctx.src.skills.iter().find(|s| s.path == id) else { return Vec::new() };
    let mut lines = vec![plain(skill.description.clone()), plain(""), dim(crate::interactive::startup::display_path(skill.path.as_ref())), plain("")];
    let mut text = String::new();
    let read = std::fs::File::open(&skill.path).and_then(|f| {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut std::io::Read::take(f, MAX), &mut bytes)?;
        text = String::from_utf8_lossy(&bytes).into_owned();
        Ok(())
    });
    if let Err(e) = read {
        lines.push((Tone::Bad, format!("This file can't be read: {e}")));
    }
    // The front matter repeats the name and description.
    let body = text.strip_prefix("---").and_then(|t| t.split_once("\n---")).map_or(text.as_str(), |(_, body)| body);
    lines.extend(body.trim_start().lines().map(|l| if l.starts_with('#') { super::view::head(l.trim_start_matches('#').trim()) } else { plain(l) }));
    lines
}

pub(super) fn empty(ctx: &Ctx) -> Vec<Line> {
    let mut lines = vec![
        plain("No skills yet."),
        plain(""),
        dim("A skill is a SKILL.md file with instructions Typo follows when a task matches. Ask for one in the chat:"),
        plain("  Write a skill for how we release this project."),
    ];
    if !ctx.src.trusted {
        lines.extend([plain(""), (Tone::Warn, "This project is not trusted, so its own skills are ignored. /trust changes that.".to_owned())]);
    }
    lines
}
