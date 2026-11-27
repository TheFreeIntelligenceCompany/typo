//! Settings whose runtime behavior is implemented by the native harness.
use super::{Agent, Error, Events};
use crate::session_picker::{SettingRow, settings_menu};
use json::JsonValue as Value;

const BOOLEANS: &[&str] = &["true", "false"];
const QUEUE: &[&str] = &["one-at-a-time", "all"];
const EDITOR_PADDING: &[&str] = &["0", "1", "2", "3"];

struct Setting {
    path: &'static [&'static str],
    label: &'static str,
    description: &'static str,
    choices: &'static [&'static str],
}

const SETTINGS: &[Setting] = &[
    Setting {
        path: &["compaction", "enabled"],
        label: "Auto-compact",
        description: "Automatically compact context when it gets too large",
        choices: BOOLEANS,
    },
    Setting {
        path: &["images", "autoResize"],
        label: "Auto-resize images",
        description: "Resize large images to 2000x2000 max for better model compatibility",
        choices: BOOLEANS,
    },
    Setting {
        path: &["images", "blockImages"],
        label: "Block images",
        description: "Prevent images from being sent to LLM providers",
        choices: BOOLEANS,
    },
    Setting {
        path: &["terminal", "showTerminalProgress"],
        label: "Terminal progress",
        description: "Show OSC 9;4 progress indicators in the terminal tab bar",
        choices: BOOLEANS,
    },
    Setting {
        path: &["steeringMode"],
        label: "Steering mode",
        description: "Deliver steering messages one at a time or all at once",
        choices: QUEUE,
    },
    Setting {
        path: &["followUpMode"],
        label: "Follow-up mode",
        description: "Deliver follow-up messages one at a time or all at once",
        choices: QUEUE,
    },
    Setting {
        path: &["cacheWarming"],
        label: "Cache warming",
        description: "Keep the prompt cache warm during long runs or idle periods",
        choices: &["off", "streaming", "idle"],
    },
    Setting {
        path: &["transport"],
        label: "Transport",
        description: "Preferred transport for providers that support multiple transports",
        choices: &["sse", "websocket", "websocket-cached", "auto"],
    },
    Setting {
        path: &["httpIdleTimeoutMs"],
        label: "HTTP idle timeout",
        description: "Maximum time to wait for response headers or the next response body bytes",
        choices: crate::provider::http_idle::LABELS,
    },
    Setting {
        path: &["hideThinkingBlock"],
        label: "Hide thinking",
        description: "Hide thinking blocks in assistant responses",
        choices: BOOLEANS,
    },
    Setting {
        path: &["editorPaddingX"],
        label: "Editor padding",
        description: "Horizontal padding for input editor (0-3)",
        choices: EDITOR_PADDING,
    },
];

fn value(agent: &Agent, path: &[&str]) -> String {
    let settings = &agent.settings;
    match path {
        ["compaction", "enabled"] => settings.auto_compaction.get().to_string(),
        ["images", "autoResize"] => settings.resize_images.to_string(),
        ["images", "blockImages"] => settings.block_images.to_string(),
        ["terminal", "showTerminalProgress"] => settings.show_terminal_progress.to_string(),
        ["steeringMode"] => QUEUE[usize::from(settings.queue_modes.all_steer)].into(),
        ["followUpMode"] => QUEUE[usize::from(settings.queue_modes.all_follow)].into(),
        ["cacheWarming"] => settings.cache_warming_mode.into(),
        ["transport"] => settings.transport.clone(),
        ["httpIdleTimeoutMs"] => crate::provider::http_idle::label(settings.http_timeouts.idle),
        ["hideThinkingBlock"] => settings.hide_thinking.to_string(),
        ["editorPaddingX"] => settings.editor_padding_x.to_string(),
        _ => unreachable!(),
    }
}

pub(super) fn show(agent: &mut Agent, sink: &Events) -> Result<(), Error> {
    let mut rows: Vec<_> = SETTINGS
        .iter()
        .map(|setting| SettingRow {
            label: setting.label,
            description: setting.description,
            values: setting.choices,
            current: value(agent, setting.path),
        })
        .collect();
    settings_menu(&mut rows, |i, next| {
        let setting = &SETTINGS[i];
        let path = setting.path;
        let enabled = next == "true";
        let saved = if path == ["compaction", "enabled"] {
            agent.settings.auto_compaction.set(enabled)?
        } else {
            crate::resources::update_global_settings(|s| {
                let mut field = s;
                for name in path {
                    if field.is_null() {
                        *field = Value::new_object();
                    }
                    if !field.is_object() {
                        return Err(format!("Expected {} settings to be an object", path[0]).into());
                    }
                    field = &mut field[*name];
                }
                *field = if path == ["httpIdleTimeoutMs"] {
                    crate::provider::http_idle::choice(next).into()
                } else if path == ["editorPaddingX"] {
                    next.parse::<u64>().unwrap_or(0).into()
                } else if setting.choices == BOOLEANS {
                    enabled.into()
                } else {
                    next.into()
                };
                Ok(())
            })?
        };
        match path {
            ["compaction", "enabled"] => {}
            ["images", "autoResize"] => agent.settings.resize_images = enabled,
            ["images", "blockImages"] => agent.settings.block_images = enabled,
            ["terminal", "showTerminalProgress"] => {
                agent.settings.show_terminal_progress = enabled;
                sink.configure_terminal_progress(enabled);
            }
            ["steeringMode"] => agent.settings.queue_modes.all_steer = next == "all",
            ["followUpMode"] => agent.settings.queue_modes.all_follow = next == "all",
            ["cacheWarming"] => {
                agent.settings.cache_warming_mode = match next {
                    "idle" => "idle",
                    "off" => "off",
                    _ => "streaming",
                };
                agent
                    .cache_warmer
                    .reconcile(agent.settings.cache_warming_mode, false);
            }
            ["transport"] => {
                agent.settings.transport = next.into();
                if let Some(c) = &mut agent.connection {
                    c.transport = next.into();
                }
            }
            ["httpIdleTimeoutMs"] => {
                agent.settings.http_timeouts.idle = crate::provider::http_idle::choice(next);
                if let Some(c) = &mut agent.connection {
                    c.http_timeouts = agent.settings.http_timeouts;
                }
            }
            ["hideThinkingBlock"] => agent.settings.hide_thinking = enabled,
            ["editorPaddingX"] => {
                agent.settings.editor_padding_x = next.parse().unwrap_or(0);
            }
            _ => unreachable!(),
        }
        agent
            .extension_commands()
            .settings_changed(saved, &[path])?;
        Ok(value(agent, path))
    })
}
