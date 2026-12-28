//! Directory-scoped exclusions used by resource discovery.
use glob::{MatchOptions, Pattern};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub struct Rule {
    base: PathBuf,
    matcher: Pattern,
    basename: bool,
    directory: bool,
    negated: bool,
}
impl Rule {
    pub fn load(base: &Path) -> Vec<Self> {
        let mut rules = Vec::new();
        for name in [".gitignore", ".ignore", ".fdignore"] {
            let Ok(text) = fs::read_to_string(base.join(name)) else {
                continue;
            };
            for raw in text.lines() {
                let line = raw.trim_end();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                let (negated, line) = line.strip_prefix('!').map_or((false, line), |s| (true, s));
                let directory = line.ends_with('/');
                let line = line.trim_end_matches('/');
                let basename = !line.contains('/');
                let mut chars = line.trim_start_matches('/').chars();
                let mut pattern = String::new();
                while let Some(c) = chars.next() {
                    if c == '\\'
                        && let Some(literal) = chars.next()
                    {
                        pattern.push_str(&Pattern::escape(&literal.to_string()))
                    } else {
                        pattern.push(c)
                    }
                }
                // As in git, stars that are not a whole path component are one ordinary star.
                // Left doubled, the glob is refused and the line silently ignores nothing.
                let pattern = pattern
                    .split('/')
                    .map(|part| {
                        let mut part = part.to_owned();
                        while part != "**" && part.contains("**") {
                            part = part.replace("**", "*");
                        }
                        part
                    })
                    .collect::<Vec<_>>()
                    .join("/");
                if let Ok(matcher) = Pattern::new(&pattern) {
                    rules.push(Self {
                        base: base.into(),
                        matcher,
                        basename,
                        directory,
                        negated,
                    })
                }
            }
        }
        rules
    }
    pub fn ignores(path: &Path, rules: &[Self]) -> bool {
        Self::ignores_iter(path, rules.iter())
    }
    pub fn ignores_iter<'a>(path: &Path, rules: impl DoubleEndedIterator<Item = &'a Self>) -> bool {
        for rule in rules.rev() {
            if rule.directory && !path.is_dir() {
                continue;
            }
            let Some(relative) = path.strip_prefix(&rule.base).ok() else {
                continue;
            };
            let candidate = if rule.basename {
                Path::new(relative.file_name().unwrap_or_default())
            } else {
                relative
            };
            if rule.matcher.matches_path_with(
                candidate,
                MatchOptions {
                    case_sensitive: true,
                    require_literal_separator: true,
                    require_literal_leading_dot: false,
                },
            ) {
                return !rule.negated;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stars_beside_other_characters_still_ignore() {
        let dir = std::env::temp_dir().join(format!("typo-ignore-stars-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(".gitignore"), "t**\n**d.md\n*.log**\nkept\\**\n").unwrap();
        let rules = Rule::load(&dir);
        for (name, ignored) in [("text", true), ("end.md", true), ("a.log.1", true), ("kept*x", true), ("keptx", false), ("other", false)] {
            assert_eq!(Rule::ignores(&dir.join(name), &rules), ignored, "{name}");
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
