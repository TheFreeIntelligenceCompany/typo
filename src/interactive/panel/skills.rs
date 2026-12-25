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
            actions: vec![Action::open("open"), Action::new("U", "use in chat", Act::Draft(format!("/skill:{} ", s.name)))],
        })
        .collect();
    items.extend(problem_rows(&ctx.src.skill_problems));
    items
}

/// One row for each diagnostic. One file can have several, so the path alone is no id.
fn problem_rows(problems: &[(String, String)]) -> impl Iterator<Item = Item> + '_ {
    problems.iter().enumerate().map(|(n, (message, path))| Item {
        id: format!("problem:{n}"),
        group: "Not loaded",
        mark: (Tone::Warn, "!"),
        title: path.rsplit('/').take(2).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("/"),
        note: (Tone::Warn, message.clone()),
        actions: vec![Action::open("open")],
    })
}

pub(super) fn detail(ctx: &Ctx, id: &str) -> Vec<Line> {
    if let Some(n) = id.strip_prefix("problem:") {
        let Some((message, path)) = n.parse().ok().and_then(|n: usize| ctx.src.skill_problems.get(n)) else { return Vec::new() };
        return vec![(Tone::Warn, message.clone()), dim(crate::interactive::startup::display_path(path.as_ref()))];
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
    let mut lines = vec![plain("No skills yet.")];
    // First, so a short window never cuts it off.
    if !ctx.src.trusted {
        lines.push((Tone::Warn, "This project is not trusted, so its own skills are ignored. /trust changes that.".to_owned()));
    }
    lines.extend([
        plain(""),
        dim("A skill is a SKILL.md file with instructions Typo follows when a task matches. Ask for one in the chat:"),
        plain("  Write a skill for how we release this project."),
        plain(""),
        dim("Or write one yourself in ~/.typo/agent/skills/<name>/SKILL.md, then /reload. It starts:"),
        plain("  ---"),
        plain("  description: When to use this skill"),
        plain("  ---"),
    ]);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_problems_in_one_file_get_two_row_ids() {
        let problems = [("bad name".to_owned(), "s/SKILL.md".to_owned()), ("ends with a hyphen".to_owned(), "s/SKILL.md".to_owned())];
        let ids: std::collections::HashSet<_> = problem_rows(&problems).map(|row| row.id).collect();
        assert_eq!(ids.len(), 2);
    }
}
