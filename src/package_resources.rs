//! Resolve package resources without installing packages or executing their code.
use crate::{packages, resources::Resources};
use json::JsonValue as Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

pub(crate) const KINDS: [&str; 4] = ["extensions", "skills", "prompts", "themes"];
#[derive(Clone)]
pub(crate) struct ConfiguredSource {
    pub source: String,
    pub scope: &'static str,
    pub install_source: String,
    pub install_scope: &'static str,
    filter: Value,
}
pub(crate) fn configured_sources(r: &Resources) -> Vec<ConfiguredSource> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut sources: Vec<ConfiguredSource> = Vec::new();
    for (scope, settings) in [("project", &r.project_settings), ("user", &r.user_settings)] {
        if scope == "project" && !r.trusted {
            continue;
        }
        for entry in settings["packages"].members() {
            let Some(source) = entry.as_str().or_else(|| entry["source"].as_str()) else {
                continue;
            };
            let Some(key) = packages::identity(&r.agent, &r.cwd, scope, source) else {
                continue;
            };
            let configured = ConfiguredSource {
                source: source.into(),
                scope,
                install_source: source.into(),
                install_scope: scope,
                filter: entry.clone(),
            };
            if let Some(&idx) = seen.get(&key) {
                if sources[idx].scope == "project"
                    && scope == "user"
                    && sources[idx].filter["autoload"] == false
                {
                    sources[idx].install_scope = "user";
                    sources[idx].install_source = source.into();
                    sources.push(configured);
                } else if scope == "project" {
                    sources[idx] = configured;
                }
            } else {
                seen.insert(key, sources.len());
                sources.push(configured);
            }
        }
    }
    sources
}

pub(crate) struct PackageResource {
    pub path: PathBuf,
    pub source: String,
    pub scope: &'static str,
    pub base: PathBuf,
    pub enabled: bool,
    /// The package source is this file, not a folder.
    pub file: bool,
}

fn overrides(s: &str) -> bool {
    s.starts_with(['!', '+', '-'])
}
fn globbed(s: &str) -> bool {
    s.contains(['*', '?'])
}
fn matches(path: &Path, root: &Path, pattern: &str, exact: bool) -> bool {
    let test = |p: &Path| {
        let rel = p.strip_prefix(root).unwrap_or(p);
        let pat = pattern.strip_prefix("./").unwrap_or(pattern);
        if exact {
            return Path::new(pat) == rel || Path::new(pat) == p;
        }
        crate::package_glob::expand(pat).iter().any(|pattern| {
            [Some(rel), Some(p), p.file_name().map(Path::new)]
                .into_iter()
                .flatten()
                .any(|path| crate::package_glob::path(&path.to_string_lossy(), pattern))
        })
    };
    test(path) || (path.ends_with("SKILL.md") && path.parent().is_some_and(test))
}
fn filtered(path: &Path, root: &Path, patterns: &[&str], delta: bool) -> Option<bool> {
    let mut decision = None;
    let mut include = false;
    let mut included = false;
    let mut exclude = false;
    let mut force = false;
    let mut deny = false;
    for &p in patterns {
        let (op, body) = if overrides(p) { p.split_at(1) } else { ("", p) };
        if op.is_empty() {
            include = true;
        }
        if !matches(path, root, body, matches!(op, "+" | "-")) {
            continue;
        }
        decision = Some(!matches!(op, "-" | "!"));
        match op {
            "-" => deny = true,
            "+" => force = true,
            "!" => exclude = true,
            _ => included = true,
        }
    }
    if delta {
        decision
    } else {
        Some(!deny && (force || ((!include || included) && !exclude)))
    }
}

fn children(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().unwrap_or_default().to_string_lossy();
            !n.starts_with('.') && n != "node_modules"
        })
        .collect();
    paths.sort();
    paths
}
fn scan(
    dir: &Path,
    root: &Path,
    kind: &str,
    rules: &mut Vec<crate::ignore::Rule>,
    seen: &mut HashSet<PathBuf>,
    out: &mut Vec<PathBuf>,
) {
    let Ok(real) = dir.canonicalize() else { return };
    if !seen.insert(real.clone()) {
        return;
    }
    let inherited = rules.len();
    rules.extend(crate::ignore::Rule::load(dir));
    let skill = dir.join("SKILL.md");
    if matches!(kind, "skills" | "agents-skills")
        && skill.is_file()
        && !crate::ignore::Rule::ignores(&skill, rules)
    {
        out.push(skill);
    } else if kind == "extensions" {
        let entries = crate::extensions::package(dir);
        if !entries.is_empty() {
            out.extend(entries);
        } else {
            for path in children(dir) {
                if crate::ignore::Rule::ignores(&path, rules) {
                    continue;
                }
                if path.is_dir() {
                    out.extend(crate::extensions::package(&path));
                } else if path.is_file()
                    && matches!(path.extension().and_then(|v| v.to_str()), Some("js" | "ts"))
                {
                    out.push(path);
                }
            }
        }
    } else {
        for path in children(dir) {
            if crate::ignore::Rule::ignores(&path, rules) {
                continue;
            }
            if path.is_dir() {
                scan(&path, root, kind, rules, seen, out);
            } else if path.is_file()
                && match kind {
                    "themes" => path.extension().is_some_and(|e| e == "json"),
                    "prompts" => path.extension().is_some_and(|e| e == "md"),
                    "skills" => dir == root && path.extension().is_some_and(|e| e == "md"),
                    "agents-skills" => dir != root && path.extension().is_some_and(|e| e == "md"),
                    _ => false,
                }
            {
                out.push(path);
            }
        }
    }
    rules.truncate(inherited);
    seen.remove(&real);
}
fn expand(path: PathBuf, kind: &str, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        out.push(path);
    } else if path.is_dir() {
        scan(
            &path,
            &path,
            kind,
            &mut Vec::new(),
            &mut HashSet::new(),
            out,
        );
    }
}
pub(crate) fn agent_skill_files(dir: &Path) -> Vec<PathBuf> {
    resource_files(dir, "agents-skills")
}
pub(crate) fn resource_files(dir: &Path, kind: &str) -> Vec<PathBuf> {
    let mut files = Vec::new();
    expand(dir.to_owned(), kind, &mut files);
    files
}
// Do not descend through wildcard-selected symlinked directories. Exact manifest
// paths can select symlinked trees explicitly.
fn glob_paths(root: &Path, pattern: &str) -> Vec<PathBuf> {
    fn walk(
        base: &Path,
        parts: &[&str],
        out: &mut Vec<PathBuf>,
        seen: &mut HashSet<(PathBuf, usize)>,
        depth: usize,
    ) {
        if depth > 256 || seen.len() >= 250000 || !seen.insert((base.into(), parts.len())) {
            return;
        }

        let Some((&part, rest)) = parts.split_first() else {
            if base.exists() {
                out.push(base.to_owned());
            }
            return;
        };
        if part == "**" {
            walk(base, rest, out, seen, depth + 1);
            for item in visible_entries(base) {
                if item.is_dir() && !item.is_symlink() {
                    walk(&item, parts, out, seen, depth + 1);
                } else if rest.is_empty() {
                    out.push(item);
                }
            }
        } else if !part.contains(['*', '?', '[', '(', '\\']) {
            if !part.starts_with('.') || part == "." || part == ".." {
                walk(&base.join(part), rest, out, seen, depth + 1);
            }
        } else {
            for item in visible_entries(base) {
                if crate::package_glob::segment(
                    &item.file_name().unwrap_or_default().to_string_lossy(),
                    part,
                ) && (rest.is_empty() || !item.is_symlink())
                {
                    walk(&item, rest, out, seen, depth + 1);
                }
            }
        }
    }
    fn visible_entries(dir: &Path) -> Vec<PathBuf> {
        fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                !p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .starts_with('.')
            })
            .collect()
    }
    let start = if Path::new(pattern).is_absolute() {
        Path::new("/")
    } else {
        root
    };
    let parts: Vec<_> = pattern
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    let mut out = Vec::new();
    walk(start, &parts, &mut out, &mut HashSet::new(), 0);
    out.sort();
    out.dedup();
    out
}

fn manifest_paths(root: &Path, entries: &Value, kind: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut filters = Vec::new();
    for entry in entries.members().filter_map(Value::as_str) {
        if overrides(entry) {
            filters.push(entry);
            continue;
        }
        if !globbed(entry) {
            let path = crate::path_input::resolve(root, Path::new(entry))
                .unwrap_or_else(|_| root.join(entry));
            expand(path, kind, &mut out);
            continue;
        }
        for pat in crate::package_glob::expand(entry) {
            for path in glob_paths(root, &pat) {
                expand(path, kind, &mut out);
            }
        }
    }
    out.retain(|p| filtered(p, root, &filters, false) == Some(true));
    out
}
fn collect(root: &Path, source: &ConfiguredSource, kind: &str) -> Vec<PackageResource> {
    let manifest = fs::read_to_string(root.join("package.json"))
        .ok()
        .and_then(|s| json::parse(s.trim_start_matches('\u{feff}')).ok())
        .unwrap_or(Value::Null);
    let pi = &manifest["pi"];
    let configured = &source.filter[kind];
    let filtered_type = configured.is_array();
    let delta = source.filter["autoload"] == false;
    let mut paths = Vec::new();
    if root.is_file() {
        if kind == "extensions" {
            paths.push(root.to_owned());
        }
    } else if pi[kind].is_array() && (!filtered_type || !pi[kind].is_empty()) {
        paths = manifest_paths(root, &pi[kind], kind);
    } else if !pi.is_object() || source.filter.is_object() {
        let dir = root.join(kind);
        if dir.is_dir() {
            expand(dir, kind, &mut paths);
        } else if kind == "extensions"
            && packages::is_local_source(&source.install_source)
            && !pi.is_object()
            && !source.filter.is_object()
            && !KINDS.iter().any(|k| root.join(k).is_dir())
        {
            if source.scope == "temporary" {
                // `-e` on a plain directory names that directory as one extension,
                // which then needs an index file.
                paths.push(root.to_owned());
            } else {
                paths.extend(resource_files(root, kind));
            }
        }
    }
    let patterns: Vec<_> = configured.members().filter_map(Value::as_str).collect();
    // A package that is one file is named in filters from the folder it lies in.
    let file = root.is_file();
    let base = if file { root.parent().unwrap_or(root) } else { root };
    paths
        .into_iter()
        .filter_map(|path| {
            let enabled = if delta {
                filtered(&path, base, &patterns, true)?
            } else if filtered_type {
                !patterns.is_empty() && filtered(&path, base, &patterns, false) == Some(true)
            } else {
                true
            };
            Some(PackageResource {
                path,
                source: source.source.clone(),
                scope: source.scope,
                base: base.to_owned(),
                file,
                enabled,
            })
        })
        .collect()
}

fn discover(r: &Resources, kind: &str, sources: Vec<ConfiguredSource>) -> Vec<PackageResource> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for source in sources {
        if !r.package_available(source.install_scope, &source.install_source) {
            continue;
        }
        let Some(root) = packages::installed_path(
            &r.agent,
            &r.cwd,
            source.install_scope,
            &source.install_source,
        ) else {
            continue;
        };
        for entry in collect(&root, &source, kind) {
            if seen.insert(entry.path.clone()) {
                out.push(entry);
            }
        }
    }
    out
}
pub(crate) fn list(r: &Resources, kind: &str) -> Vec<PackageResource> {
    discover(r, kind, configured_sources(r))
}

/// Pi rejects extension packages that install the host package as a runtime
/// dependency. Installed copies can bypass the extension loader and create
/// duplicate runtime modules, so the loader reports each manifest explicitly.
pub(crate) fn extension_warnings(r: &Resources) -> Vec<Value> {
    const HOST_PROVIDED_EXTENSION_PACKAGES: [&str; 9] = [
        "@earendil-works/pi-ai",
        "@earendil-works/pi-coding-agent",
        "@earendil-works/pi-tui",
        "@mariozechner/pi-agent-core",
        "@mariozechner/pi-ai",
        "@mariozechner/pi-coding-agent",
        "@mariozechner/pi-tui",
        "@sinclair/typebox",
        "typebox",
    ];
    let mut roots = HashSet::new();
    let mut warnings = Vec::new();
    for source in configured_sources(r) {
        if !r.package_available(source.scope, &source.source) {
            continue;
        }
        let Some(path) = packages::installed_path(&r.agent, &r.cwd, source.scope, &source.source)
        else {
            continue;
        };
        if let Some(warning) = packages::manifest_error(&path) {
            warnings.push(json::object! {path: path.join("package.json").to_string_lossy().as_ref(), warning: warning});
            continue;
        }
        if collect(&path, &source, "extensions").is_empty() {
            continue;
        }
        let root = if path.is_file() {
            path.parent().unwrap_or(&path)
        } else {
            &path
        };
        if !roots.insert(root.to_owned()) {
            continue;
        }
        let manifest_path = root.join("package.json");
        let Ok(text) = fs::read_to_string(&manifest_path) else {
            continue;
        };
        let Ok(manifest) = json::parse(text.trim_start_matches('\u{feff}')) else {
            continue;
        };
        let dependencies = &manifest["dependencies"];
        if !dependencies.is_object() {
            continue;
        }
        let mut host: Vec<_> = dependencies
            .entries()
            .map(|(name, _)| name)
            .filter(|name| HOST_PROVIDED_EXTENSION_PACKAGES.contains(name))
            .collect();
        host.sort();
        if host.is_empty() {
            continue;
        }
        warnings.push(json::object! {
            path: manifest_path.to_string_lossy().as_ref(),
            warning: format!(
                "Host-provided extension packages must be declared in peerDependencies with a \"*\" range, not dependencies: {}. Installed copies can bypass the extension loader and create duplicate runtime modules.",
                host.join(", ")
            )
        });
    }
    warnings
}
pub(crate) fn temporary(r: &Resources, kind: &str) -> Vec<PackageResource> {
    let sources = r
        .extension_sources
        .iter()
        .filter(|s| !s.starts_with("builtin:"))
        .map(|s| ConfiguredSource {
            source: s.clone(),
            scope: "temporary",
            install_source: s.clone(),
            install_scope: "temporary",
            filter: Value::Null,
        })
        .collect();
    discover(r, kind, sources)
}

#[cfg(test)]
pub(crate) fn upstream_sources(
    r: &Resources,
    kind: &str,
    sources: &[String],
    scope: &'static str,
) -> Vec<PackageResource> {
    let sources = sources
        .iter()
        .map(|s| ConfiguredSource {
            source: s.clone(),
            scope,
            install_source: s.clone(),
            install_scope: scope,
            filter: Value::Null,
        })
        .collect();
    discover(r, kind, sources)
}
