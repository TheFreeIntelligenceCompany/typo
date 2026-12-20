//! Pure counters and classification for FreePi's runaway-loop and silent-reply recovery.

use json::JsonValue as Value;

const DEFAULT_TURNS: u32 = 40;
const DEFAULT_COMPACTIONS: u32 = 3;
const MAX_TURNS_ENV: &str = "FREEPI_MAX_AUTONOMOUS_TURNS";
const MAX_COMPACTIONS_ENV: &str = "FREEPI_MAX_AUTONOMOUS_COMPACTIONS";
const DISABLE_GUARD_ENV: &str = "FREEPI_NO_LOOP_GUARD";

pub(crate) const STALL_NUDGE: &str = "Your previous response contained only internal reasoning with no visible reply or tool call. Provide your visible response or call a tool now.";

const REASONING_STALL_NOTICE: &str = "The model finished with only thinking and no visible reply. Send a message to continue, or switch models with /model.";
const EMPTY_REPLY_NOTICE: &str =
    "The model returned an empty reply. Send a message to continue, or switch models with /model.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pause {
    pub count: u32,
    pub interval: u32,
    pub kind: &'static str,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Recovery {
    turns: u32,
    compactions: u32,
    next_turn_pause_at: Option<u32>,
    next_compaction_pause_at: Option<u32>,
    stall_retry_used: bool,
    bypassed: bool,
}

impl Recovery {
    pub(crate) fn reset_input(&mut self) {
        self.turns = 0;
        self.compactions = 0;
        self.next_turn_pause_at = None;
        self.next_compaction_pause_at = None;
        self.stall_retry_used = false;
    }

    pub(crate) fn turn_finished(&mut self) {
        self.turns = self.turns.saturating_add(1);
    }

    pub(crate) fn compacted(&mut self, manual: bool) {
        if manual {
            self.compactions = 0;
            self.next_compaction_pause_at = None;
        } else {
            self.compactions = self.compactions.saturating_add(1);
        }
    }

    pub(crate) fn pending(&self) -> Option<Pause> {
        if disable_guard(std::env::var(DISABLE_GUARD_ENV).ok().as_deref()) {
            return None;
        }
        self.pending_with(
            threshold(std::env::var(MAX_TURNS_ENV).ok().as_deref(), DEFAULT_TURNS),
            threshold(
                std::env::var(MAX_COMPACTIONS_ENV).ok().as_deref(),
                DEFAULT_COMPACTIONS,
            ),
        )
    }

    pub(crate) fn allow(&mut self, pause: &Pause) {
        let next = pause.count.saturating_add(pause.interval);
        match pause.kind {
            "turns" => self.next_turn_pause_at = Some(next),
            "compactions" => self.next_compaction_pause_at = Some(next),
            _ => {}
        }
    }

    pub(crate) fn bypass(&mut self) {
        self.bypassed = true;
    }

    pub(crate) fn can_retry_stall(&mut self) -> bool {
        if self.stall_retry_used {
            false
        } else {
            self.stall_retry_used = true;
            true
        }
    }

    fn pending_with(
        &self,
        turns_limit: Option<u32>,
        compactions_limit: Option<u32>,
    ) -> Option<Pause> {
        if self.bypassed {
            return None;
        }
        if let Some(interval) = turns_limit {
            let threshold = self.next_turn_pause_at.unwrap_or(interval);
            if self.turns >= threshold {
                return Some(Pause {
                    count: self.turns,
                    interval,
                    kind: "turns",
                });
            }
        }
        if let Some(interval) = compactions_limit {
            let threshold = self.next_compaction_pause_at.unwrap_or(interval);
            if self.compactions >= threshold {
                return Some(Pause {
                    count: self.compactions,
                    interval,
                    kind: "compactions",
                });
            }
        }
        None
    }
}

fn threshold(raw: Option<&str>, default: u32) -> Option<u32> {
    let Some(raw) = raw else {
        return Some(default);
    };
    let value = raw.trim().to_ascii_lowercase();
    if matches!(
        value.as_str(),
        "0" | "off" | "false" | "no" | "none" | "unlimited"
    ) {
        return None;
    }
    match value.parse::<f64>() {
        Ok(number) if number.is_finite() && number > 0.0 => {
            Some(number.floor().min(u32::MAX as f64) as u32)
        }
        _ => Some(default),
    }
}

fn disable_guard(raw: Option<&str>) -> bool {
    raw.is_some_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

pub(crate) fn silent_reply(message: &Value) -> Option<&'static str> {
    if message["role"] != "assistant"
        || matches!(
            message["stopReason"].as_str(),
            Some("aborted" | "error" | "toolUse")
        )
        || message["tool_calls"].members().next().is_some()
    {
        return None;
    }

    let content = &message["content"];
    if content.as_str().is_some_and(|text| !text.trim().is_empty()) {
        return None;
    }
    let Value::Array(parts) = content else {
        if content["type"] == "toolCall"
            || (content["type"] == "text"
                && content["text"]
                    .as_str()
                    .is_some_and(|text| !text.trim().is_empty()))
            || (content["type"].is_null()
                && content["text"]
                    .as_str()
                    .is_some_and(|text| !text.trim().is_empty()))
        {
            return None;
        }
        return (message["stopReason"] == "stop").then_some(EMPTY_REPLY_NOTICE);
    };

    let mut has_thinking = false;
    for part in parts {
        if part["type"] == "toolCall" {
            return None;
        }
        if part["type"] == "text"
            && part["text"]
                .as_str()
                .is_some_and(|text| !text.trim().is_empty())
        {
            return None;
        }
        if part["type"] == "thinking"
            && part["thinking"]
                .as_str()
                .is_some_and(|text| !text.trim().is_empty())
        {
            has_thinking = true;
        }
    }
    if has_thinking {
        Some(REASONING_STALL_NOTICE)
    } else if message["stopReason"] == "stop" {
        Some(EMPTY_REPLY_NOTICE)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::{JsonValue as Value, object};

    #[test]
    fn loop_limits_follow_defaults_disable_values_and_malformed_fallback() {
        assert_eq!(threshold(None, DEFAULT_TURNS), Some(40));
        assert_eq!(threshold(Some("7.9"), DEFAULT_TURNS), Some(7));
        assert_eq!(threshold(Some("0.5"), DEFAULT_TURNS), Some(0));
        assert_eq!(threshold(Some(" 3 "), DEFAULT_COMPACTIONS), Some(3));
        assert_eq!(threshold(Some("broken"), DEFAULT_TURNS), Some(40));
        assert_eq!(threshold(Some("0.0"), DEFAULT_TURNS), Some(40));
        for value in ["0", " off ", "FALSE", "no", "none", "unlimited"] {
            assert_eq!(threshold(Some(value), DEFAULT_TURNS), None, "{value}");
        }
        for value in [Some("1"), Some("true"), Some(" YES "), Some("on")] {
            assert!(disable_guard(value), "{value:?}");
        }
        for value in [None, Some("0"), Some("false"), Some("random")] {
            assert!(!disable_guard(value), "{value:?}");
        }
    }

    #[test]
    fn threshold_pauses_continue_by_the_configured_interval_and_reset() {
        let mut recovery = Recovery::default();
        for _ in 0..39 {
            recovery.turn_finished();
        }
        assert_eq!(recovery.pending_with(Some(40), Some(3)), None);
        recovery.turn_finished();
        let pause = recovery.pending_with(Some(40), Some(3)).unwrap();
        assert_eq!(
            pause,
            Pause {
                count: 40,
                interval: 40,
                kind: "turns"
            }
        );
        recovery.allow(&pause);
        for _ in 0..39 {
            recovery.turn_finished();
        }
        assert_eq!(recovery.pending_with(Some(40), Some(3)), None);
        recovery.turn_finished();
        assert_eq!(recovery.pending_with(Some(40), Some(3)).unwrap().count, 80);

        recovery.reset_input();
        assert_eq!(recovery.pending_with(Some(40), Some(3)), None);
        for _ in 0..3 {
            recovery.compacted(false);
        }
        assert_eq!(
            recovery.pending_with(Some(40), Some(3)),
            Some(Pause {
                count: 3,
                interval: 3,
                kind: "compactions"
            })
        );
    }

    #[test]
    fn manual_compaction_resets_only_compactions_and_bypass_survives_input() {
        let mut recovery = Recovery::default();
        recovery.turn_finished();
        recovery.compacted(false);
        recovery.compacted(true);
        assert_eq!(recovery.turns, 1);
        assert_eq!(recovery.compactions, 0);

        recovery.bypass();
        recovery.reset_input();
        for _ in 0..40 {
            recovery.turn_finished();
        }
        assert_eq!(recovery.pending_with(Some(40), Some(3)), None);
    }

    #[test]
    fn silent_reply_warnings_match_thinking_and_empty_stop_only() {
        assert_eq!(
            silent_reply(&object! {
                role:"assistant", stopReason:"stop",
                content:[{type:"thinking",thinking:"working through it"}]
            }),
            Some(REASONING_STALL_NOTICE)
        );
        assert_eq!(
            silent_reply(&object! {role:"assistant",stopReason:"stop",content:[]}),
            Some(EMPTY_REPLY_NOTICE)
        );
        assert_eq!(
            silent_reply(&object! {role:"assistant",stopReason:"stop"}),
            Some(EMPTY_REPLY_NOTICE)
        );
        assert_eq!(
            silent_reply(
                &object! {role:"assistant",stopReason:"stop",content:[{type:"text",text:"  "}]}
            ),
            Some(EMPTY_REPLY_NOTICE)
        );
    }

    #[test]
    fn visible_text_tool_calls_errors_aborts_and_non_assistants_are_not_silent() {
        for message in [
            object! {role:"assistant",stopReason:"stop",content:[{type:"text",text:"Visible response"}]},
            object! {role:"assistant",stopReason:"stop",content:[{type:"thinking",thinking:"reasoning"},{type:"toolCall",name:"read"}]},
            object! {role:"assistant",stopReason:"error",content:[{type:"thinking",thinking:"reasoning"}]},
            object! {role:"assistant",stopReason:"aborted",content:[]},
            object! {role:"user",stopReason:"stop",content:[]},
            object! {role:"assistant",stopReason:"toolUse",content:[{type:"thinking",thinking:"reasoning"}]},
            object! {role:"assistant",stopReason:"stop",content:{type:"text",text:"Visible response"}},
            object! {role:"assistant",stopReason:"stop",content:{type:"toolCall",name:"read"}},
        ] {
            assert_eq!(silent_reply(&message), None, "{message}");
        }
        assert_eq!(silent_reply(&Value::Null), None);
    }

    #[test]
    fn stall_retry_budget_is_one_per_input() {
        let mut recovery = Recovery::default();
        assert!(recovery.can_retry_stall());
        assert!(!recovery.can_retry_stall());
        recovery.reset_input();
        assert!(recovery.can_retry_stall());
    }
}
