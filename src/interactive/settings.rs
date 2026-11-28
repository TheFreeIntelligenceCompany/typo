//! Settings whose runtime behavior is implemented by the native harness.
//!
//! Labels, order, values, and defaults follow Pi 1.0.0's settings selector.
//! Controls for features the native harness does not implement (Mermaid,
//! cache-miss notices, changelog collapsing, install telemetry, warning
//! toggles, and per-model thinking overrides) are intentionally absent:
//! exposing a value that cannot affect behavior would make the selector lie.
use super::{Agent, Error, Events};
use crate::session_picker::{SettingRow, settings_menu};
use json::JsonValue as Value;

const BOOLEANS: &[&str] = &["true", "false"];
const QUEUE: &[&str] = &["one-at-a-time", "all"];
const EDITOR_PADDING: &[&str] = &["0", "1", "2", "3"];
const IMAGE_WIDTH: &[&str] = &["60", "80", "120"];
const OUTPUT_PADDING: &[&str] = &["0", "1"];
const AUTOCOMPLETE: &[&str] = &["3", "5", "7", "10", "15", "20"];
const TRUST_LABELS: &[&str] = &["Ask", "Always trust", "Never trust"];
const DOUBLE_ESCAPE: &[&str] = &["tree", "fork", "none"];
const TREE_FILTER: &[&str] = &["default", "no-tools", "user-only", "labeled-only", "all"];
const TUI_MODES: &[&str] = &["regular", "fullscreen"];
const EXIT_OUTPUT: &[&str] = &["transcript", "resume-hint"];
const SCROLLBARS: &[&str] = &["auto", "always", "hidden"];

#[derive(Clone, Copy)]
enum Choices {
    Static(&'static [&'static str]),
    Dynamic(fn(&Agent) -> Vec<String>),
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Bool,
    Text,
    Int,
    HttpIdle,
    Quiet,
    Trust,
    Wheel,
}

struct Setting {
    id: &'static str,
    path: &'static [&'static str],
    label: &'static str,
    description: &'static str,
    choices: Choices,
    kind: Kind,
}

impl Choices {
    fn values(self, agent: &Agent) -> Vec<String> {
        match self {
            Self::Static(values) => values.iter().map(|value| (*value).to_owned()).collect(),
            Self::Dynamic(values) => values(agent),
        }
    }
}

const SETTINGS: &[Setting] = &[
    Setting {
        id: "autocompact",
        path: &["compaction", "enabled"],
        label: "Auto-compact",
        description: "Automatically compact context when it gets too large",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "show-images",
        path: &["terminal", "showImages"],
        label: "Show images",
        description: "Render images inline in terminal",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "image-width",
        path: &["terminal", "imageWidthCells"],
        label: "Image width",
        description: "Preferred inline image width in terminal cells",
        choices: Choices::Static(IMAGE_WIDTH),
        kind: Kind::Int,
    },
    Setting {
        id: "auto-resize-images",
        path: &["images", "autoResize"],
        label: "Auto-resize images",
        description: "Resize large images to 2000x2000 max for better model compatibility",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "block-images",
        path: &["images", "blockImages"],
        label: "Block images",
        description: "Prevent images from being sent to LLM providers",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "skill-commands",
        path: &["enableSkillCommands"],
        label: "Skill commands",
        description: "Register skills as /skill:name commands",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "show-hardware-cursor",
        path: &["showHardwareCursor"],
        label: "Show hardware cursor",
        description: "Show the terminal cursor while still positioning it for IME support",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "editor-padding",
        path: &["editorPaddingX"],
        label: "Editor padding",
        description: "Horizontal padding for input editor (0-3)",
        choices: Choices::Static(EDITOR_PADDING),
        kind: Kind::Int,
    },
    Setting {
        id: "output-padding",
        path: &["outputPad"],
        label: "Output padding",
        description: "Horizontal padding for user messages, assistant messages, and thinking",
        choices: Choices::Static(OUTPUT_PADDING),
        kind: Kind::Int,
    },
    Setting {
        id: "autocomplete-max-visible",
        path: &["autocompleteMaxVisible"],
        label: "Autocomplete max items",
        description: "Max visible items in autocomplete dropdown (3-20)",
        choices: Choices::Static(AUTOCOMPLETE),
        kind: Kind::Int,
    },
    Setting {
        id: "clear-on-shrink",
        path: &["terminal", "clearOnShrink"],
        label: "Clear on shrink",
        description: "Clear empty rows when content shrinks (may cause flicker)",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "terminal-progress",
        path: &["terminal", "showTerminalProgress"],
        label: "Terminal progress",
        description: "Show OSC 9;4 progress indicators in the terminal tab bar",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "steering-mode",
        path: &["steeringMode"],
        label: "Steering mode",
        description: "Enter while streaming queues steering messages. 'one-at-a-time': deliver one, wait for response. 'all': deliver all at once.",
        choices: Choices::Static(QUEUE),
        kind: Kind::Text,
    },
    Setting {
        id: "follow-up-mode",
        path: &["followUpMode"],
        label: "Follow-up mode",
        description: "Alt+Enter queues follow-up messages until agent stops. 'one-at-a-time': deliver one, wait for response. 'all': deliver all at once.",
        choices: Choices::Static(QUEUE),
        kind: Kind::Text,
    },
    Setting {
        id: "transport",
        path: &["transport"],
        label: "Transport",
        description: "Preferred transport for providers that support multiple transports",
        choices: Choices::Static(&["sse", "websocket", "websocket-cached", "auto"]),
        kind: Kind::Text,
    },
    Setting {
        id: "http-idle-timeout",
        path: &["httpIdleTimeoutMs"],
        label: "HTTP idle timeout",
        description: "Maximum idle gap while waiting for HTTP headers or body chunks. Disable for local models that pause longer than five minutes.",
        choices: Choices::Static(crate::provider::http_idle::LABELS),
        kind: Kind::HttpIdle,
    },
    Setting {
        id: "cache-warming-mode",
        path: &["cacheWarming"],
        label: "Cache warming",
        description: "off; streaming while the agent runs; idle also between runs while continuation stays profitable",
        choices: Choices::Static(&["off", "streaming", "idle"]),
        kind: Kind::Text,
    },
    Setting {
        id: "hide-thinking",
        path: &["hideThinkingBlock"],
        label: "Hide thinking",
        description: "Hide thinking blocks in assistant responses",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "quiet-startup",
        path: &["quietStartup"],
        label: "Quiet startup",
        description: "Disable verbose printing at startup (header: keep only the startup header)",
        choices: Choices::Static(&["true", "header", "false"]),
        kind: Kind::Quiet,
    },
    Setting {
        id: "default-project-trust",
        path: &["defaultProjectTrust"],
        label: "Default project trust",
        description: "Fallback behavior when no extension or saved trust decision decides project trust",
        choices: Choices::Static(TRUST_LABELS),
        kind: Kind::Trust,
    },
    Setting {
        id: "double-escape-action",
        path: &["doubleEscapeAction"],
        label: "Double-escape action",
        description: "Action when pressing Escape twice with empty editor",
        choices: Choices::Static(DOUBLE_ESCAPE),
        kind: Kind::Text,
    },
    Setting {
        id: "tree-filter-mode",
        path: &["treeFilterMode"],
        label: "Tree filter mode",
        description: "Default filter when opening /tree",
        choices: Choices::Static(TREE_FILTER),
        kind: Kind::Text,
    },
    Setting {
        id: "tui-mode",
        path: &["tuiMode"],
        label: "TUI mode",
        description: "Interface layout; regular mode uses the terminal's normal scrollback",
        choices: Choices::Static(TUI_MODES),
        kind: Kind::Text,
    },
    Setting {
        id: "fullscreen-exit-output",
        path: &["fullscreenExitOutput"],
        label: "Fullscreen exit output",
        description: "Print the transcript or only a session resume hint when exiting fullscreen mode",
        choices: Choices::Static(EXIT_OUTPUT),
        kind: Kind::Text,
    },
    Setting {
        id: "fullscreen-scrollbar",
        path: &["fullscreenScrollbar"],
        label: "Fullscreen scrollbar",
        description: "Scrollbar behavior in fullscreen mode; has no effect in regular mode",
        choices: Choices::Static(SCROLLBARS),
        kind: Kind::Text,
    },
    Setting {
        id: "fullscreen-copy-on-select",
        path: &["fullscreenCopyOnSelect"],
        label: "Fullscreen copy on select",
        description: "Automatically copy selected text in fullscreen mode; disable to copy selections with Ctrl+X",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "fullscreen-wheel-scroll-lines",
        path: &["fullscreenWheelScrollLines"],
        label: "Fullscreen wheel scrolling",
        description: "Lines per mouse-wheel event in fullscreen mode; 'auto' speeds up fast wheel spins where the terminal does not",
        choices: Choices::Dynamic(wheel_choices),
        kind: Kind::Wheel,
    },
    Setting {
        id: "theme",
        path: &["theme"],
        label: "Theme",
        description: "Color theme for the interface",
        choices: Choices::Dynamic(theme_choices),
        kind: Kind::Text,
    },
];

fn value(agent: &Agent, setting: &Setting) -> String {
    let settings = &agent.settings;
    match setting.id {
        "autocompact" => settings.auto_compaction.get().to_string(),
        "show-images" => settings.show_images.to_string(),
        "image-width" => settings.image_width_cells.to_string(),
        "auto-resize-images" => settings.resize_images.to_string(),
        "block-images" => settings.block_images.to_string(),
        "skill-commands" => settings.skill_commands.to_string(),
        "show-hardware-cursor" => settings.show_hardware_cursor.to_string(),
        "editor-padding" => settings.editor_padding_x.to_string(),
        "output-padding" => settings.output_pad.to_string(),
        "autocomplete-max-visible" => settings.autocomplete_max_visible.to_string(),
        "clear-on-shrink" => settings.clear_on_shrink.to_string(),
        "terminal-progress" => settings.show_terminal_progress.to_string(),
        "steering-mode" => QUEUE[usize::from(settings.queue_modes.all_steer)].into(),
        "follow-up-mode" => QUEUE[usize::from(settings.queue_modes.all_follow)].into(),
        "transport" => settings.transport.clone(),
        "http-idle-timeout" => crate::provider::http_idle::label(settings.http_timeouts.idle),
        "cache-warming-mode" => settings.cache_warming_mode.into(),
        "hide-thinking" => settings.hide_thinking.to_string(),
        "quiet-startup" => settings.quiet_startup.clone(),
        "default-project-trust" => match settings.default_project_trust.as_str() {
            "always" => TRUST_LABELS[1],
            "never" => TRUST_LABELS[2],
            _ => TRUST_LABELS[0],
        }
        .into(),
        "double-escape-action" => settings.double_escape_action.clone(),
        "tree-filter-mode" => settings.tree_filter_mode.clone(),
        "tui-mode" => if settings.fullscreen {
            "fullscreen"
        } else {
            "regular"
        }
        .into(),
        "fullscreen-exit-output" => if settings.exit_transcript {
            "transcript"
        } else {
            "resume-hint"
        }
        .into(),
        "fullscreen-scrollbar" => match settings.fullscreen_scrollbar {
            crate::editor_viewport::Scrollbar::Always => "always",
            crate::editor_viewport::Scrollbar::Hidden => "hidden",
            crate::editor_viewport::Scrollbar::Auto => "auto",
        }
        .into(),
        "fullscreen-copy-on-select" => settings.fullscreen_copy_on_select.to_string(),
        "fullscreen-wheel-scroll-lines" => settings.fullscreen_wheel_scroll_lines.label(),
        "theme" => agent
            .extension_commands()
            .active_theme()
            .or_else(|| settings.theme.clone())
            .unwrap_or_else(|| "system".into()),
        _ => unreachable!(),
    }
}

fn wheel_choices(agent: &Agent) -> Vec<String> {
    agent.settings.fullscreen_wheel_scroll_lines.choices()
}

fn theme_choices(agent: &Agent) -> Vec<String> {
    let setting = agent
        .extension_commands()
        .active_theme()
        .or_else(|| agent.settings.theme.clone())
        .unwrap_or_else(|| "system".into());
    let automatic = if setting.contains('/') {
        setting.clone()
    } else {
        format!("{setting}/{setting}")
    };
    let mut values = vec!["system".to_owned(), automatic];
    for name in ["dark", "light"] {
        if !values.iter().any(|value| value == name) {
            values.push(name.into());
        }
    }
    for name in agent.settings.theme_files.keys() {
        if !name.contains('/') && !values.iter().any(|value| value == name) {
            values.push(name.clone());
        }
    }
    values
}

/// Same positive detection as Pi's terminal capabilities. The native renderer
/// does not draw images yet, but the setting gates image-aware extension
/// renderers and must follow the same platform conditions.
pub(crate) fn images_supported() -> bool {
    let env = std::env::var("TERM_PROGRAM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let term = std::env::var("TERM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let present = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    if present("TMUX") || term.starts_with("tmux") || term.starts_with("screen") {
        return false;
    }
    present("KITTY_WINDOW_ID")
        || env == "kitty"
        || env == "ghostty"
        || term.contains("ghostty")
        || present("GHOSTTY_RESOURCES_DIR")
        || present("WEZTERM_PANE")
        || env == "wezterm"
        || env == "warpterminal"
        || present("WARP_SESSION_ID")
        || present("WARP_TERMINAL_SESSION_UUID")
        || present("ITERM_SESSION_ID")
        || env == "iterm.app"
}

pub(super) fn show(agent: &mut Agent, sink: &Events) -> Result<(), Error> {
    let active: Vec<&Setting> = SETTINGS
        .iter()
        .filter(|setting| {
            !matches!(setting.id, "show-images" | "image-width") || images_supported()
        })
        .collect();
    let mut rows: Vec<_> = active
        .iter()
        .map(|setting| SettingRow {
            label: setting.label,
            description: setting.description,
            values: setting.choices.values(agent),
            current: value(agent, setting),
        })
        .collect();
    settings_menu(&mut rows, |i, next| {
        let setting = active[i];
        let path = setting.path;
        let saved = if setting.id == "autocompact" {
            agent.settings.auto_compaction.set(next == "true")?
        } else {
            let stored = match setting.kind {
                Kind::Bool => (next == "true").into(),
                Kind::Int => next.parse::<u64>().unwrap_or(0).into(),
                Kind::HttpIdle => crate::provider::http_idle::choice(next).into(),
                Kind::Quiet => match next {
                    "true" => true.into(),
                    "header" => "header".into(),
                    _ => false.into(),
                },
                Kind::Trust => match next {
                    "Always trust" => "always".into(),
                    "Never trust" => "never".into(),
                    _ => "ask".into(),
                },
                Kind::Text => next.into(),
                Kind::Wheel => crate::wheel_scroll::WheelScrollLines::parse_label(next).json(),
            };
            crate::resources::update_global_settings(|settings| {
                let mut field = settings;
                for name in path {
                    if field.is_null() {
                        *field = Value::new_object();
                    }
                    if !field.is_object() {
                        return Err(format!("Expected {} settings to be an object", path[0]).into());
                    }
                    field = &mut field[*name];
                }
                *field = stored;
                Ok(())
            })?
        };
        match setting.id {
            "autocompact" => {}
            "show-images" => agent.settings.show_images = next == "true",
            "image-width" => {
                agent.settings.image_width_cells =
                    next.parse::<u64>().unwrap_or(60).max(1) as usize;
            }
            "auto-resize-images" => agent.settings.resize_images = next == "true",
            "block-images" => agent.settings.block_images = next == "true",
            "skill-commands" => agent.settings.skill_commands = next == "true",
            "show-hardware-cursor" => agent.settings.show_hardware_cursor = next == "true",
            "editor-padding" => {
                agent.settings.editor_padding_x = next.parse().unwrap_or(0);
            }
            "output-padding" => {
                agent.settings.output_pad = usize::from(next == "1");
            }
            "autocomplete-max-visible" => {
                agent.settings.autocomplete_max_visible =
                    next.parse::<usize>().unwrap_or(5).clamp(3, 20);
            }
            "clear-on-shrink" => agent.settings.clear_on_shrink = next == "true",
            "terminal-progress" => {
                agent.settings.show_terminal_progress = next == "true";
                sink.configure_terminal_progress(agent.settings.show_terminal_progress);
            }
            "steering-mode" => agent.settings.queue_modes.all_steer = next == "all",
            "follow-up-mode" => agent.settings.queue_modes.all_follow = next == "all",
            "transport" => {
                agent.settings.transport = next.into();
                if let Some(connection) = &mut agent.connection {
                    connection.transport = next.into();
                }
            }
            "http-idle-timeout" => {
                agent.settings.http_timeouts.idle = crate::provider::http_idle::choice(next);
                if let Some(connection) = &mut agent.connection {
                    connection.http_timeouts = agent.settings.http_timeouts;
                }
            }
            "cache-warming-mode" => {
                agent.settings.cache_warming_mode = match next {
                    "idle" => "idle",
                    "off" => "off",
                    _ => "streaming",
                };
                agent
                    .cache_warmer
                    .reconcile(agent.settings.cache_warming_mode, false);
            }
            "hide-thinking" => agent.settings.hide_thinking = next == "true",
            "quiet-startup" => {
                agent.settings.quiet_startup = next.into();
                agent.settings.show_startup_details = agent.settings.verbose || next == "false";
                agent.settings.show_startup_header = agent.settings.verbose || next != "true";
            }
            "default-project-trust" => {
                agent.settings.default_project_trust = match next {
                    "Always trust" => "always",
                    "Never trust" => "never",
                    _ => "ask",
                }
                .into();
            }
            "double-escape-action" => agent.settings.double_escape_action = next.into(),
            "tree-filter-mode" => agent.settings.tree_filter_mode = next.into(),
            "tui-mode" => agent.settings.fullscreen = next == "fullscreen",
            "fullscreen-exit-output" => {
                agent.settings.exit_transcript = next == "transcript";
            }
            "fullscreen-scrollbar" => {
                agent.settings.fullscreen_scrollbar =
                    crate::editor_viewport::Scrollbar::from_setting(next);
            }
            "fullscreen-copy-on-select" => {
                agent.settings.fullscreen_copy_on_select = next == "true";
            }
            "fullscreen-wheel-scroll-lines" => {
                agent.settings.fullscreen_wheel_scroll_lines =
                    crate::wheel_scroll::WheelScrollLines::parse_label(next);
            }
            "theme" => {
                agent.settings.theme = Some(next.into());
                agent.extension_commands().clear_active_theme();
            }
            _ => unreachable!(),
        }
        agent
            .extension_commands()
            .settings_changed(saved, &[path])?;
        Ok(value(agent, setting))
    })
}
