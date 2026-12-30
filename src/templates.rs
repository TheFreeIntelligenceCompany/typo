//! Pi prompt-template discovery and single-pass parameter substitution.
use crate::resources::{Resources, read_frontmatter};
use std::{
    cell::OnceCell,
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

pub fn parse_args(input: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut token = String::new();
    let mut quote = None;
    for c in input.chars() {
        if let Some(q) = quote {
            if c == q { quote = None } else { token.push(c) }
        } else if matches!(c, '\'' | '"') {
            quote = Some(c)
        } else if typo::ecmascript_whitespace(c) {
            if !token.is_empty() {
                result.push(std::mem::take(&mut token))
            }
        } else {
            token.push(c)
        }
    }
    if !token.is_empty() {
        result.push(token)
    }
    result
}

fn number_prefix(text: &str) -> Option<(usize, &str)> {
    let end = text.bytes().take_while(u8::is_ascii_digit).count();
    (end != 0).then(|| (text[..end].parse().unwrap_or(usize::MAX), &text[end..]))
}

// Return the remaining template after a recognized placeholder. Slice syntax
// must match in full before it contributes anything to the output.
fn parameter<'a>(
    input: &'a str,
    args: &[String],
    all: &OnceCell<String>,
    no_more_braces: &mut bool,
    out: &mut String,
) -> Option<&'a str> {
    let braced = input.strip_prefix('{');
    let target = braced.unwrap_or(input);
    if let Some((from, rest)) = input.strip_prefix("{@:").and_then(number_prefix) {
        let (count, rest) = match rest.strip_prefix(':') {
            Some(length) => number_prefix(length)?,
            None => (usize::MAX, rest),
        };
        let rest = rest.strip_prefix('}')?;
        let start = from.saturating_sub(1).min(args.len());
        let end = start.saturating_add(count).min(args.len());
        for (i, word) in args[start..end].iter().enumerate() {
            if i != 0 {
                out.push(' ');
            }
            out.push_str(word);
        }
        return Some(rest);
    }
    let (index, rest) = if let Some(rest) = target
        .strip_prefix("ARGUMENTS")
        .or_else(|| target.strip_prefix('@'))
    {
        (None, rest)
    } else {
        let (number, rest) = number_prefix(target)?;
        (Some(number), rest)
    };
    let (default, rest) = if braced.is_some() {
        let default = rest.strip_prefix(":-")?;
        if *no_more_braces {
            return None;
        }
        let Some(parts) = default.split_once('}') else {
            // Subsequent unterminated defaults share the same suffix.
            *no_more_braces = true;
            return None;
        };
        parts
    } else {
        ("", rest)
    };
    let value = match index {
        Some(index) => index
            .checked_sub(1)
            .and_then(|i| args.get(i))
            .map(String::as_str)
            .unwrap_or(""),
        None => all.get_or_init(|| args.join(" ")).as_str(),
    };
    out.push_str(if value.is_empty() { default } else { value });
    Some(rest)
}

pub fn substitute(template: &str, args: &[String]) -> String {
    let all = OnceCell::new();
    let mut no_more_braces = false;
    let mut text = template;
    let mut out = String::with_capacity(text.len());
    while let Some((before, after)) = text.split_once('$') {
        out.push_str(before);
        if let Some(rest) = parameter(after, args, &all, &mut no_more_braces, &mut out) {
            text = rest;
        } else {
            out.push('$');
            text = after;
        }
    }
    out.push_str(text);
    out
}

fn collect_directory(
    dir: &Path,
    recursive: bool,
    discovery: bool,
    rules: &mut Vec<crate::ignore::Rule>,
    seen: &mut HashSet<PathBuf>,
    files: &mut Vec<PathBuf>,
) {
    let Ok(real) = dir.canonicalize() else { return };
    if !seen.insert(real) {
        return;
    }
    let inherited = rules.len();
    if discovery {
        rules.extend(crate::ignore::Rule::load(dir));
    }
    if let Ok(entries) = fs::read_dir(dir) {
        let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if discovery
                && (path
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with('.') || n == "node_modules")
                    || crate::ignore::Rule::ignores(&path, rules))
            {
                continue;
            }
            if path.is_dir() {
                if recursive {
                    collect_directory(&path, true, discovery, rules, seen, files);
                }
            } else if path.is_file() {
                files.push(path);
            }
        }
    }
    rules.truncate(inherited);
}

#[derive(Clone, Default)]
pub struct Templates {
    bodies: BTreeMap<String, String>,
    pub(crate) argument_hints: BTreeMap<String, String>,
    pub(crate) diagnostics: Vec<(PathBuf, String)>,
    pub commands: Vec<json::JsonValue>,
}
impl Templates {
    pub fn load(r: &Resources, no_defaults: bool, extra: &[String]) -> Self {
        let mut templates = Self::default();
        for root in crate::resource_paths::roots(r, "prompts", no_defaults, extra) {
            let path = &root.path;
            let discovery = root.scope_is_discovered();
            let mut files = Vec::new();
            if path.is_dir() {
                collect_directory(
                    path,
                    discovery && root.source == "local",
                    discovery,
                    &mut Vec::new(),
                    &mut HashSet::new(),
                    &mut files,
                );
            } else {
                files.push(path.clone());
            }
            for file in files {
                if !root.enabled(&file) {
                    continue;
                }
                templates.add_file(&file, root.info(&file));
            }
        }
        templates
    }

    /// Add the built-in `/dream` template from `path` (see `builtin_files`). A template of that name that the
    /// user wrote wins.
    pub(crate) fn add_builtin(&mut self, path: &Path) {
        // Someone's own template with the same name wins.
        let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or_default();
        if !self.commands.iter().any(|command| command["name"] == name) {
            self.add_discovered(path, "builtin", None);
        }
    }

    /// Add a prompt-template file or directory returned by an extension's
    /// `resources_discover` handler. Pi scans discovered directories one level
    /// deep, without descending into subdirectories.
    pub fn add_discovered(&mut self, path: &Path, source: &str, base_dir: Option<&Path>) {
        let info = |file: &Path| crate::resource_paths::discovered_info(file, source, base_dir);
        if path.is_dir() {
            let mut files: Vec<_> = fs::read_dir(path)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path())
                .filter(|file| file.is_file())
                .collect();
            files.sort();
            for file in files {
                self.add_file(&file, info(&file));
            }
        } else if path.is_file() {
            self.add_file(path, info(path));
        }
    }

    fn add_file(&mut self, file: &Path, source_info: json::JsonValue) {
        if !file.is_file() || file.extension().is_none_or(|s| s != "md") {
            return;
        }
        let Some(name) = file.file_stem().and_then(|s| s.to_str()) else {
            return;
        };
        // `expand` ends the name at the first space, so this one could never run.
        if name.contains(typo::ecmascript_whitespace) {
            self.diagnostics.push((file.to_owned(), "not loaded: the name has a space; rename the file".to_owned()));
            return;
        }
        match read_frontmatter(file) {
            Ok((fields, body)) => {
                if self.bodies.contains_key(name) {
                    return;
                }
                if body.trim_matches(typo::ecmascript_whitespace).is_empty() {
                    self.diagnostics.push((file.to_owned(), "not loaded: the template is empty".to_owned()));
                    return;
                }
                let description = fields["description"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        let line = body
                            .lines()
                            .find(|line| !line.trim_matches(typo::ecmascript_whitespace).is_empty())
                            .unwrap_or("");
                        let units: Vec<_> = line.encode_utf16().take(61).collect();
                        if units.len() > 60 {
                            format!("{}...", String::from_utf16_lossy(&units[..60]))
                        } else {
                            line.to_owned()
                        }
                    });
                self.commands.push(json::object!{name:name,description:description,source:"prompt",sourceInfo:source_info});
                if let Some(hint) = fields["argument-hint"].as_str().filter(|h| !h.is_empty()) {
                    self.argument_hints.insert(name.to_owned(), hint.to_owned());
                }
                self.bodies.insert(name.to_owned(), body);
            }
            Err(e) => self.diagnostics.push((file.to_owned(), e.to_string())),
        }
    }
    pub fn expand(&self, text: String) -> String {
        if let Some(command) = text.strip_prefix('/') {
            let (name, args) = command
                .split_once(typo::ecmascript_whitespace)
                .unwrap_or((command, ""));
            if let Some(template) = self.bodies.get(name) {
                return substitute(template, &parse_args(args));
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::JsonValue;
    fn evaluate(value: &JsonValue) -> JsonValue {
        let input = value["input"].as_str().unwrap_or("");
        match value["type"].as_str() {
            Some("parse") => parse_args(input).into(),
            Some("substitute") => {
                let args = evaluate(&value["args"]);
                substitute(
                    input,
                    &args
                        .members()
                        .map(|s| s.as_str().unwrap().to_owned())
                        .collect::<Vec<_>>(),
                )
                .into()
            }
            Some("expand") => Templates {
                bodies: value["args"]
                    .members()
                    .map(|v| {
                        (
                            v["name"].as_str().unwrap().into(),
                            v["content"].as_str().unwrap().into(),
                        )
                    })
                    .collect(),
                ..Templates::default()
            }
            .expand(input.to_owned())
            .into(),
            _ => value.clone(),
        }
    }
    #[test]
    fn unterminated_defaults_preserve_literals_and_expand_later_positions() {
        let prefix = "${1:-".repeat(50_000);
        let input = format!("{prefix}$2");
        assert_eq!(
            substitute(&input, &["one".into(), "two".into()]),
            format!("{prefix}two")
        );
        assert_eq!(
            substitute("${bad:$1}${2:-$1}", &["one".into()]),
            "${bad:one}$1"
        );
    }

    #[test]
    fn command_and_argument_separators_match_ecmascript_whitespace() {
        let templates = Templates {
            bodies: BTreeMap::from([("cmd".into(), "$1/$2".into())]),
            ..Templates::default()
        };
        assert_eq!(
            templates.expand("/cmd\u{feff}one\u{85}two\u{feff}three".into()),
            "one\u{85}two/three"
        );
        assert_eq!(templates.expand("/cmd\u{85}one".into()), "/cmd\u{85}one");
    }

    #[test]
    fn a_template_that_could_not_run_is_reported_and_not_offered() {
        let dir = std::env::temp_dir().join(format!("typo-template-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("my prompt.md"), "x").unwrap();
        fs::write(dir.join("empty.md"), "  \n").unwrap();
        let mut templates = Templates::default();
        templates.add_discovered(&dir, "local", None);
        assert!(templates.commands.is_empty());
        assert_eq!(templates.diagnostics.len(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn upstream_template_examples() {
        // Input and assertion pairs from Pi v1.0.0 test/prompt-templates.test.ts.
        for line in include_str!("../tests/reference/template-cases.jsonl").lines() {
            let case = json::parse(line).unwrap();
            assert_eq!(
                evaluate(&case["actual"]),
                evaluate(&case["expected"]),
                "{}",
                case["name"]
            );
        }
    }
}

#[cfg(test)]
pub(crate) fn upstream_collect_directory(
    dir: &std::path::Path,
    recursive: bool,
    discovery: bool,
) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    collect_directory(
        dir,
        recursive,
        discovery,
        &mut Vec::new(),
        &mut std::collections::HashSet::new(),
        &mut files,
    );
    files
}
