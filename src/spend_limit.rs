//! The optional per-session spending limit (`sessionSpendLimit`, `--spend-limit`): reading
//! an amount, and the arithmetic. Where it is enforced: `agent/spend.rs`.
use json::JsonValue as Value;

/// The setting's name in `settings.json`.
pub(crate) const KEY: &str = "sessionSpendLimit";

/// The exit code of a `-p` or JSON run that stopped at the limit.
pub(crate) const EXIT_CODE: u8 = 3;

/// A run that stopped at the limit; holds what to tell the user.
#[derive(Debug)]
pub(crate) struct Stopped(pub String);
impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Stopped {}

/// `5`, `0.50` or `$5` is a limit; `off` or nothing is no limit.
pub(crate) fn parse(text: &str) -> Result<Option<f64>, String> {
    let text = text.trim();
    if text.is_empty() || text.eq_ignore_ascii_case("off") {
        return Ok(None);
    }
    let digits = text.strip_prefix('$').unwrap_or(text);
    digits
        .bytes()
        .all(|b| b.is_ascii_digit() || b == b'.')
        .then(|| digits.parse::<f64>().ok())
        .flatten()
        .filter(|n| n.is_finite() && *n > 0.0)
        .map(Some)
        .ok_or_else(|| format!("\"{text}\" is not a spending limit. Use a number of dollars such as 5 or 0.50, or off."))
}

/// The value stored in `settings.json`: a number, or the same text the flag takes.
pub(crate) fn from_json(value: &Value) -> Result<Option<f64>, String> {
    if value.is_null() {
        Ok(None)
    } else if let Some(text) = value.as_str() {
        parse(text)
    } else if let Some(number) = value.as_f64().filter(|n| n.is_finite() && *n > 0.0) {
        // Read as a number: a very large one is written `1e21`, which `parse` refuses.
        Ok(Some(number))
    } else {
        parse(&value.dump())
    }
}

/// `$5.00`, `$0.50`, `$0.001`: at least cents, more when the amount needs them.
pub(crate) fn dollars(amount: f64) -> String {
    let text = format!("{amount:.6}");
    let trimmed = text.trim_end_matches('0');
    let decimals = trimmed.len() - trimmed.find('.').map_or(trimmed.len(), |at| at + 1);
    format!("${amount:.*}", decimals.max(2))
}

/// Money left before `ceiling`; nothing once it is reached.
pub(crate) fn left(spent: f64, ceiling: f64) -> f64 {
    (ceiling - spent).max(0.0)
}

/// What the current session and run have been told about the limit.
#[derive(Default)]
pub(crate) struct Run {
    /// The session this is about; another session starts over.
    pub session: String,
    /// Where to pause next, after "Continue". `None` is the limit itself.
    pub ceiling: Option<f64>,
    /// The user was asked and said stop (or could not be asked): do not ask again until
    /// their next message. Holds what was said.
    pub stopped: Option<String>,
    /// "The limit does not apply to this model" has been said.
    pub told: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_very_large_saved_limit_reads_back() {
        let typed = parse("1000000000000000000000").unwrap().unwrap();
        assert_eq!(from_json(&json::from(typed)), Ok(Some(typed)));
    }

    #[test]
    fn amounts_are_plain_numbers_and_off_removes() {
        for (text, amount) in [("5", 5.0), ("0.50", 0.5), (" $12.5 ", 12.5), (".001", 0.001)] {
            assert_eq!(parse(text), Ok(Some(amount)), "{text}");
        }
        for text in ["", "  ", "off", "OFF"] {
            assert_eq!(parse(text), Ok(None), "{text:?}");
        }
        for text in ["lots", "0", "-5", "5 dollars", "1e9", "inf", "NaN", "1.2.3", "$"] {
            assert!(parse(text).unwrap_err().contains("Use a number of dollars"), "{text}");
        }
        assert_eq!(from_json(&json::from(2.5)), Ok(Some(2.5)));
        assert_eq!(from_json(&json::from("off")), Ok(None));
        assert!(from_json(&json::from(true)).is_err());
    }

    #[test]
    fn amounts_are_shown_with_the_decimals_they_need() {
        assert_eq!(dollars(5.0), "$5.00");
        assert_eq!(dollars(0.5), "$0.50");
        assert_eq!(dollars(0.001), "$0.001");
        assert_eq!(dollars(100.0), "$100.00");
    }

    #[test]
    fn what_is_left_never_goes_below_nothing() {
        assert_eq!(left(0.25, 1.0), 0.75);
        assert_eq!(left(1.0, 1.0), 0.0);
        assert_eq!(left(3.0, 1.0), 0.0);
    }
}
