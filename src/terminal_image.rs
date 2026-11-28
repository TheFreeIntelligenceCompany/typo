use json::JsonValue;
use std::env;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageProtocol {
    Kitty,
    Iterm2,
}

impl ImageProtocol {
    pub(crate) fn detect(setting: &JsonValue) -> Option<Self> {
        if setting == false {
            return None;
        }
        match setting.as_str() {
            Some("kitty") => return Some(Self::Kitty),
            Some("iterm2") => return Some(Self::Iterm2),
            _ => {}
        }
        let lower = |name| env::var(name).unwrap_or_default().to_ascii_lowercase();
        match lower("PI_IMAGE_PROTOCOL").as_str() {
            "kitty" => return Some(Self::Kitty),
            "iterm2" => return Some(Self::Iterm2),
            "none" | "0" => return None,
            _ => {}
        }
        let term = lower("TERM");
        let program = lower("TERM_PROGRAM");
        let present = |name| env::var_os(name).is_some_and(|v| !v.is_empty());
        if present("TMUX") || term.starts_with("tmux") || term.starts_with("screen") {
            return None;
        }
        if matches!(
            program.as_str(),
            "kitty" | "ghostty" | "wezterm" | "warpterminal"
        ) || term.contains("ghostty")
            || [
                "KITTY_WINDOW_ID",
                "GHOSTTY_RESOURCES_DIR",
                "WEZTERM_PANE",
                "WARP_SESSION_ID",
                "WARP_TERMINAL_SESSION_UUID",
            ]
            .into_iter()
            .any(present)
        {
            Some(Self::Kitty)
        } else if program == "iterm.app" || present("ITERM_SESSION_ID") {
            Some(Self::Iterm2)
        } else {
            None
        }
    }

    pub(crate) fn available_in(self, fullscreen: bool) -> bool {
        !fullscreen || self == Self::Kitty
    }
}
