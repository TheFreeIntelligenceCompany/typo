//! Local resource precedence, filters, and RPC provenance.
use crate::resources::Resources;
use json::{JsonValue as Value, object};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
};

struct Provenance {
    source: String,
    scope: &'static str,
    base: PathBuf,
    package_origin: bool,
}
pub struct Root<'a> {
    pub path: PathBuf,
    pub source: String,
    package_origin: bool,
    scope: &'static str,
    base: PathBuf,
    patterns: &'a Value,
    project_overrides: &'a Value,
    pub agents: bool,
    pub explicit: bool,
    provenance: Option<Rc<HashMap<PathBuf, Provenance>>>,
}
/// Source metadata for a path supplied by an extension's `resources_discover`
/// handler. Pi labels these as temporary top-level resources owned by the
/// extension that returned them.
pub fn discovered_info(path: &Path, source: &str, base_dir: Option<&Path>) -> Value {
    let mut info = object! {path:path.to_string_lossy().as_ref(),source:source,scope:"temporary",origin:"top-level"};
    if let Some(base) = base_dir {
        info["baseDir"] = base.to_string_lossy().as_ref().into();
    }
    info
}

impl Root<'_> {
    pub fn scope_is_discovered(&self) -> bool {
        self.scope != "temporary"
    }
    pub fn info(&self, path: &Path) -> Value {
        if let Some(source) = self.provenance.as_ref().and_then(|paths| paths.get(path)) {
            return object! {
                path: path.to_string_lossy().as_ref(), source: source.source.as_str(),
                scope: source.scope, origin: if source.package_origin { "package" } else { "top-level" },
                baseDir: source.base.to_string_lossy().as_ref()
            };
        }
        let mut info = object! {path:path.to_string_lossy().as_ref(),source:self.source.as_str(),scope:self.scope,origin:if self.package_origin {"package"} else {"top-level"}};
        if self.source == "auto" || self.package_origin {
            info["baseDir"] = self.base.to_string_lossy().as_ref().into();
        } else if (self.explicit || self.scope == "temporary")
            && self.source != "cli"
            && let Some(parent) = path.parent()
        {
            info["baseDir"] = parent.to_string_lossy().as_ref().into();
        }
        info
    }
    pub fn enabled(&self, path: &Path) -> bool {
        if let Some(enabled) = exact_override(self.project_overrides, path) {
            return enabled;
        }
        let mut include = false;
        let mut included = false;
        let mut excluded = false;
        let mut forced = false;
        for entry in self.patterns.members().filter_map(Value::as_str) {
            let (op, pat) = if entry.starts_with(['!', '+', '-']) {
                entry.split_at(1)
            } else if self.source == "local" && entry.contains(['*', '?']) {
                ("", entry)
            } else {
                continue;
            };
            let exact = op == "+" || op == "-";
            let glob = glob::Pattern::new(pat).ok();
            let matches = |candidate: &Path| {
                let relative = candidate.strip_prefix(&self.base).unwrap_or(candidate);
                if exact {
                    let normalized = Path::new(pat.strip_prefix("./").unwrap_or(pat));
                    return normalized == relative || normalized == candidate;
                }
                let options = glob::MatchOptions {
                    case_sensitive: true,
                    require_literal_separator: true,
                    require_literal_leading_dot: true,
                };
                let name = candidate.file_name().map(Path::new);
                glob.as_ref().is_some_and(|g| {
                    [Some(relative), Some(candidate), name]
                        .into_iter()
                        .flatten()
                        .any(|s| g.matches_path_with(s, options))
                })
            };
            let hit =
                matches(path) || (path.ends_with("SKILL.md") && path.parent().is_some_and(matches));
            match op {
                "-" if hit => return false,
                "+" => forced |= hit,
                "!" => excluded |= hit,
                "" => {
                    include = true;
                    included |= hit;
                }
                _ => {}
            }
        }
        forced || ((!include || included) && !excluded)
    }
}
pub(crate) fn exact_override(entries: &Value, path: &Path) -> Option<bool> {
    entries
        .members()
        .filter_map(Value::as_str)
        .filter_map(|entry| {
            let (enabled, target) = if let Some(s) = entry.strip_prefix('+') {
                (true, s)
            } else if let Some(s) = entry.strip_prefix('-').or_else(|| entry.strip_prefix('!')) {
                (false, s)
            } else {
                return None;
            };
            (Path::new(target) == path).then_some(enabled)
        })
        .next_back()
}
pub(crate) fn builtin_enabled(r: &Resources, name: &str) -> bool {
    let path = Path::new(name);
    exact_override(&r.project_settings["extensions"], path)
        .or_else(|| exact_override(&r.user_settings["extensions"], path))
        .unwrap_or(true)
}
fn resolve(base: &Path, entry: &str) -> PathBuf {
    if let Ok(tail) = Path::new(entry.trim()).strip_prefix("~")
        && let Some(home) = crate::path_input::home_dir()
    {
        home.join(tail)
    } else {
        base.join(entry.trim())
    }
}

pub fn roots<'a>(r: &'a Resources, kind: &str, disabled: bool, extra: &[String]) -> Vec<Root<'a>> {
    let mut cli = crate::package_resources::temporary(r, kind);
    let configured = if disabled && cli.is_empty() {
        Vec::new()
    } else {
        crate::package_resources::list(r, kind)
    };
    if !cli.is_empty() {
        let by_path: std::collections::HashMap<_, _> = configured
            .iter()
            .map(|entry| (&entry.path, entry))
            .collect();
        // CLI entries load first, while the configured source retains provenance for shared paths.
        for entry in &mut cli {
            if let Some(original) = by_path.get(&entry.path) {
                entry.source = original.source.clone();
                entry.scope = original.scope;
                entry.base = original.base.clone();
            }
        }
    }
    let to_root = |entry: crate::package_resources::PackageResource| {
        let cli_override = entry.scope == "temporary" && matches!(kind, "extensions" | "skills");
        Root {
            path: entry.path,
            source: if cli_override {
                "cli".into()
            } else {
                entry.source
            },
            scope: entry.scope,
            package_origin: !cli_override,
            base: entry.base,
            patterns: &Value::Null,
            project_overrides: &Value::Null,
            agents: false,
            explicit: false,
            provenance: None,
        }
    };
    // Pi precedence (package-manager resourcePrecedenceRank + loader merge):
    // CLI/temporary first, then project local/auto, user local/auto, then
    // configured packages, and raw --skill/--prompt-template/--theme paths last.
    let mut roots: Vec<_> = cli
        .into_iter()
        .filter(|entry| entry.enabled)
        .map(&to_root)
        .collect();
    roots.extend(top_level_roots(r, kind, disabled));
    if !disabled {
        roots.extend(
            configured
                .into_iter()
                .filter(|entry| entry.enabled)
                .map(&to_root),
        );
    }
    if !extra.is_empty() {
        let provenance = (kind == "skills").then(|| Rc::new(explicit_skill_provenance(r)));
        let user_skills = r.agent.join("skills");
        let project_skills = r.cwd.join(".pi").join("skills");
        for entry in extra {
            let path = resolve(&r.cwd, entry);
            let scope = if kind == "skills" && path.starts_with(&user_skills) {
                "user"
            } else if kind == "skills" && path.starts_with(&project_skills) {
                "project"
            } else {
                "temporary"
            };
            roots.push(Root {
                path,
                source: "local".into(),
                package_origin: false,
                scope,
                base: r.cwd.clone(),
                patterns: &Value::Null,
                project_overrides: &Value::Null,
                agents: false,
                explicit: true,
                provenance: provenance.clone(),
            });
        }
    }
    roots
}

fn explicit_skill_provenance(r: &Resources) -> HashMap<PathBuf, Provenance> {
    // Pi retains metadata from automatic discovery even with --no-skills.
    // Explicit files excluded by ignores or a parent SKILL.md fall back to local provenance.
    let mut provenance = HashMap::new();
    for root in top_level_roots(r, "skills", false) {
        let paths = if root.path.is_dir() {
            crate::skills::discovered_paths(&root.path, root.agents)
        } else if root.path.is_file() {
            vec![root.path.clone()]
        } else {
            continue;
        };
        for path in paths {
            provenance.entry(path).or_insert_with(|| Provenance {
                source: root.source.clone(),
                scope: root.scope,
                base: root.base.clone(),
                package_origin: root.package_origin,
            });
        }
    }
    provenance
}

pub(crate) fn top_level_roots<'a>(r: &'a Resources, kind: &str, disabled: bool) -> Vec<Root<'a>> {
    let mut roots = Vec::new();
    let home_agents = r
        .home
        .clone()
        .or_else(crate::path_input::home_dir)
        .map(|home| home.join(".agents"));
    let home_real = home_agents.as_ref().and_then(|p| p.canonicalize().ok());
    if !disabled {
        for (scope, base, patterns) in [
            ("project", r.cwd.join(".pi"), &r.project_settings[kind]),
            ("user", r.agent.clone(), &r.user_settings[kind]),
        ] {
            if scope == "project" && !r.trusted {
                continue;
            }
            let project_overrides = if scope == "user" {
                &r.project_settings[kind]
            } else {
                &Value::Null
            };
            for entry in patterns
                .members()
                .filter_map(Value::as_str)
                .filter(|s| !s.starts_with(['!', '+', '-']) && !s.contains(['*', '?']))
            {
                roots.push(Root {
                    path: resolve(&base, entry),
                    scope,
                    source: "local".into(),
                    package_origin: false,
                    base: base.clone(),
                    patterns,
                    project_overrides,
                    agents: false,
                    explicit: false,
                    provenance: None,
                });
            }
            roots.push(Root {
                path: base.join(kind),
                base,
                scope,
                source: "auto".into(),
                package_origin: false,
                patterns,
                project_overrides,
                agents: false,
                explicit: false,
                provenance: None,
            });
            if kind != "skills" {
                continue;
            }
            let mut add_agents = |base: PathBuf| {
                roots.push(Root {
                    path: base.join(kind),
                    scope,
                    source: "auto".into(),
                    package_origin: false,
                    base,
                    patterns,
                    project_overrides,
                    agents: true,
                    explicit: false,
                    provenance: None,
                })
            };
            if scope == "user" {
                if let Some(p) = &home_agents {
                    add_agents(p.clone());
                }
            } else {
                for dir in r.cwd.ancestors() {
                    let p = dir.join(".agents");
                    if home_agents.as_ref() != Some(&p)
                        && home_real
                            .as_ref()
                            .is_none_or(|home| p.canonicalize().ok().as_ref() != Some(home))
                    {
                        add_agents(p);
                    }
                    if dir.join(".git").exists() {
                        break;
                    }
                }
            }
        }
    }
    roots
}
