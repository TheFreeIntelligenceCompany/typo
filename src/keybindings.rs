//! User-defined Unix terminal shortcuts from Pi's keybindings.json.
use crate::terminal::{EditKey as Edit, EditorEvent, Key};
use std::collections::{HashMap, HashSet};

const EDITOR: &[(&str, Key)] = &[
    // Pi's focused editor dispatches dedicated history bindings before app actions.
    (
        "tui.editor.historyPrevious",
        Key::Edit(Edit::HistoryPrevious),
    ),
    ("tui.editor.historyNext", Key::Edit(Edit::HistoryNext)),
    (
        "app.thinking.cycle",
        Key::Edit(Edit::App(EditorEvent::CycleThinking)),
    ),
    (
        "app.model.cycleForward",
        Key::Edit(Edit::App(EditorEvent::CycleModel(
            crate::model_scope::Direction::Forward,
        ))),
    ),
    (
        "app.model.cycleBackward",
        Key::Edit(Edit::App(EditorEvent::CycleModel(
            crate::model_scope::Direction::Backward,
        ))),
    ),
    (
        "app.model.select",
        Key::Edit(Edit::App(EditorEvent::SelectModel)),
    ),
    (
        "app.message.copy",
        Key::Edit(Edit::App(EditorEvent::CopyMessage)),
    ),
    (
        "app.session.tree",
        Key::Edit(Edit::App(EditorEvent::SessionCommand("/tree"))),
    ),
    (
        "app.session.new",
        Key::Edit(Edit::App(EditorEvent::SessionCommand("/new"))),
    ),
    (
        "app.session.fork",
        Key::Edit(Edit::App(EditorEvent::SessionCommand("/fork"))),
    ),
    (
        "app.session.resume",
        Key::Edit(Edit::App(EditorEvent::SessionCommand("/resume"))),
    ),
    ("app.interrupt", Key::Cancel),
    ("app.clear", Key::Interrupt),
    ("app.exit", Key::Delete),
    ("app.editor.external", Key::Edit(Edit::External)),
    ("tui.editor.undo", Key::Edit(Edit::Undo)),
    ("tui.editor.deleteToLineEnd", Key::Edit(Edit::KillEnd)),
    ("tui.editor.deleteToLineStart", Key::Clear),
    ("tui.editor.deleteWordBackward", Key::WordErase),
    (
        "tui.editor.deleteWordForward",
        Key::Edit(Edit::KillWordForward),
    ),
    ("tui.editor.deleteCharBackward", Key::Erase),
    (
        "tui.editor.deleteCharForward",
        Key::Edit(Edit::DeleteForward),
    ),
    ("tui.editor.yank", Key::Edit(Edit::Yank)),
    ("tui.editor.yankPop", Key::Edit(Edit::YankPop)),
    ("tui.editor.cursorLineStart", Key::Home),
    ("tui.editor.cursorLineEnd", Key::End),
    ("tui.editor.cursorWordLeft", Key::Edit(Edit::WordLeft)),
    ("tui.editor.cursorWordRight", Key::Edit(Edit::WordRight)),
    ("tui.input.newLine", Key::Edit(Edit::Newline)),
    ("tui.input.submit", Key::Enter),
    ("tui.input.tab", Key::Scope),
    ("tui.editor.cursorUp", Key::Up),
    ("tui.editor.cursorDown", Key::Down),
    ("tui.editor.cursorRight", Key::Right),
    ("tui.editor.cursorLeft", Key::Left),
    ("tui.editor.pageUp", Key::PageUp),
    ("tui.editor.pageDown", Key::PageDown),
    ("tui.editor.jumpForward", Key::Edit(Edit::JumpForward)),
    ("tui.editor.jumpBackward", Key::Edit(Edit::JumpBackward)),
];

const SELECTOR: &[(&str, Key)] = &[
    ("tui.select.up", Key::Up),
    ("tui.select.down", Key::Down),
    ("tui.select.pageUp", Key::PageUp),
    ("tui.select.pageDown", Key::PageDown),
    ("tui.select.confirm", Key::Enter),
    ("tui.select.cancel", Key::Cancel),
];

fn configured<'a>(config: &'a json::JsonValue, name: &str) -> &'a json::JsonValue {
    let legacy = match name {
        "app.models.save" | "app.thinking.save" => name,
        "tui.select.up" => "selectUp",
        "tui.select.down" => "selectDown",
        "tui.select.pageUp" => "selectPageUp",
        "tui.select.pageDown" => "selectPageDown",
        "tui.select.confirm" => "selectConfirm",
        "tui.select.cancel" => "selectCancel",
        "app.thinking.cycle" => "cycleThinkingLevel",
        "app.model.cycleForward" => "cycleModelForward",
        "app.model.cycleBackward" => "cycleModelBackward",
        "app.model.select" => "selectModel",
        "app.tree.foldOrUp" => "treeFoldOrUp",
        "app.tree.unfoldOrDown" => "treeUnfoldOrDown",
        "app.tree.editLabel" => "treeEditLabel",
        "app.tree.toggleLabelTimestamp" => "treeToggleLabelTimestamp",
        "app.session.new" => "newSession",
        "app.editor.external" => "externalEditor",
        "app.message.copy" => "copyMessage",
        "app.tools.expand" => "expandTools",
        "app.thinking.toggle" => "toggleThinking",
        "app.session.toggleNamedFilter" => "toggleSessionNamedFilter",
        "app.session.togglePath" => "toggleSessionPath",
        "app.session.toggleSort" => "toggleSessionSort",
        "tui.editor.historyPrevious" | "tui.editor.historyNext" => name,
        _ => name.rsplit('.').next().unwrap_or(name),
    };
    if config.has_key(name) {
        &config[name]
    } else {
        &config[legacy]
    }
}

const RESERVED: &[(&str, &[&str])] = &[
    ("app.interrupt", &["escape"]),
    ("app.clear", &["ctrl+c"]),
    ("app.exit", &["ctrl+d"]),
    ("app.suspend", &["ctrl+z"]),
    ("app.thinking.cycle", &["shift+tab"]),
    ("app.model.cycleForward", &["ctrl+p"]),
    ("app.model.cycleBackward", &["shift+ctrl+p"]),
    ("app.model.select", &["ctrl+l"]),
    ("app.tools.expand", &["ctrl+o"]),
    ("app.thinking.toggle", &["ctrl+t"]),
    ("app.editor.external", &["ctrl+g"]),
    ("app.message.copy", &["ctrl+x"]),
    ("app.message.followUp", &["alt+enter"]),
    ("app.message.dequeue", &["alt+up"]),
    ("tui.input.submit", &["enter"]),
    ("tui.select.confirm", &["enter"]),
    ("tui.select.cancel", &["escape", "ctrl+c"]),
    ("tui.input.copy", &["ctrl+c"]),
    ("tui.editor.deleteToLineEnd", &["ctrl+k"]),
];

pub struct Bindings {
    actions: Vec<(&'static str, Key)>,
    labels: HashMap<usize, String>,
    custom: HashMap<Vec<u8>, usize>,
    menu_keys: HashMap<Vec<u8>, Key>,
    replaced: HashSet<usize>,
    config: json::JsonValue,
    shortcuts: Vec<json::JsonValue>,
    shortcut_keys: HashMap<Vec<u8>, usize>,
    shortcut_labels: Vec<(String, String)>,
}

impl Bindings {
    pub fn load(mode: crate::terminal::Mode) -> Self {
        let config = crate::resources::agent_dir()
            .and_then(|dir| crate::keybinding_config::load(&dir))
            .unwrap_or(json::JsonValue::Null);
        let mut actions = if mode.is_selector() { SELECTOR } else { EDITOR }.to_vec();
        if mode == crate::terminal::Mode::SessionSelector {
            actions.extend([
                ("app.session.toggleNamedFilter", Key::Named),
                ("app.session.togglePath", Key::Path),
                ("app.session.toggleSort", Key::Sort),
            ]);
        }
        use crate::editor_viewport::Scroll;
        let scroll_actions: &[(&str, Scroll, &[&str])] = &[
            ("tui.altScreen.pageUp", Scroll::PageUp, &["pageUp"]),
            ("tui.altScreen.pageDown", Scroll::PageDown, &["pageDown"]),
            ("tui.altScreen.top", Scroll::Top, &["home"]),
            ("tui.altScreen.bottom", Scroll::Bottom, &["end"]),
            (
                "tui.altScreen.previousPrompt",
                Scroll::PreviousPrompt,
                &["ctrl+shift+up", "ctrl+up"],
            ),
            (
                "tui.altScreen.nextPrompt",
                Scroll::NextPrompt,
                &["ctrl+shift+down", "ctrl+down"],
            ),
            ("tui.altScreen.halfPageUp", Scroll::HalfUp, &[]),
            ("tui.altScreen.halfPageDown", Scroll::HalfDown, &[]),
            ("tui.altScreen.lineUp", Scroll::LineUp, &[]),
            ("tui.altScreen.lineDown", Scroll::LineDown, &[]),
        ];
        if matches!(
            mode,
            crate::terminal::Mode::FullscreenEditor | crate::terminal::Mode::InlineEditor
        ) {
            actions.push((
                "app.tools.expand",
                Key::Edit(Edit::App(EditorEvent::ExpandTools)),
            ));
            actions.push(("app.message.followUp", Key::Edit(Edit::FollowUp)));
            actions.push((
                "app.message.dequeue",
                Key::Edit(Edit::App(EditorEvent::Dequeue)),
            ));
            actions.push((
                "app.thinking.toggle",
                Key::Edit(Edit::App(EditorEvent::ToggleThinking)),
            ));
        }
        if mode == crate::terminal::Mode::FullscreenEditor {
            actions.splice(
                0..0,
                scroll_actions
                    .iter()
                    .map(|(name, action, _)| (*name, Key::Edit(Edit::Scroll(*action)))),
            );
        }
        let dialog = matches!(
            mode,
            crate::terminal::Mode::DialogInput | crate::terminal::Mode::DialogEditor
        );
        if dialog {
            actions.splice(
                0..0,
                [
                    ("tui.select.confirm", Key::Enter),
                    ("tui.select.cancel", Key::Cancel),
                ],
            );
        }
        if mode == crate::terminal::Mode::TreeSelector {
            actions.extend([
                ("app.tree.editLabel", Key::Text('L')),
                ("app.tree.toggleLabelTimestamp", Key::Text('T')),
                ("app.tree.foldOrUp", Key::TreeFold(true)),
                ("app.tree.unfoldOrDown", Key::TreeFold(false)),
                ("app.tree.filter.default", Key::TreeFilter(0)),
                ("app.tree.filter.noTools", Key::TreeFilter(1)),
                ("app.tree.filter.userOnly", Key::TreeFilter(2)),
                ("app.tree.filter.labeledOnly", Key::TreeFilter(3)),
                ("app.tree.filter.all", Key::TreeFilter(4)),
                ("app.tree.filter.cycleForward", Key::TreeCycle(true)),
                ("app.tree.filter.cycleBackward", Key::TreeCycle(false)),
                ("app.message.copy", Key::TreeCopy),
            ]);
        }
        if mode == crate::terminal::Mode::ScopedModels {
            actions.extend([
                ("app.models.enableAll", Key::ModelsEnable(true)),
                ("app.models.clearAll", Key::ModelsEnable(false)),
                ("app.models.toggleProvider", Key::ModelProvider),
                ("app.models.reorderUp", Key::ModelReorder(true)),
                ("app.models.reorderDown", Key::ModelReorder(false)),
                ("app.models.save", Key::Sort),
            ]);
        }
        if mode == crate::terminal::Mode::ModelSelector {
            actions.push(("app.models.save", Key::Sort));
            actions.insert(0, ("tui.input.tab", Key::Scope));
        }
        if mode == crate::terminal::Mode::ConfigSelector {
            actions.insert(0, ("tui.input.tab", Key::Scope));
        }
        if mode == crate::terminal::Mode::ThinkingSelector {
            actions.insert(0, ("app.thinking.save", Key::Sort));
        }
        let mut menu_keys = HashMap::new();
        if matches!(
            mode,
            crate::terminal::Mode::InlineEditor | crate::terminal::Mode::FullscreenEditor
        ) {
            for (action, default, key) in [
                ("tui.select.cancel", "escape", Key::Cancel),
                ("tui.select.up", "up", Key::Up),
                ("tui.select.down", "down", Key::Down),
                ("tui.input.tab", "tab", Key::Scope),
                ("tui.select.confirm", "enter", Key::Enter),
            ] {
                let setting = configured(&config, action);
                let names = if setting.is_array() {
                    setting.members().filter_map(|v| v.as_str()).collect()
                } else {
                    vec![setting.as_str().unwrap_or(default)]
                };
                for bytes in names.into_iter().flat_map(encodings) {
                    menu_keys.entry(bytes).or_insert(key);
                }
            }
        }
        let mut bindings = Self {
            menu_keys,
            actions,
            config,
            labels: HashMap::new(),
            custom: HashMap::new(),
            replaced: HashSet::new(),
            shortcuts: Vec::new(),
            shortcut_keys: HashMap::new(),
            shortcut_labels: Vec::new(),
        };
        for (index, &(name, _)) in bindings.actions.iter().enumerate() {
            let value = configured(&bindings.config, name);
            let keys = if let Some(key) = value.as_str() {
                vec![key]
            } else if value.is_array() && value.members().all(|v| v.is_string()) {
                value.members().filter_map(|v| v.as_str()).collect()
            } else if let Some((_, _, defaults)) =
                scroll_actions.iter().find(|(action, _, _)| *action == name)
            {
                defaults.to_vec()
            } else {
                continue;
            };
            bindings.replaced.insert(index);
            let mut labels = Vec::new();
            for key in keys {
                let encodings = encodings(key);
                if !encodings.is_empty() && !key.chars().any(char::is_control) {
                    labels.push(key);
                }
                for encoding in encodings {
                    bindings.custom.entry(encoding).or_insert(index);
                }
            }
            bindings.labels.insert(
                index,
                if labels.is_empty() {
                    "unbound".into()
                } else {
                    labels.join("/")
                },
            );
        }
        bindings
    }

    pub fn set_shortcuts(&mut self, shortcuts: &[json::JsonValue]) {
        if shortcuts == self.shortcuts {
            return;
        }
        self.shortcuts = shortcuts.to_owned();
        self.shortcut_keys.clear();
        self.shortcut_labels.clear();
        let mut reserved = HashSet::new();
        for &(action, defaults) in RESERVED {
            let setting = configured(&self.config, action);
            let keys = if let Some(key) = setting.as_str() {
                vec![key]
            } else if setting.is_array() && setting.members().all(|v| v.is_string()) {
                setting.members().filter_map(|k| k.as_str()).collect()
            } else {
                defaults.to_vec()
            };
            reserved.extend(keys.into_iter().flat_map(encodings));
        }
        for (i, shortcut) in shortcuts.iter().enumerate() {
            let Some(key) = shortcut["key"].as_str() else {
                continue;
            };
            if key.chars().any(char::is_control) {
                continue;
            }
            let codes = encodings(key);
            if codes.is_empty() || codes.iter().any(|code| reserved.contains(code)) {
                continue;
            }
            self.shortcut_keys
                .extend(codes.into_iter().map(|code| (code, i)));
            let description = shortcut["description"]
                .as_str()
                .unwrap_or("")
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            self.shortcut_labels.push((format_keys(key, true), description));
        }
    }
    pub fn active(&self) -> bool {
        !self.replaced.is_empty() || !self.shortcut_keys.is_empty()
    }
    pub fn label<'a>(&'a self, key: Key, fallback: &'a str) -> &'a str {
        self.actions
            .iter()
            .position(|(_, k)| *k == key)
            .and_then(|index| self.labels.get(&index))
            .map(String::as_str)
            .unwrap_or(fallback)
    }
    pub fn print_hotkeys(&self) {
        use crate::model_scope::Direction;
        println!("Keyboard Shortcuts");
        type Shortcut = (Key, &'static str, &'static str);
        let sections: &[(&str, &[Shortcut])] = &[
            (
                "Navigation",
                &[
                    (Key::Up, "Up", "Move up / previous history entry"),
                    (Key::Down, "Down", "Move down / next history entry"),
                    (Key::Left, "Left / Ctrl+B", "Move left"),
                    (Key::Right, "Right / Ctrl+F", "Move right"),
                    (
                        Key::Edit(Edit::WordLeft),
                        "Alt+Left / Ctrl+Left / Alt+B",
                        "Previous word",
                    ),
                    (
                        Key::Edit(Edit::WordRight),
                        "Alt+Right / Ctrl+Right / Alt+F",
                        "Next word",
                    ),
                    (Key::Home, "Home / Ctrl+A", "Start of line"),
                    (Key::End, "End / Ctrl+E", "End of line"),
                    (
                        Key::Edit(Edit::JumpForward),
                        "Ctrl+]",
                        "Jump forward to character",
                    ),
                    (
                        Key::Edit(Edit::JumpBackward),
                        "Ctrl+Alt+]",
                        "Jump backward to character",
                    ),
                    (Key::PageUp, "PageUp", "Scroll up by page"),
                    (Key::PageDown, "PageDown", "Scroll down by page"),
                ],
            ),
            (
                "Editing",
                &[
                    (Key::Enter, "Enter", "Send message"),
                    (Key::Edit(Edit::Newline), "Shift+Enter / Ctrl+J", "New line"),
                    (Key::Edit(Edit::FollowUp), "Alt+Enter", "Submit when idle"),
                    (
                        Key::Edit(Edit::App(EditorEvent::Dequeue)),
                        "Alt+Up",
                        "Restore queued messages",
                    ),
                    (
                        Key::WordErase,
                        "Ctrl+W / Alt+Backspace",
                        "Delete word backwards",
                    ),
                    (
                        Key::Edit(Edit::KillWordForward),
                        "Alt+D / Alt+Delete",
                        "Delete word forwards",
                    ),
                    (Key::Clear, "Ctrl+U", "Delete to start of line"),
                    (Key::Edit(Edit::KillEnd), "Ctrl+K", "Delete to end of line"),
                    (
                        Key::Edit(Edit::Yank),
                        "Ctrl+Y",
                        "Paste the most-recently-deleted text",
                    ),
                    (
                        Key::Edit(Edit::YankPop),
                        "Alt+Y",
                        "Cycle through the deleted text after pasting",
                    ),
                    (Key::Edit(Edit::Undo), "Ctrl+-", "Undo"),
                ],
            ),
            (
                "Other",
                &[
                    (
                        Key::Interrupt,
                        "Ctrl+C",
                        "Clear editor / press twice to exit",
                    ),
                    (Key::Delete, "Ctrl+D", "Exit when editor is empty"),
                    (
                        Key::Edit(Edit::App(EditorEvent::CycleThinking)),
                        "Shift+Tab",
                        "Cycle thinking level",
                    ),
                    (
                        Key::Edit(Edit::App(EditorEvent::ToggleThinking)),
                        "Ctrl+T",
                        "Toggle thinking block visibility",
                    ),
                    (
                        Key::Edit(Edit::App(EditorEvent::ExpandTools)),
                        "Ctrl+O",
                        "Toggle tool output expansion",
                    ),
                    (
                        Key::Edit(Edit::App(EditorEvent::CycleModel(Direction::Forward))),
                        "Ctrl+P",
                        "Cycle models forward",
                    ),
                    (
                        Key::Edit(Edit::App(EditorEvent::CycleModel(Direction::Backward))),
                        "Ctrl+Shift+P",
                        "Cycle models backward",
                    ),
                    (
                        Key::Edit(Edit::App(EditorEvent::SelectModel)),
                        "Ctrl+L",
                        "Open model selector",
                    ),
                    (
                        Key::Edit(Edit::External),
                        "Ctrl+G",
                        "Edit message in external editor",
                    ),
                    (
                        Key::Edit(Edit::App(EditorEvent::CopyMessage)),
                        "Ctrl+X",
                        "Copy last assistant message",
                    ),
                ],
            ),
        ];
        for (title, rows) in sections {
            println!("\n{title}");
            for &(key, default, description) in *rows {
                println!(
                    "{:<34} {description}",
                    format_keys(self.label(key, default), true)
                );
            }
        }
        for (key, description) in [
            ("/", "Slash commands"),
            ("!", "Run bash command"),
            ("!!", "Run bash command (excluded from context)"),
        ] {
            println!("{key:<34} {description}");
        }
        if !self.shortcut_labels.is_empty() {
            println!("\nExtensions");
            for (key, description) in &self.shortcut_labels {
                println!("{key:<34} {description}");
            }
        }
    }
    pub fn menu_action(&self, bytes: &[u8]) -> Option<Key> {
        let normalized = bytes
            .strip_prefix(b"\x1b[")
            .and_then(crate::terminal::KittyKey::parse_shortcut)
            .map(|k| k.shortcut_encoding());
        self.menu_keys
            .get(bytes)
            .or_else(|| self.menu_keys.get(normalized.as_deref()?))
            .copied()
    }
    pub fn resolve(&self, bytes: &[u8], fallback: Key) -> Key {
        if matches!(fallback, Key::Paste | Key::Resize | Key::Eof) {
            return fallback;
        }
        let normalized = bytes
            .strip_prefix(b"\x1b[")
            .and_then(crate::terminal::KittyKey::parse_shortcut)
            .map(|key| key.shortcut_encoding());
        let lookup = |bindings: &HashMap<Vec<u8>, usize>| {
            bindings
                .get(bytes)
                .or_else(|| bindings.get(normalized.as_deref()?))
                .copied()
        };
        if let Some(index) = lookup(&self.shortcut_keys) {
            return Key::Edit(Edit::App(EditorEvent::Shortcut(index)));
        }
        let default = self
            .actions
            .iter()
            .position(|(_, action)| *action == fallback);
        let custom = lookup(&self.custom);
        if let Some(i) = default.filter(|i| !self.replaced.contains(i))
            && custom.is_none_or(|c| i < c)
        {
            return fallback;
        }
        if let Some(i) = custom {
            return self.actions[i].1;
        }
        if default.is_some() {
            Key::Ignore
        } else {
            fallback
        }
    }
}

pub(crate) fn format_keys(value: &str, capitalize: bool) -> String {
    value
        .split('/')
        .map(|key| {
            key.trim()
                .split('+')
                .map(|part| {
                    let mut text = if cfg!(target_os = "macos") && part.eq_ignore_ascii_case("alt") {
                        "option".to_owned()
                    } else {
                        part.to_owned()
                    };
                    if capitalize && let Some(first) = text.get_mut(..1) {
                        first.make_ascii_uppercase();
                    }
                    text
                })
                .collect::<Vec<_>>()
                .join("+")
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn encodings(key: &str) -> Vec<Vec<u8>> {
    let (prefix, name) = key.rsplit_once('+').unwrap_or(("", key));
    let mut mods = 0;
    for modifier in prefix.split('+').filter(|s| !s.is_empty()) {
        mods |= match modifier {
            "shift" => 1,
            "alt" => 2,
            "ctrl" => 4,
            "super" => 8,
            _ => return vec![],
        };
    }
    let mut result = Vec::new();
    if name == "tab" && mods == 1 {
        result.push(b"\x1b[Z".to_vec());
    }
    if matches!(name, "enter" | "return") && mods == 0 {
        result.push(b"\x1bOM".to_vec());
    }
    match (name, mods) {
        ("f1", 0) => result.push(b"\x1b[11~".to_vec()),
        ("f2", 0) => result.push(b"\x1b[12~".to_vec()),
        ("f3", 0) => result.push(b"\x1b[13~".to_vec()),
        ("f4", 0) => result.push(b"\x1b[14~".to_vec()),
        ("home", 4) => result.push(b"\x1b[7^".to_vec()),
        ("end", 4) => result.push(b"\x1b[8^".to_vec()),
        ("pageUp" | "pageup", 4) => result.push(b"\x1b[5^".to_vec()),
        ("pageDown" | "pagedown", 4) => result.push(b"\x1b[6^".to_vec()),
        ("up", 4) => result.push(b"\x1bOa".to_vec()),
        ("down", 4) => result.push(b"\x1bOb".to_vec()),
        ("left", 4) => result.push(b"\x1bOd".to_vec()),
        ("right", 4) => result.push(b"\x1bOc".to_vec()),
        ("backspace", 2) => result.push(b"\x1b\x08".to_vec()),
        ("backspace", 4) if crate::terminal::is_windows_terminal_session() => result.push(vec![8]),
        ("backspace", 0) if !crate::terminal::is_windows_terminal_session() => result.push(vec![8]),
        _ => {}
    }
    let special = match name {
        "f1" => Some(('P', 57364)),
        "f2" => Some(('Q', 57365)),
        "f3" => Some(('R', 57366)),
        "f4" => Some(('S', 57367)),
        "up" => Some(('A', 57352)),
        "down" => Some(('B', 57353)),
        "right" => Some(('C', 57351)),
        "left" => Some(('D', 57350)),
        "home" => Some(('H', 57356)),
        "end" => Some(('F', 57357)),
        _ => None,
    };
    let code = if let Some((letter, code)) = special {
        if mods == 0 {
            result.push(format!("\x1b[{letter}").into_bytes());
            result.push(format!("\x1bO{letter}").into_bytes());
            if matches!(name, "home" | "end") {
                for n in if name == "home" { [1, 7] } else { [4, 8] } {
                    result.push(format!("\x1b[{n}~").into_bytes());
                }
            }
        } else {
            result.push(format!("\x1b[1;{}{letter}", mods + 1).into_bytes());
        }
        code
    } else {
        let tilde = match name {
            "f5" => Some((15, 57368)),
            "f6" => Some((17, 57369)),
            "f7" => Some((18, 57370)),
            "f8" => Some((19, 57371)),
            "f9" => Some((20, 57372)),
            "f10" => Some((21, 57373)),
            "f11" => Some((23, 57374)),
            "f12" => Some((24, 57375)),
            "delete" => Some((3, 57349)),
            "insert" => Some((2, 57348)),
            "pageUp" | "pageup" => Some((5, 57354)),
            "pageDown" | "pagedown" => Some((6, 57355)),
            _ => None,
        };
        if let Some((n, code)) = tilde {
            let suffix = if mods == 0 {
                String::new()
            } else {
                format!(";{}", mods + 1)
            };
            result.push(format!("\x1b[{n}{suffix}~").into_bytes());
            code
        } else {
            let code = match name {
                "enter" | "return" => 13,
                "escape" | "esc" => 27,
                "tab" => 9,
                "backspace" => 127,
                "space" => 32,
                s if s.chars().count() == 1 => s.chars().next().unwrap() as u32,
                _ => return vec![],
            };
            let raw = match (mods & !2, code) {
                (0, n) => char::from_u32(n).map(|c| c.to_string().into_bytes()),
                (4, 97..=122) | (4, 91..=95) => Some(vec![(code as u8) & 31]),
                (4, 45) => Some(vec![31]),
                (4, 32) => Some(vec![0]),
                (1, 97..=122) => Some(vec![(code as u8).to_ascii_uppercase()]),
                _ => None,
            };
            if let Some(mut bytes) = raw {
                if mods & 2 != 0 {
                    bytes.insert(0, 27);
                }
                result.push(bytes);
            }
            code
        }
    };
    if mods == 0 {
        result.push(format!("\x1b[{code}u").into_bytes());
    }
    for event in ["", ":1", ":2"] {
        result.push(format!("\x1b[{code};{}{event}u", mods + 1).into_bytes());
    }
    result.push(format!("\x1b[27;{};{code}~", mods + 1).into_bytes());
    result
}
