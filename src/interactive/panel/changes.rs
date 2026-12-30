//! Section 3: what changed in the repository; stage it, read it, commit it.

use super::git::File;
use super::view::{Item, Line, Tone, dim, plain};
use super::{Act, Action, Ctx};

pub(super) fn count(n: usize) -> String {
    format!("{n} {} changed", if n == 1 { "file" } else { "files" })
}

fn word(file: &File) -> (Tone, &'static str) {
    if file.conflict() {
        return (Tone::Bad, "conflict");
    }
    match (file.index, file.tree) {
        ('?', _) | ('A', _) => (Tone::Good, "new"),
        ('D', _) | (_, 'D') => (Tone::Bad, "deleted"),
        ('R', _) | (_, 'R') => (Tone::Plain, "renamed"),
        _ => (Tone::Plain, "edited"),
    }
}

/// `git rm --cached` leaves one path as both a staged deletion and an untracked file.
/// Rows are picked by id, so the second of the two needs its own.
fn row_id(file: &File, all: &[File]) -> String {
    let second = file.index == '?' && all.iter().any(|f| f.index != '?' && f.path == file.path);
    format!("{}:{}", if second { "untracked" } else { "file" }, file.path)
}

pub(super) fn items(ctx: &Ctx) -> Vec<Item> {
    let Some(Ok(status)) = &ctx.git.status else { return Vec::new() };
    let staged = status.files.iter().filter(|f| f.staged()).count();
    let conflict = status.files.iter().any(File::conflict);
    let commit = (!conflict && (status.merging || !status.files.is_empty())).then(|| {
        let what = if staged > 0 {
            format!("commit {staged}")
        } else if status.files.is_empty() {
            "finish merge".to_owned()
        } else {
            "commit all".to_owned()
        };
        Action::new("C", &what, Act::AskCommit)
    });
    let mut files: Vec<&File> = status.files.iter().collect();
    files.sort_by_key(|f| (!f.staged(), f.index == '?'));
    let mut items: Vec<Item> = files
        .into_iter()
        .map(|f| {
            let (tone, word) = word(f);
            let lines = f.lines.map(|(a, d)| format!("  +{a} -{d}")).unwrap_or_default();
            let part = if f.staged() && f.unstaged() { ", partly staged" } else { "" };
            let mut actions = vec![Action::open("open")];
            actions.push(if f.unstaged() {
                Action::new("Space", if f.conflict() { "mark resolved" } else { "stage" }, Act::Stage(f.path.clone(), true))
            } else {
                Action::new("Space", "unstage", Act::Stage(f.path.clone(), false))
            });
            actions.extend(commit.clone());
            Item {
                id: row_id(f, &status.files),
                group: if f.staged() { "In the next commit" } else if f.index == '?' { "New" } else { "Changed" }.into(),
                mark: if f.staged() { (Tone::Good, "✓") } else { (Tone::Dim, "·") },
                title: f.path.clone(),
                note: (tone, format!("{word}{part}{lines}")),
                actions, meter: None
            }
        })
        .collect();
    items.extend(status.commits.iter().map(|(id, subject, age)| Item {
        id: format!("commit:{id}"),
        group: "Recent commits".into(),
        mark: (Tone::Dim, "○"),
        title: subject.clone(),
        note: (Tone::Dim, age.clone()),
        actions: std::iter::once(Action::open("open")).chain(commit.clone()).collect(), meter: None
    }));
    items
}

pub(super) fn empty(ctx: &Ctx) -> Vec<Line> {
    match &ctx.git.status {
        Some(Err(e)) if e == super::git::NO_REPOSITORY => {
            vec![plain(e.clone()), plain(""), dim("Ask Typo to start one, or run `git init` here.")]
        }
        Some(Err(e)) => vec![(Tone::Bad, e.clone())],
        Some(Ok(s)) => vec![dim(s.branch.clone()), plain(""), plain("Nothing has changed.")],
        None => vec![dim("Reading…")],
    }
}

/// The branch, said once above the list.
pub(super) fn notice(ctx: &Ctx) -> Option<Line> {
    let Some(Ok(status)) = &ctx.git.status else { return None };
    if let Some(working) = ctx.git.working {
        return Some((Tone::Warn, working.to_owned()));
    }
    let files = match status.files.len() + status.more {
        0 => "no changes".to_owned(),
        n => count(n),
    };
    let more = if status.more > 0 { format!(", first {} shown", status.files.len()) } else { String::new() };
    Some(dim(format!("On {} · {files}{more}", status.branch)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_listed_twice_gets_two_row_ids() {
        let file = |index, tree| File { path: "a.txt".into(), index, tree, ..File::default() };
        let files = [file('D', ' '), file('?', '?')];
        assert_ne!(row_id(&files[0], &files), row_id(&files[1], &files));
        // Alone, a new file keeps its id when it is staged, so the cursor stays on it.
        let (new, added) = (file('?', '?'), file('A', ' '));
        assert_eq!(row_id(&new, std::slice::from_ref(&new)), row_id(&added, std::slice::from_ref(&added)));
    }
}
