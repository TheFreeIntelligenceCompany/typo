//! User-defined Unix terminal shortcuts from Pi's keybindings.json.
use crate::terminal::{EditKey as Edit, EditorEvent, Key};
use std::collections::{HashMap, HashSet};

/// Pi swaps several defaults under Windows and WSL, where terminals reserve
/// Ctrl+V for their own paste handling.
pub(crate) fn use_windows_keybindings() -> bool {
    cfg!(windows)
        || (cfg!(target_os = "linux")
            && ["WSL_DISTRO_NAME", "WSL_INTEROP"]
                .iter()
                .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty())))
}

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
    ("app.message.copyCode", Key::Edit(Edit::App(EditorEvent::CopyCode(false)))),
    ("app.message.pickCode", Key::Edit(Edit::App(EditorEvent::CopyCode(true)))),
    (
        "app.clipboard.pasteImage",
        Key::Edit(Edit::App(EditorEvent::PasteImage)),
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
    // Last: whatever else the user puts on this key wins.
    (
        "app.panel",
        Key::Edit(Edit::App(EditorEvent::SessionCommand("/panel"))),
    ),
];

const SELECTOR: &[(&str, Key)] = &[
    ("tui.select.up", Key::Up),
    ("tui.select.down", Key::Down),
    ("tui.select.pageUp", Key::PageUp),
    ("tui.select.pageDown", Key::PageDown),
    ("tui.select.confirm", Key::Enter),
    ("tui.select.cancel", Key::Cancel),
];

/// The older, shorter name an action is also read under.
fn legacy_name(name: &str) -> &str {
    match name {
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
    }
}

fn configured<'a>(config: &'a json::JsonValue, name: &str) -> &'a json::JsonValue {
    if config.has_key(name) {
        &config[name]
    } else {
        &config[legacy_name(name)]
    }
}

fn usable(key: &str) -> bool {
    !key.chars().any(char::is_control) && !encodings(key).is_empty()
}

/// The keys the file gives an action. `None` keeps the default: the action is not set, or
/// nothing written for it is a key. An empty list unbinds.
fn configured_keys<'a>(config: &'a json::JsonValue, action: &str) -> Option<Vec<&'a str>> {
    let setting = configured(config, action);
    let keys: Vec<&str> = if let Some(key) = setting.as_str() {
        vec![key]
    } else if setting.is_array() && setting.members().all(|value| value.is_string()) {
        setting.members().filter_map(|value| value.as_str()).collect()
    } else {
        return None;
    };
    let good: Vec<&str> = keys.iter().copied().filter(|key| usable(key)).collect();
    (keys.is_empty() || !good.is_empty()).then_some(good)
}

fn binding_keys(config: &json::JsonValue, action: &str, defaults: &[&str]) -> Vec<String> {
    let keys = configured_keys(config, action).unwrap_or_else(|| defaults.to_vec());
    keys.into_iter().map(str::to_owned).collect()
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

// Built-in bindings that Pi warns about but still allows an extension to
// override. Keep this aligned with the TUI and app keybinding defaults in the
// pinned Pi checkout. RESERVED is layered on top so its keys always win.
const NON_RESERVED: &[(&str, &[&str])] = &[
    ("tui.editor.cursorUp", &["up"]),
    ("tui.editor.cursorDown", &["down"]),
    ("app.panel", &["ctrl+r"]),
    ("tui.editor.historyPrevious", &[]),
    ("tui.editor.historyNext", &[]),
    ("tui.editor.cursorLeft", &["left", "ctrl+b"]),
    ("tui.editor.cursorRight", &["right", "ctrl+f"]),
    (
        "tui.editor.cursorWordLeft",
        &["alt+left", "ctrl+left", "alt+b"],
    ),
    (
        "tui.editor.cursorWordRight",
        &["alt+right", "ctrl+right", "alt+f"],
    ),
    (
        "tui.editor.cursorLineStart",
        &["home", "ctrl+home", "ctrl+a"],
    ),
    ("tui.editor.cursorLineEnd", &["end", "ctrl+end", "ctrl+e"]),
    ("tui.editor.jumpForward", &["ctrl+]"]),
    ("tui.editor.jumpBackward", &["ctrl+alt+]"]),
    ("tui.editor.pageUp", &["pageUp", "ctrl+pageUp"]),
    ("tui.editor.pageDown", &["pageDown", "ctrl+pageDown"]),
    ("tui.editor.deleteCharBackward", &["backspace"]),
    ("tui.editor.deleteCharForward", &["delete", "ctrl+d"]),
    (
        "tui.editor.deleteWordBackward",
        &["ctrl+w", "alt+backspace"],
    ),
    ("tui.editor.deleteWordForward", &["alt+d", "alt+delete"]),
    ("tui.editor.deleteToLineStart", &["ctrl+u"]),
    ("tui.editor.yank", &["ctrl+y"]),
    ("tui.editor.yankPop", &["alt+y"]),
    ("tui.editor.undo", &["ctrl+-"]),
    ("tui.input.newLine", &["shift+enter", "ctrl+j"]),
    ("tui.input.tab", &["tab"]),
    ("tui.select.up", &["up"]),
    ("tui.select.down", &["down"]),
    ("tui.select.pageUp", &["pageUp"]),
    ("tui.select.pageDown", &["pageDown"]),
    ("tui.altScreen.pageUp", &["pageUp"]),
    ("tui.altScreen.pageDown", &["pageDown"]),
    ("tui.altScreen.halfPageUp", &[]),
    ("tui.altScreen.halfPageDown", &[]),
    ("tui.altScreen.lineUp", &[]),
    ("tui.altScreen.lineDown", &[]),
    (
        "tui.altScreen.previousPrompt",
        &["ctrl+shift+up", "ctrl+up"],
    ),
    (
        "tui.altScreen.nextPrompt",
        &["ctrl+shift+down", "ctrl+down"],
    ),
    ("tui.altScreen.search", &["ctrl+shift+f"]),
    ("tui.altScreen.searchNext", &["enter", "ctrl+g"]),
    (
        "tui.altScreen.searchPrevious",
        &["shift+enter", "ctrl+shift+g"],
    ),
    ("tui.altScreen.searchClose", &["escape"]),
    ("tui.altScreen.top", &["home"]),
    ("tui.altScreen.bottom", &["end"]),
    ("app.thinking.save", &["ctrl+s"]),
    ("app.session.toggleNamedFilter", &["ctrl+n"]),
    ("app.clipboard.pasteImage", &["ctrl+v"]),
    ("app.message.copyCode", &["alt+c"]),
    ("app.message.pickCode", &["ctrl+shift+x"]),
    ("app.session.new", &[]),
    ("app.session.tree", &[]),
    ("app.session.fork", &[]),
    ("app.session.resume", &[]),
    ("app.tree.foldOrUp", &["alt+left", "ctrl+left"]),
    ("app.tree.unfoldOrDown", &["alt+right", "ctrl+right"]),
    ("app.tree.editLabel", &["shift+l"]),
    ("app.tree.toggleLabelTimestamp", &["shift+t"]),
    ("app.session.togglePath", &["ctrl+p"]),
    ("app.session.toggleSort", &["ctrl+s"]),
    ("app.session.rename", &["ctrl+r"]),
    ("app.session.delete", &["ctrl+d"]),
    ("app.session.deleteNoninvasive", &["ctrl+backspace"]),
    ("app.models.save", &["ctrl+s"]),
    ("app.models.enableAll", &["ctrl+a"]),
    ("app.models.clearAll", &["ctrl+x"]),
    ("app.models.toggleProvider", &["ctrl+p"]),
    ("app.models.reorderUp", &["alt+up"]),
    ("app.models.reorderDown", &["alt+down"]),
    ("app.tree.filter.default", &["ctrl+d"]),
    ("app.tree.filter.noTools", &["ctrl+t"]),
    ("app.tree.filter.userOnly", &["ctrl+u"]),
    ("app.tree.filter.labeledOnly", &["ctrl+l"]),
    ("app.tree.filter.all", &["ctrl+a"]),
    ("app.tree.filter.cycleForward", &["ctrl+o"]),
    ("app.tree.filter.cycleBackward", &["shift+ctrl+o"]),
];

/// What is wrong in `keybindings.json`, one line each: names that are no action, values that
/// are no key, and two actions of one place on one key, unless the other keeps a default key.
pub(crate) fn problems(config: &json::JsonValue) -> Vec<String> {
    use crate::terminal::Mode;
    const FILE: &str = "keybindings.json";
    if config.is_null() {
        return Vec::new();
    }
    if !config.is_object() {
        return vec![format!("{FILE}: write it as {{ \"action\": \"key\" }}; the default keys are used.")];
    }
    let actions = || {
        let listed = NON_RESERVED.iter().chain(RESERVED).map(|(name, _)| *name);
        crate::keybinding_config::ORDER.iter().copied().chain(listed)
    };
    let mut lines = Vec::new();
    for (name, value) in config.entries() {
        if !actions().any(|action| action == name || legacy_name(action) == name) {
            // Extensions read their own names, such as "my.extension.action", from this file.
            if name.starts_with("app.") || name.starts_with("tui.") || !name.contains('.') {
                lines.push(format!("{FILE}: \"{name}\" is not an action. Fix the name or remove it."));
            }
            continue;
        }
        if value.is_null() {
            continue;
        }
        let keys: Vec<&str> = if let Some(key) = value.as_str() {
            vec![key]
        } else if value.is_array() && value.members().all(|key| key.is_string()) {
            value.members().filter_map(|key| key.as_str()).collect()
        } else {
            lines.push(format!(
                "{FILE}: \"{name}\" must be a key such as \"ctrl+k\", or a list of keys. The default is used."
            ));
            continue;
        };
        let rest = if keys.iter().any(|key| usable(key)) { "Its other keys still work" } else { "The default is used" };
        for key in keys.iter().filter(|key| !usable(key)) {
            lines.push(format!("{FILE}: \"{name}\": \"{key}\" is not a key; write one like \"ctrl+k\". {rest}."));
        }
    }

    // One id for each way of writing a key ("esc" and "escape"). The bytes of an older
    // terminal are left out: there Alt+P and Alt+Up look the same, and both are fine to write.
    let id = |key: &str| encodings(key).pop();
    let ids = |keys: &[&str]| keys.iter().filter_map(|key| id(key)).collect::<Vec<_>>();
    let defaults = |action: &str| -> Vec<&'static str> {
        if action == "app.clipboard.pasteImage" && use_windows_keybindings() {
            return vec!["alt+v"];
        }
        let found = NON_RESERVED.iter().chain(RESERVED).find(|(name, _)| *name == action);
        found.map_or_else(Vec::new, |(_, keys)| keys.to_vec())
    };
    let mut seen: HashSet<(&str, &str)> = HashSet::new();
    for mode in [
        Mode::FullscreenEditor,
        Mode::SessionSelector,
        Mode::TreeSelector,
        Mode::ScopedModels,
        Mode::ModelSelector,
        Mode::ConfigSelector,
        Mode::ThinkingSelector,
    ] {
        let mut place: Vec<&str> =
            Bindings::with_config(mode, json::JsonValue::Null).actions.iter().map(|(name, _)| *name).collect();
        // Read where they are used, so not in the list above.
        match mode {
            Mode::FullscreenEditor => place.push("tui.altScreen.search"),
            Mode::SessionSelector => {
                place.extend(["app.session.rename", "app.session.delete", "app.session.deleteNoninvasive"]);
            }
            _ => {}
        }
        for &action in &place {
            let own = ids(&defaults(action));
            for key in configured_keys(config, action).unwrap_or_default() {
                let Some(taken) = id(key).filter(|taken| !own.contains(taken)) else {
                    continue;
                };
                for &other in &place {
                    let theirs = defaults(other);
                    // Actions that share a key from the start use it at different moments.
                    if other == action || ids(&theirs).iter().any(|shared| own.contains(shared)) {
                        continue;
                    }
                    let set = configured_keys(config, other);
                    // Taking one of several default keys leaves the other action its rest.
                    if set.is_none() && ids(&theirs).iter().any(|key| *key != taken) {
                        continue;
                    }
                    let now = set.unwrap_or(theirs);
                    if ids(&now).contains(&taken) && seen.insert((action.min(other), action.max(other))) {
                        lines.push(format!(
                            "{FILE}: \"{action}\" and \"{other}\" are both on {key}, so only one works. Change one."
                        ));
                    }
                }
            }
        }
    }
    lines
}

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
    shortcut_warnings: Vec<String>,
}

impl Bindings {
    pub fn load(mode: crate::terminal::Mode) -> Self {
        let config = crate::resources::agent_dir()
            .and_then(|dir| crate::keybinding_config::load(&dir))
            .unwrap_or(json::JsonValue::Null);
        Self::with_config(mode, config)
    }

    #[cfg(test)]
    pub(crate) fn builtin(mode: crate::terminal::Mode) -> Self {
        Self::with_config(mode, json::JsonValue::Null)
    }

    fn with_config(mode: crate::terminal::Mode, config: json::JsonValue) -> Self {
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
            actions.push(("app.thinking.cycle", Key::Edit(Edit::App(EditorEvent::CycleThinking))));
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
                let names = binding_keys(&config, action, &[default]);
                for bytes in names.iter().flat_map(|name| encodings(name)) {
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
            shortcut_warnings: Vec::new(),
        };
        for (index, &(name, _)) in bindings.actions.iter().enumerate() {
            let keys = if let Some(keys) = configured_keys(&bindings.config, name) {
                keys
            } else if let Some((_, _, defaults)) =
                scroll_actions.iter().find(|(action, _, _)| *action == name)
            {
                defaults.to_vec()
            } else if matches!(name, "app.message.copyCode" | "app.message.pickCode") {
                NON_RESERVED.iter().find(|(action, _)| *action == name).unwrap().1.to_vec()
            } else {
                continue;
            };
            bindings.replaced.insert(index);
            let mut labels = Vec::new();
            for key in keys {
                labels.push(key);
                for encoding in encodings(key) {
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

    pub fn set_shortcuts(&mut self, shortcuts: &[json::JsonValue]) -> bool {
        if shortcuts == self.shortcuts {
            return false;
        }
        self.shortcuts = shortcuts.to_owned();
        self.shortcut_keys.clear();
        self.shortcut_labels.clear();
        self.shortcut_warnings.clear();

        // Resolve the effective built-in key map. Reserved actions win over a
        // non-reserved action that shares the same key, while a later entry
        // with the same restriction level replaces an earlier one.
        let mut builtin: HashMap<String, (String, bool)> = HashMap::new();
        let mut add_builtin = |action: &str, defaults: &[&str], restricted: bool| {
            for key in binding_keys(&self.config, action, defaults) {
                let normalized = key.to_lowercase();
                let replace = builtin
                    .get(&normalized)
                    .is_none_or(|(_, existing)| !*existing || restricted);
                if replace {
                    builtin.insert(normalized, (action.to_owned(), restricted));
                }
            }
        };
        for &(action, defaults) in NON_RESERVED {
            // Upstream uses Alt+V on Windows/WSL because Ctrl+V belongs to the
            // terminal there. Everything else inherits the platform default.
            let defaults = if action == "app.clipboard.pasteImage" && use_windows_keybindings() {
                &["alt+v"][..]
            } else {
                defaults
            };
            add_builtin(action, defaults, false);
        }
        for &(action, defaults) in RESERVED {
            add_builtin(action, defaults, true);
        }
        drop(add_builtin);

        let mut accepted: HashMap<String, String> = HashMap::new();
        for (i, shortcut) in shortcuts.iter().enumerate() {
            let Some(key) = shortcut["key"].as_str() else {
                continue;
            };
            let path = shortcut["path"]
                .as_str()
                .or_else(|| shortcut["extensionPath"].as_str())
                .unwrap_or("<unknown extension>");
            let normalized = key.to_lowercase();
            if let Some((action, restricted)) = builtin.get(&normalized) {
                if *restricted {
                    self.shortcut_warnings.push(format!(
                        "Extension shortcut '{key}' from {path} conflicts with built-in shortcut. Skipping."
                    ));
                    continue;
                }
                self.shortcut_warnings.push(format!(
                    "Extension shortcut conflict: '{key}' is built-in shortcut for {action} and {path}. Using {path}."
                ));
            }
            if let Some(previous) = accepted.get(&normalized) {
                self.shortcut_warnings.push(format!(
                    "Extension shortcut conflict: '{key}' registered by both {previous} and {path}. Using {path}."
                ));
            }
            accepted.insert(normalized, path.to_owned());
            if key.chars().any(char::is_control) {
                continue;
            }
            let codes = encodings(key);
            if codes.is_empty() {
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
            self.shortcut_labels
                .push((format_keys(key, true), description));
        }
        true
    }
    pub fn shortcut_warnings(&self) -> &[String] {
        &self.shortcut_warnings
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
    /// Keys configured for an action, including actions that are only active
    /// while an overlay (such as transcript search) owns input.
    pub(crate) fn action_keys(&self, action: &str) -> Vec<String> {
        let defaults = NON_RESERVED
            .iter()
            .chain(RESERVED)
            .find(|(name, _)| *name == action)
            .map(|(_, defaults)| *defaults)
            .unwrap_or(&[]);
        binding_keys(&self.config, action, defaults)
    }
    /// First configured key for an action, formatted like Pi's search panel
    /// (`Shift+Enter`, `Option+G`, or `Unbound`).
    pub(crate) fn action_label(&self, action: &str) -> String {
        self.action_keys(action)
            .first()
            .map(|key| format_keys(key, true))
            .unwrap_or_else(|| "Unbound".to_owned())
    }
    pub(crate) fn matches_action(&self, raw: &[u8], action: &str) -> bool {
        let normalized = normalized(raw);
        !raw.is_empty()
            && self
                .action_keys(action)
                .into_iter()
                .flat_map(|key| encodings(&key))
                .any(|encoding| encoding == raw || Some(&encoding) == normalized.as_ref())
    }
    pub fn format_hotkeys(&self, width: usize) -> String {
        use crate::model_scope::Direction;
        use std::fmt::Write as _;
        let mut out = String::new();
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
                    (Key::Cancel, "Esc", "Stop the reply or close a dialog"),
                    (
                        Key::Interrupt,
                        "Ctrl+C",
                        "Clear editor / press twice to exit",
                    ),
                    (Key::Delete, "Ctrl+D", "Exit when editor is empty"),
                    (
                        Key::Edit(Edit::App(EditorEvent::SessionCommand("/panel"))),
                        "Ctrl+R",
                        "Open the panel: agents, changes, schedule, MCP, skills, permissions",
                    ),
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
                    (Key::Edit(Edit::App(EditorEvent::CopyCode(false))), "Alt+C", "Copy latest code block"),
                    (Key::Edit(Edit::App(EditorEvent::CopyCode(true))), "Ctrl+Shift+X", "Choose code block to copy"),
                    (
                        Key::Edit(Edit::App(EditorEvent::PasteImage)),
                        if use_windows_keybindings() {
                            "Alt+V"
                        } else {
                            "Ctrl+V"
                        },
                        "Paste image from clipboard",
                    ),
                ],
            ),
        ];
        let max_w = width.saturating_sub(2).max(32);
        let key_w = if max_w >= 76 {
            28
        } else if max_w >= 56 {
            22
        } else {
            16
        };
        let desc_w = max_w.saturating_sub(key_w + 3).max(12);
        let write_row = |out: &mut String, key_str: &str, desc: &str| {
            // Long key names and descriptions wrap; nothing is cut.
            // Alternatives break after their `/`, so no key name is split.
            let mut keys: Vec<String> = Vec::new();
            for part in key_str.split_inclusive('/') {
                match keys.last_mut() {
                    Some(last) if crate::width::visible_width(last) + crate::width::visible_width(part) <= key_w => {
                        last.push_str(part)
                    }
                    // Its trailing `/` may use the column gap.
                    _ if crate::width::visible_width(part.trim_end_matches('/')) <= key_w => keys.push(part.to_owned()),
                    _ => keys.extend(crate::session_picker::wrap_with_hang(part, "", "", key_w)),
                }
            }
            let descs = crate::session_picker::wrap_with_hang(desc, "", "", desc_w);
            for row in 0..keys.len().max(descs.len()) {
                let k = keys.get(row).map_or("", String::as_str);
                let k_pad = " ".repeat(key_w.saturating_sub(crate::width::visible_width(k)));
                let d = descs.get(row).map_or("", String::as_str);
                let _ = writeln!(
                    out,
                    "  {}{k_pad} {}",
                    crate::canvas::accent(k),
                    crate::canvas::muted(d)
                );
            }
        };
        let _ = writeln!(out, "{}", crate::canvas::bold_accent("Keyboard Shortcuts"));
        for (title, rows) in sections {
            let _ = writeln!(out, "\n{}", crate::canvas::bold_accent(title));
            for &(key, default, description) in *rows {
                let k = format_keys(self.label(key, default), true);
                write_row(&mut out, &k, description);
            }
        }
        let _ = writeln!(out, "\n{}", crate::canvas::bold_accent("Prefixes"));
        for (key, description) in [
            ("/", "Slash commands"),
            ("!", "Run bash command"),
            ("!!", "Run bash command (excluded from context)"),
        ] {
            write_row(&mut out, key, description);
        }
        if !self.shortcut_labels.is_empty() {
            let _ = writeln!(out, "\n{}", crate::canvas::bold_accent("Extensions"));
            for (key, description) in &self.shortcut_labels {
                write_row(&mut out, key, description);
            }
        }
        out.trim_end().to_owned()
    }

    pub fn menu_action(&self, bytes: &[u8]) -> Option<Key> {
        let normalized = bytes.strip_prefix(b"\x1b[").and_then(|seq| {
            crate::terminal::KittyKey::parse_shortcut(seq)
                .map(|k| k.shortcut_encoding())
                .or_else(|| {
                    crate::terminal::normalize_kitty_csi(seq).map(|norm| {
                        let mut out = Vec::with_capacity(2 + norm.len());
                        out.extend_from_slice(b"\x1b[");
                        out.extend_from_slice(&norm);
                        out
                    })
                })
        });
        self.menu_keys
            .get(bytes)
            .or_else(|| self.menu_keys.get(normalized.as_deref()?))
            .copied()
    }
    pub fn resolve(&self, bytes: &[u8], fallback: Key) -> Key {
        let ambiguous_legacy_alt = |action: &str| {
            if !crate::keyboard_protocol::is_kitty_protocol_active() {
                return false;
            }
            // `LEGACY_SEQUENCE_KEY_IDS` in pinned `parseKey` still maps these
            // fixed sequences after a Kitty handshake.
            let legacy_name = match bytes {
                b"\x1bp" => Some("alt+up"),
                b"\x1bn" => Some("alt+down"),
                b"\x1bb" => Some("alt+left"),
                b"\x1bf" => Some("alt+right"),
                b"\x1b\x08" | b"\x1b\x7f" => Some("alt+backspace"),
                _ => None,
            };
            let still_configured = legacy_name.is_some_and(|name| {
                self.action_keys(action)
                    .iter()
                    .any(|key| key.eq_ignore_ascii_case(name))
            });
            !still_configured && is_ambiguous_legacy_alt(bytes)
        };
        // Release events report a key to `matchesKey`-style probes but never
        // trigger a binding in the editor.
        if matches!(fallback, Key::Paste | Key::Resize | Key::Eof | Key::Release) {
            return fallback;
        }
        // After negotiation Pi accepts the encoded Ctrl+Space and Ctrl+Alt
        // shortcuts, but no binding matches these legacy control bytes.
        if crate::keyboard_protocol::is_kitty_protocol_active()
            && matches!(bytes, [0] | [0x1b, 27..=31])
        {
            return Key::Ignore;
        }
        // Pinned `parseKey` renames a bare LF according to the negotiated
        // protocol: `enter` before a Kitty handshake and `shift+enter` after.
        // The editor still turns a lone LF into a newline in both states.
        if bytes == b"\n" && fallback == Key::Ignore {
            let name = if crate::keyboard_protocol::is_kitty_protocol_active() {
                "shift+enter"
            } else {
                "enter"
            };
            return self
                .actions
                .iter()
                .find(|(action, _)| {
                    self.action_keys(action)
                        .iter()
                        .any(|key| key.eq_ignore_ascii_case(name))
                })
                .map_or(Key::Ignore, |(_, key)| *key);
        }
        let normalized = normalized(bytes);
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
            return if ambiguous_legacy_alt(self.actions[i].0) {
                Key::Ignore
            } else {
                fallback
            };
        }
        if let Some(i) = custom {
            return if ambiguous_legacy_alt(self.actions[i].0) {
                Key::Ignore
            } else {
                self.actions[i].1
            };
        }
        if default.is_some() {
            Key::Ignore
        } else {
            fallback
        }
    }
}

#[cfg(test)]
impl Bindings {
    /// Configured action slots in load order; the upstream case matrix binds
    /// slot `i` to a distinct key name and then compares `resolve` with slot
    /// `i`'s key to tell which name fired.
    pub(crate) fn action_slots(&self) -> &[(&'static str, Key)] {
        &self.actions
    }
}

/// On a Kitty-aware keyboard a raw `ESC <byte>` is ambiguous: the terminal
/// sends the same bytes for Alt+key and for some Ctrl+Alt symbols. Pinned
/// `parseKey` only lets fixed `LEGACY_SEQUENCE_KEY_IDS` through after a
/// successful handshake, plus Ctrl+Alt+`[\\]^_` which encode without the Alt
/// bit. This identifies the remaining ambiguous forms for configured bindings.
fn is_ambiguous_legacy_alt(bytes: &[u8]) -> bool {
    let &[0x1b, byte] = bytes else {
        return false;
    };
    !(27..=31).contains(&byte)
}

/// Key names a single configured key can produce; exposed to the upstream case
/// matrix so it can prove the generated bindings do not shadow each other.
#[cfg(test)]
pub(crate) fn encodings_for(key: &str) -> Vec<Vec<u8>> {
    encodings(key)
}

pub(crate) fn format_keys(value: &str, capitalize: bool) -> String {
    value
        .split('/')
        .map(|key| {
            key.trim()
                .split('+')
                .map(|part| {
                    let mut text = if cfg!(target_os = "macos") && part.eq_ignore_ascii_case("alt")
                    {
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

/// A Kitty key report without its lock bits and event type, as the bindings are written.
fn normalized(bytes: &[u8]) -> Option<Vec<u8>> {
    bytes.strip_prefix(b"\x1b[").and_then(|seq| {
        crate::terminal::KittyKey::parse_shortcut(seq)
            .map(|key| key.shortcut_encoding())
            .or_else(|| {
                crate::terminal::normalize_kitty_csi(seq).map(|norm| {
                    let mut out = Vec::with_capacity(2 + norm.len());
                    out.extend_from_slice(b"\x1b[");
                    out.extend_from_slice(&norm);
                    out
                })
            })
    })
}

fn encodings(key: &str) -> Vec<Vec<u8>> {
    // Pi splits a binding on '+'. A trailing separator has no key name.
    if key.ends_with('+') {
        return Vec::new();
    }
    // Pi's `parseKeyId` lowercases the whole id.
    let key = key.to_lowercase();
    let mut mods = 0;
    let mut name = key.as_str();
    while let Some((prefix, rest)) = name
        .split_once('+')
        .filter(|(prefix, _)| !prefix.is_empty())
    {
        let modifier = match prefix {
            "shift" => 1,
            "alt" => 2,
            "ctrl" => 4,
            "super" => 8,
            _ => break,
        };
        mods |= modifier;
        name = rest;
    }
    let mut result = Vec::new();
    if name == "tab" && mods == 1 {
        result.push(b"\x1b[Z".to_vec());
    }
    if matches!(name, "enter" | "return") && mods == 0 {
        result.push(b"\x1bOM".to_vec());
    }
    match (name, mods) {
        // Rxvt / SCO console sequences, including the double-bracket forms.
        ("f1", 0) => {
            result.push(b"\x1b[11~".to_vec());
            result.push(b"\x1b[[A".to_vec());
        }
        ("f2", 0) => {
            result.push(b"\x1b[12~".to_vec());
            result.push(b"\x1b[[B".to_vec());
        }
        ("f3", 0) => {
            result.push(b"\x1b[13~".to_vec());
            result.push(b"\x1b[[C".to_vec());
        }
        ("f4", 0) => {
            result.push(b"\x1b[14~".to_vec());
            result.push(b"\x1b[[D".to_vec());
        }
        ("f5", 0) => result.push(b"\x1b[[E".to_vec()),
        ("pageup", 0) => result.push(b"\x1b[[5~".to_vec()),
        ("pagedown", 0) => result.push(b"\x1b[[6~".to_vec()),
        ("home", 4) => result.push(b"\x1b[7^".to_vec()),
        ("end", 4) => result.push(b"\x1b[8^".to_vec()),
        ("pageup", 4) => result.push(b"\x1b[5^".to_vec()),
        ("pagedown", 4) => result.push(b"\x1b[6^".to_vec()),
        ("insert", 1) => result.push(b"\x1b[2$".to_vec()),
        ("delete", 1) => result.push(b"\x1b[3$".to_vec()),
        ("pageup", 1) => result.push(b"\x1b[5$".to_vec()),
        ("pagedown", 1) => result.push(b"\x1b[6$".to_vec()),
        ("home", 1) => result.push(b"\x1b[7$".to_vec()),
        ("end", 1) => result.push(b"\x1b[8$".to_vec()),
        ("insert", 4) => result.push(b"\x1b[2^".to_vec()),
        ("delete", 4) => result.push(b"\x1b[3^".to_vec()),
        ("up", 1) => result.push(b"\x1b[a".to_vec()),
        ("down", 1) => result.push(b"\x1b[b".to_vec()),
        ("right", 1) => result.push(b"\x1b[c".to_vec()),
        ("left", 1) => result.push(b"\x1b[d".to_vec()),
        ("up", 4) => result.push(b"\x1bOa".to_vec()),
        ("down", 4) => result.push(b"\x1bOb".to_vec()),
        ("left", 4) => result.push(b"\x1bOd".to_vec()),
        ("right", 4) => result.push(b"\x1bOc".to_vec()),
        // Alt+arrow forms a terminal can send without the Kitty protocol.
        ("up", 2) => result.push(b"\x1bp".to_vec()),
        ("down", 2) => result.push(b"\x1bn".to_vec()),
        ("left", 2) => {
            result.push(b"\x1bb".to_vec());
            result.push(b"\x1bB".to_vec());
        }
        ("right", 2) => {
            result.push(b"\x1bf".to_vec());
            result.push(b"\x1bF".to_vec());
        }
        ("clear", 0) => {
            result.push(b"\x1b[E".to_vec());
            result.push(b"\x1bOE".to_vec());
        }
        ("clear", 1) => result.push(b"\x1b[e".to_vec()),
        ("clear", 4) => result.push(b"\x1bOe".to_vec()),
        ("backspace", 2) => {
            result.push(b"\x1b\x7f".to_vec());
            result.push(b"\x1b\x08".to_vec());
        }
        ("backspace", 4) if crate::terminal::is_windows_terminal_session() => result.push(vec![8]),
        ("backspace", 0) => {
            result.push(vec![127]);
            if !crate::terminal::is_windows_terminal_session() {
                result.push(vec![8]);
            }
        }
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
            "pageup" => Some((5, 57354)),
            "pagedown" => Some((6, 57355)),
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
                // Legacy-only names (e.g. "clear") have no Kitty codepoint.
                _ => return result,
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

#[cfg(test)]
mod problem_tests {
    use super::*;

    #[test]
    fn a_wrong_entry_is_named_and_keeps_the_default() {
        let config = json::parse(
            r#"{"tui.input.submit":"ctrrl+x","app.interrupt":"q+w","app.nonsense":"ctrl+k","app.thinking.cycle":5,
                "app.clear":["ctrl+c","ctlr+y"],"app.exit":[],"app.tools.expand":"ctrl+r","my.extension.go":"x"}"#,
        )
        .unwrap();
        let lines = problems(&config);
        for wanted in ["ctrrl+x", "q+w", "app.nonsense", "app.thinking.cycle", "ctlr+y", "app.tools.expand\" and \"app.panel"] {
            assert!(lines.iter().any(|line| line.contains(wanted)), "{wanted}: {lines:#?}");
        }
        assert_eq!(lines.len(), 6, "{lines:#?}");
        let bindings = Bindings::with_config(crate::terminal::Mode::InlineEditor, config);
        assert_eq!(bindings.label(Key::Enter, "Enter"), "Enter");
        assert_eq!(bindings.label(Key::Cancel, "Esc"), "Esc");
        assert_eq!(bindings.action_keys("tui.input.submit"), ["enter"]);
        assert_eq!(bindings.label(Key::Interrupt, ""), "ctrl+c");
        assert_eq!(bindings.label(Key::Delete, ""), "unbound");
    }

    #[test]
    fn a_correct_file_has_no_problems() {
        let documented = json::parse(
            r#"{"tui.editor.historyPrevious":"alt+p","tui.editor.historyNext":"alt+n","app.models.save":"ctrl+s",
                "app.panel":"ctrl+r","tui.altScreen.lineDown":"ctrl+pageDown"}"#,
        )
        .unwrap();
        assert_eq!(problems(&documented), Vec::<String>::new());
        let mut defaults = json::JsonValue::new_object();
        for &(name, keys) in NON_RESERVED.iter().chain(RESERVED) {
            defaults[name] = keys.to_vec().into();
        }
        assert_eq!(problems(&defaults), Vec::<String>::new());
    }
}

#[cfg(test)]
mod extension_shortcut_tests {
    use super::*;

    fn bindings(config: json::JsonValue) -> Bindings {
        Bindings {
            actions: Vec::new(),
            labels: HashMap::new(),
            custom: HashMap::new(),
            menu_keys: HashMap::new(),
            replaced: HashSet::new(),
            config,
            shortcuts: Vec::new(),
            shortcut_keys: HashMap::new(),
            shortcut_labels: Vec::new(),
            shortcut_warnings: Vec::new(),
        }
    }

    fn shortcut_from(key: &str, path: &str) -> json::JsonValue {
        json::object! {key: key, description: format!("Shortcut {key}"), path: path}
    }

    fn shortcut(key: &str) -> json::JsonValue {
        shortcut_from(key, "/tmp/extension.ts")
    }

    fn registered(bindings: &Bindings, key: &str) -> bool {
        encodings(key)
            .into_iter()
            .all(|code| bindings.shortcut_keys.contains_key(&code))
    }

    fn warned(bindings: &Bindings, text: &str) -> bool {
        bindings
            .shortcut_warnings
            .iter()
            .any(|warning| warning.contains(text))
    }

    #[test]
    fn extension_shortcuts_cannot_override_reserved_defaults() {
        let mut keys = bindings(json::JsonValue::Null);
        keys.set_shortcuts(&[shortcut("ctrl+c"), shortcut("ctrl+p")]);
        assert!(!registered(&keys, "ctrl+c"));
        assert!(!registered(&keys, "ctrl+p"));
        assert_eq!(keys.shortcut_warnings().len(), 2);
        assert!(warned(&keys, "conflicts with built-in"));
    }

    #[test]
    fn extension_shortcuts_allow_freed_reserved_key() {
        let mut keys = bindings(json::object! {"app.model.cycleForward": "ctrl+n"});
        keys.set_shortcuts(&[shortcut("ctrl+p")]);
        assert!(registered(&keys, "ctrl+p"));
        assert!(!warned(&keys, "conflicts with built-in"));
    }

    #[test]
    fn extension_shortcuts_allow_non_reserved_builtin() {
        let mut keys = bindings(json::JsonValue::Null);
        let key = if use_windows_keybindings() {
            "alt+v"
        } else {
            "ctrl+v"
        };
        keys.set_shortcuts(&[shortcut(key)]);
        assert!(registered(&keys, key));
        assert!(warned(
            &keys,
            "built-in shortcut for app.clipboard.pasteImage"
        ));
    }

    #[test]
    fn extension_shortcuts_block_rebound_reserved_action() {
        let mut keys = bindings(json::object! {"app.interrupt": "ctrl+x"});
        keys.set_shortcuts(&[shortcut("ctrl+x")]);
        assert!(!registered(&keys, "ctrl+x"));
        assert!(warned(&keys, "conflicts with built-in"));
    }

    #[test]
    fn extension_shortcuts_block_shared_reserved_key() {
        let mut keys = bindings(json::JsonValue::Null);
        keys.set_shortcuts(&[shortcut("ctrl+p")]);
        assert!(!registered(&keys, "ctrl+p"));
        assert!(warned(&keys, "conflicts with built-in"));
    }

    #[test]
    fn extension_shortcuts_block_multi_key_reserved_action() {
        // An approval asks for this one: Ctrl+C stops the reply there.
        assert!(bindings(json::object! {}).matches_action(b"\x03", "app.clear"));
        // Num Lock on, in a terminal with the Kitty protocol.
        assert!(bindings(json::object! {}).matches_action(b"\x1b[99;133u", "app.clear"));
        let mut keys = bindings(json::object! {"app.clear": ["ctrl+x", "ctrl+y"]});
        keys.set_shortcuts(&[shortcut("ctrl+y")]);
        assert!(!registered(&keys, "ctrl+y"));
        assert!(warned(&keys, "conflicts with built-in"));
    }

    #[test]
    fn extension_shortcuts_allow_multi_key_non_reserved_action() {
        let mut keys = bindings(json::object! {"app.clipboard.pasteImage": ["ctrl+x", "ctrl+y"]});
        keys.set_shortcuts(&[shortcut("ctrl+y")]);
        assert!(registered(&keys, "ctrl+y"));
        assert!(warned(
            &keys,
            "built-in shortcut for app.clipboard.pasteImage"
        ));
    }

    #[test]
    fn copy_fenced_code_has_distinct_shortcuts() {
        let keys = Bindings::builtin(crate::terminal::Mode::FullscreenEditor);
        for (binding, action) in [("alt+c", "app.message.copyCode"), ("ctrl+shift+x", "app.message.pickCode")] {
            let key = keys.resolve(&encodings(binding)[0], Key::Ignore);
            assert!(keys.actions.iter().any(|(name, candidate)| *name == action && *candidate == key), "{binding}");
        }
    }

    #[test]
    fn duplicate_extension_shortcuts_last_registration_wins() {
        let mut keys = bindings(json::JsonValue::Null);
        keys.set_shortcuts(&[
            shortcut_from("ctrl+shift+x", "/tmp/first.ts"),
            shortcut_from("ctrl+shift+x", "/tmp/second.ts"),
        ]);
        let code = encodings("ctrl+shift+x").remove(0);
        assert_eq!(keys.shortcut_keys.get(&code), Some(&1));
        assert_eq!(keys.shortcut_labels.len(), 2);
        assert!(warned(&keys, "shortcut conflict"));
        assert!(warned(&keys, "/tmp/first.ts"));
        assert!(warned(&keys, "/tmp/second.ts"));
    }
}

#[cfg(test)]
mod tests {
    use super::encodings;

    /// Pi's `parseKeyId` lowercases the whole id, so a hand-written
    /// `keybindings.json` may capitalise names.
    #[test]
    fn key_names_are_case_insensitive() {
        for (written, canonical) in [
            ("Ctrl+L", "ctrl+l"),
            ("Escape", "escape"),
            ("Shift+Tab", "shift+tab"),
            ("ALT+Enter", "alt+enter"),
            ("Shift+PageUp", "shift+pageup"),
            ("F5", "f5"),
        ] {
            let expected = encodings(canonical);
            assert!(!expected.is_empty(), "{canonical}");
            assert_eq!(encodings(written), expected, "{written}");
        }
    }

    #[test]
    fn legacy_and_rxvt_encodings_cover_the_key_names_pi_parses() {
        let has = |key: &str, bytes: &[u8]| {
            encodings(key)
                .iter()
                .any(|candidate| candidate.as_slice() == bytes)
        };
        // Rxvt/SCO double-bracket navigation and function keys.
        for (key, bytes) in [
            ("f1", b"\x1b[[A".as_slice()),
            ("f2", b"\x1b[[B"),
            ("f3", b"\x1b[[C"),
            ("f4", b"\x1b[[D"),
            ("f5", b"\x1b[[E"),
            ("pageUp", b"\x1b[[5~"),
            ("pageDown", b"\x1b[[6~"),
            ("shift+up", b"\x1b[a"),
            ("shift+down", b"\x1b[b"),
            ("shift+right", b"\x1b[c"),
            ("shift+left", b"\x1b[d"),
            ("shift+insert", b"\x1b[2$"),
            ("shift+delete", b"\x1b[3$"),
            ("shift+pageUp", b"\x1b[5$"),
            ("shift+pageDown", b"\x1b[6$"),
            ("shift+home", b"\x1b[7$"),
            ("shift+end", b"\x1b[8$"),
            ("ctrl+insert", b"\x1b[2^"),
            ("ctrl+delete", b"\x1b[3^"),
            ("clear", b"\x1b[E"),
            ("alt+up", b"\x1bp"),
            ("alt+down", b"\x1bn"),
            ("alt+left", b"\x1bb"),
            ("alt+right", b"\x1bf"),
        ] {
            assert!(has(key, bytes), "{key:?} should encode as {bytes:?}");
        }
        // Unknown names stay unbound instead of inheriting a legacy sequence.
        assert!(encodings("nonsense").is_empty());
        assert!(encodings("+").is_empty());
        assert!(encodings("alt++").is_empty());
    }
}
