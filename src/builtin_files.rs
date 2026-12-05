//! Files that ship inside the program but are used by the agent as ordinary files: the `typo` skill with
//! its guide topics, and the `/dream` prompt template. Skills and templates are found by path, so these
//! are kept up to date under `<agent folder>/builtin/`, away from the user's own `skills/` and `prompts/`.
use std::{
    fs,
    path::{Path, PathBuf},
};

const SKILL: &str = include_str!("builtin_skills/typo/SKILL.md");
const DREAM: &str = include_str!("builtin_prompts/dream.md");

pub(crate) struct Builtin {
    pub skill: PathBuf,
    pub dream: PathBuf,
}

/// Write any file that is missing or out of date and return the two entry points. Failure (for
/// example a read-only home) means the built-ins are simply not offered.
pub(crate) fn sync(agent_dir: &Path) -> Option<Builtin> {
    let root = agent_dir.join("builtin");
    let skill = root.join("skills/typo/SKILL.md");
    let dream = root.join("prompts/dream.md");
    let mut files = vec![(skill.clone(), SKILL), (dream.clone(), DREAM)];
    let topics: Vec<_> = crate::guide::names()
        .filter_map(|name| {
            Some((
                root.join(format!("skills/typo/guide/{name}.md")),
                crate::guide::topic(name)?,
            ))
        })
        .collect();
    files.extend(topics);
    for (path, text) in files {
        if fs::read_to_string(&path).ok().as_deref() != Some(text) {
            fs::create_dir_all(path.parent()?).ok()?;
            // Whole-file replacement, so a reader never sees half a file. No `fsync`: these are copies
            // of text inside the program and are rewritten if lost, and a first start writes fourteen.
            let temporary = path.with_extension(format!("tmp.{}", std::process::id()));
            fs::write(&temporary, text).ok()?;
            fs::rename(&temporary, &path).ok()?;
        }
    }
    Some(Builtin { skill, dream })
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_file_is_written_once_and_left_alone_after() {
        let dir = std::env::temp_dir().join(format!("typo-builtin-{}", std::process::id()));
        let built = super::sync(&dir).expect("written");
        assert!(built.skill.is_file() && built.dream.is_file());
        // Both are found by their frontmatter, so a file that does not parse would silently vanish.
        for (path, name) in [(&built.skill, "typo"), (&built.dream, "dream")] {
            let (fields, body) =
                crate::resources::read_frontmatter(path).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(
                fields["description"].as_str().is_some_and(|d| d.len() > 20),
                "{name} has no description"
            );
            assert!(body.len() > 100, "{name} is empty");
        }
        assert!(dir.join("builtin/skills/typo/guide/settings.md").is_file());
        let before = std::fs::metadata(&built.skill).unwrap().modified().unwrap();
        std::fs::write(dir.join("builtin/skills/typo/guide/hooks.md"), "stale").unwrap();
        super::sync(&dir).expect("synced again");
        assert_eq!(
            std::fs::metadata(&built.skill).unwrap().modified().unwrap(),
            before,
            "an unchanged file is not rewritten"
        );
        assert_ne!(
            std::fs::read_to_string(dir.join("builtin/skills/typo/guide/hooks.md")).unwrap(),
            "stale"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
