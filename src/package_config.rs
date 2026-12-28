//! Configure the resources available to Pi without starting an agent session.
mod settings;
use crate::{
    Error,
    package_resources::KINDS,
    resource_paths,
    resources::{self, Resources},
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    process::ExitCode,
};

use settings::State;

const USAGE: &str = "typo config [-l] [--approve|--no-approve]";
#[derive(Clone)]
struct Item {
    path: PathBuf,
    canonical: std::cell::OnceCell<PathBuf>,
    base: PathBuf,
    source: String,
    scope: &'static str,
    package: bool,
    local_package: bool,
    file_package: bool,
    kind: &'static str,
    enabled: bool,
}
impl Item {
    fn key(&self) -> (&'static str, PathBuf) {
        (
            self.kind,
            self.canonical
                .get_or_init(|| {
                    self.path
                        .canonicalize()
                        .unwrap_or_else(|_| self.path.clone())
                })
                .clone(),
        )
    }
    /// Names come from files, packages among them: none may write to the terminal.
    fn name(&self) -> String {
        one_line(&self.raw_name())
    }
    fn group(&self) -> String {
        one_line(&self.raw_group())
    }
    fn raw_name(&self) -> String {
        if self.source == "builtin" {
            return self
                .path
                .to_string_lossy()
                .trim_start_matches("builtin:")
                .to_owned();
        }
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        let parent = self
            .path
            .parent()
            .and_then(Path::file_name)
            .unwrap_or_default()
            .to_string_lossy();
        if self.kind == "skills" && name == "SKILL.md" {
            parent.into_owned()
        } else if self.kind == "extensions" && parent != "extensions" {
            format!("{parent}/{name}")
        } else {
            name.into_owned()
        }
    }
    fn pattern(&self) -> String {
        if self.source == "builtin" {
            self.path.to_string_lossy().into_owned()
        } else {
            settings::relative(&self.base, &self.path)
        }
    }
    fn raw_group(&self) -> String {
        if self.package {
            return format!("{} ({})", self.source, self.scope);
        }
        if self.source == "builtin" {
            return "Built-in".into();
        }
        let scope = if self.scope == "user" {
            "User"
        } else {
            "Project"
        };
        if self.source != "auto" {
            return format!("{scope} settings");
        }
        let base = crate::path_input::home_dir()
            .and_then(|home| {
                self.base
                    .strip_prefix(home)
                    .ok()
                    .map(|rest| Path::new("~").join(rest))
            })
            .unwrap_or_else(|| self.base.clone());
        format!("{scope} ({}/)", base.display())
    }
}

fn one_line(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

fn list(r: &Resources) -> Vec<Item> {
    let mut output = Vec::new();
    let mut seen = HashSet::new();
    for kind in KINDS {
        if kind == "extensions" {
            for name in [
                "builtin:codemode",
                "builtin:llama.cpp",
                "builtin:mcp",
                "builtin:tool-search",
            ] {
                output.push(Item {
                    canonical: Default::default(),
                    path: name.into(),
                    base: PathBuf::new(),
                    source: "builtin".into(),
                    scope: "user",
                    package: false,
                    local_package: false,
                    file_package: false,
                    kind,
                    enabled: resource_paths::builtin_enabled(r, name),
                });
            }
        }
        for p in crate::package_resources::list(r, kind) {
            let local_package = crate::packages::is_local_source(&p.source);
            let item = Item {
                canonical: Default::default(),
                path: p.path,
                base: p.base,
                source: p.source,
                scope: p.scope,
                enabled: p.enabled,
                kind,
                package: true,
                local_package,
                file_package: p.file,
            };
            if seen.insert(item.key()) {
                output.push(item)
            }
        }
        for root in resource_paths::top_level_roots(r, kind, false) {
            let info = root.info(&root.path);
            let base = info["baseDir"]
                .as_str()
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    if info["scope"] == "user" {
                        r.agent.clone()
                    } else {
                        r.cwd.join(".pi")
                    }
                });
            let paths = if root.path.is_file() {
                vec![root.path.clone()]
            } else if root.agents {
                crate::package_resources::agent_skill_files(&root.path)
            } else if root.path.is_dir()
                && root.source == "auto"
                && matches!(kind, "prompts" | "themes")
            {
                let rules = crate::ignore::Rule::load(&root.path);
                let extension = if kind == "prompts" { "md" } else { "json" };
                root.path
                    .read_dir()
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|p| {
                        p.is_file()
                            && p.extension().is_some_and(|e| e == extension)
                            && !p
                                .file_name()
                                .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                            && !crate::ignore::Rule::ignores(p, &rules)
                    })
                    .collect()
            } else if root.path.is_dir() {
                crate::package_resources::resource_files(&root.path, kind)
            } else {
                continue;
            };
            for path in paths {
                let item = Item {
                    canonical: Default::default(),
                    enabled: root.enabled(&path),
                    path,
                    base: base.clone(),
                    source: info["source"].as_str().unwrap_or("auto").into(),
                    scope: if info["scope"] == "user" {
                        "user"
                    } else {
                        "project"
                    },
                    kind,
                    package: false,
                    local_package: false,
                    file_package: false,
                };
                if seen.insert(item.key()) {
                    output.push(item)
                }
            }
        }
    }
    output.sort_by_cached_key(|i| {
        (
            !i.package,
            i.scope != "user",
            i.source.clone(),
            i.base.clone(),
            KINDS.iter().position(|k| k == &i.kind),
            i.name().to_lowercase(),
        )
    });
    output
}

pub fn run(arguments: Vec<String>) -> Result<ExitCode, Error> {
    if arguments.iter().any(|s| s == "-h" || s == "--help") {
        println!(
            "Usage:\n  {USAGE}\n\nOpen the resource configuration TUI to enable or disable package resources.\nWithout -l, starts in global settings.\nPress Tab in the TUI to switch between global and project-local modes.\n\nOptions:\n  -l, --local       Edit project overrides (.pi/settings.json)\n  -a, --approve     Trust project-local files for this command with -l\n  -na, --no-approve Ignore project-local files for this command with -l"
        );
        return Ok(ExitCode::SUCCESS);
    }
    let mut local = false;
    let mut trust = None;
    for arg in arguments {
        match arg.as_str() {
            "-l" | "--local" => local = true,
            "-a" | "--approve" => trust = Some(true),
            "-na" | "--no-approve" => trust = Some(false),
            _ if arg.starts_with('-') => {
                return Err(format!(
                    "Unknown option {arg} for \"config\".\nUse \"typo --help\" or \"{USAGE}\"."
                )
                .into());
            }
            _ => return Err(format!("Unexpected argument {arg}.\nUsage: {USAGE}").into()),
        }
    }
    let cwd = std::env::current_dir()?;
    let mut resources = Resources::for_package_command(&cwd, trust)?;
    if local && !resources.trusted {
        return Err(
            "Project is not trusted. Use --approve to modify local resource config.".into(),
        );
    }
    #[cfg(any(unix, windows))]
    {
        let mut global = Resources::load(&cwd, Some(false))?;
        let mut preparation = crate::package_startup::Preparation::default();
        let args = typo::Args::default();
        preparation.run(&mut global, &args, false)?;
        resources.unavailable_packages = global.unavailable_packages.clone();
        preparation.run(&mut resources, &args, false)?;
        select(&resources, list(&global), local)?;
    }
    #[cfg(not(any(unix, windows)))]
    return Err("Resource configuration requires a terminal".into());
    Ok(ExitCode::SUCCESS)
}

#[cfg(any(unix, windows))]
fn select(r: &Resources, mut global: Vec<Item>, mut project: bool) -> Result<(), Error> {
    use crate::{
        modal::{self, Layout, Modal},
        terminal::{Key, Mode, Terminal},
    };
    let mut local = list(r);
    let global_base = r.agent.as_path();
    let project_base = r.cwd.join(".pi");
    let mut project_settings = r.project_settings.clone();
    let mut terminal = Terminal::open(Mode::ConfigSelector)?;
    let mut query = String::new();
    let mut index = 0usize;
    let mut inherited: HashMap<_, _> = global.iter().map(|i| (i.key(), i.enabled)).collect();
    loop {
        let items = if project { &mut local } else { &mut global };
        let search = query.to_lowercase();
        let matching: Vec<_> = items
            .iter()
            .enumerate()
            .filter(|(_, i)| {
                i.name().to_lowercase().contains(&search)
                    || i.kind.contains(&search)
                    || i.path.to_string_lossy().to_lowercase().contains(&search)
            })
            .map(|(i, _)| i)
            .collect();
        index = index.min(matching.len().saturating_sub(1));
        let mut lines = Vec::new();
        let mut item_rows = Vec::with_capacity(matching.len());
        let mut last_group = String::new();
        let mut last_type = "";
        let mut cursor = 0;
        for (position, &i) in matching.iter().enumerate() {
            let item = &items[i];
            let group = item.group();
            if group != last_group {
                let suffix = if project && item.scope == "user" {
                    " · inherited global"
                } else {
                    ""
                };
                lines.push((None, crate::canvas::bold_accent(&format!("{group}{suffix}"))));
                last_group = group;
                last_type = "";
            }
            if last_type != item.kind {
                lines.push((None, crate::canvas::muted(&format!(
                    "  {}{}",
                    item.kind[..1].to_uppercase(),
                    &item.kind[1..]
                ))));
                last_type = item.kind;
            }
            let state = if project {
                settings::state(&project_settings, item, &project_base)
            } else {
                State::Inherit
            };
            let (checkbox, suffix) = match state {
                State::Load => ("[+]", "  project load"),
                State::Unload => ("[-]", "  project unload"),
                State::Inherit => (
                    if item.enabled { "[x]" } else { "[ ]" },
                    if project && inherited.contains_key(&item.key()) {
                        "  inherited global"
                    } else {
                        ""
                    },
                ),
            };
            item_rows.push(lines.len());
            let selected = position == index;
            if selected {
                cursor = lines.len();
            }
            let row = format!("  {checkbox} {}{suffix}", item.name());
            // Inherited global resources are dimmed in project mode.
            let dimmed = project && state == State::Inherit;
            lines.push((Some((selected, dimmed)), row));
        }
        let layout = Layout::of(&terminal);
        let w = layout.width;
        let title = if project { "Project Local Resources" } else { "Global Resources" };
        let file = if project {
            ".pi/settings.json · inherited global resources are dimmed".to_owned()
        } else {
            global_base.join("settings.json").display().to_string()
        };
        let toggle = if project { "cycle inherit/+/-" } else { "toggle" };
        let cancel = terminal.key_label(Key::Cancel, "Esc").to_owned();
        let switch = if r.trusted {
            format!("{} {}   ", terminal.scope_key_label(), if project { "global" } else { "project" })
        } else {
            String::new()
        };
        let hint = [
            format!("Space {toggle}   {switch}{cancel} close"),
            format!("Space toggle   {switch}{cancel} close"),
            format!("Space toggle   {cancel} close"),
        ]
        .into_iter()
        .find(|hint| crate::width::visible_width(hint) <= w)
        .unwrap_or_else(|| format!("{cancel} close"));
        let mut screen = Modal {
            title: title.into(),
            counter: if matching.is_empty() { String::new() } else { format!("({}/{})", index + 1, matching.len()) },
            rows: vec![modal::search(&query, w)],
            min_rows: layout.rows,
            hint,
            ..Modal::default()
        };
        if layout.rows >= 8 {
            screen.rows.insert(0, crate::canvas::muted(&crate::session_picker::tail_ellipsis(&file, w)));
        }
        if matching.is_empty() {
            screen.rows.push(crate::canvas::muted("No resources found"));
        }
        screen.rows.resize(screen.rows.len() + layout.gap, String::new());
        let visible = layout.rows.saturating_sub(screen.rows.len()).max(1);
        let start = cursor
            .saturating_sub(visible / 2)
            .min(lines.len().saturating_sub(visible));
        for (item, text) in lines.iter().skip(start).take(visible) {
            screen.rows.push(match *item {
                Some((true, _)) => modal::choice(text, true, w),
                Some((false, true)) => crate::canvas::dim(&format!("  {text}")),
                Some((false, false)) => format!("  {text}"),
                None => text.clone(),
            });
        }
        screen.draw(&mut terminal)?;
        match terminal.key()? {
            Key::Cancel | Key::Interrupt | Key::Eof => return Ok(()),
            Key::Up => index = index.saturating_sub(1),
            Key::Down => index = index.saturating_add(1),
            Key::PageUp => {
                index = item_rows.partition_point(|&row| row < cursor.saturating_sub(visible))
            }
            Key::PageDown => {
                index = item_rows
                    .partition_point(|&row| row <= cursor.saturating_add(visible))
                    .saturating_sub(1)
            }
            Key::Scope if r.trusted => {
                project = !project;
                index = 0;
            }
            Key::Text(' ') | Key::Enter if !matching.is_empty() => {
                let item = &mut items[matching[index]];
                let inherited_enabled = inherited.get(&item.key()).copied();
                let base = if project {
                    project_base.as_path()
                } else {
                    global_base
                };
                let next = if project {
                    settings::state(&project_settings, item, base)
                        .next(inherited_enabled.unwrap_or(true))
                } else if item.enabled {
                    State::Unload
                } else {
                    State::Load
                };
                let updated = resources::update_json(base, "settings.json", |settings| {
                    settings::update(
                        settings,
                        item,
                        base,
                        project,
                        next,
                        inherited_enabled.is_some(),
                    )
                })?;
                item.enabled = match next {
                    State::Load => true,
                    State::Unload => false,
                    State::Inherit => inherited_enabled.unwrap_or(true),
                };
                if project {
                    project_settings = updated;
                } else {
                    let (key, enabled) = (item.key(), item.enabled);
                    inherited.insert(key.clone(), enabled);
                    if let Some(other) = local.iter_mut().find(|other| other.key() == key)
                        && settings::state(&project_settings, other, &project_base)
                            == State::Inherit
                    {
                        other.enabled = enabled;
                    }
                }
            }
            Key::Text(c) if !c.is_control() => {
                query.push(c);
                index = 0;
            }
            Key::Erase => {
                query.pop();
                index = 0;
            }
            Key::Paste => {
                query.push_str(&terminal.paste_line()?);
                index = 0;
            }
            Key::Clear => {
                query.clear();
                index = 0;
            }
            _ => {}
        }
    }
}
