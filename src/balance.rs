//! What is left on each connected account: the pure parts of `/provider`'s overview.
//!
//! Everything here says what is LEFT. Nothing reads the network, the clock or a file:
//! callers pass the figures and the time in, so every rule can be tested.

use crate::plan_usage::Window;

/// How a figure of what is left should look. Only low figures get colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Level {
    Healthy,
    /// Under 25% left.
    Low,
    /// Under 10% left.
    Critical,
}

pub(crate) fn level(left_percent: f64) -> Level {
    match left_percent {
        p if p < 10.0 => Level::Critical,
        p if p < 25.0 => Level::Low,
        _ => Level::Healthy,
    }
}

/// A balance is low under 5 of its currency.
pub(crate) const LOW_BALANCE: f64 = 5.0;

/// The filled hairline: `━` for what is left, `─` for the rest. A little left still shows.
pub(crate) fn meter(left_percent: f64, width: usize) -> String {
    let share = (left_percent / 100.0).clamp(0.0, 1.0);
    let on = if share > 0.0 { ((share * width as f64).round() as usize).clamp(1, width) } else { 0 };
    format!("{}{}", "━".repeat(on), "─".repeat(width - on))
}

/// The share of a window that is left.
pub(crate) fn left(window: &Window, now: u64) -> f64 {
    let used = if window.resets > 0 && window.resets <= now { 0.0 } else { window.used.clamp(0.0, 100.0) };
    100.0 - used
}

/// When a window runs out at the pace since it began, in seconds since 1970.
/// Only when that comes before its reset and a tenth of the window has passed.
pub(crate) fn runs_out(window: &Window, now: u64) -> Option<u64> {
    let length = window.key.0.saturating_mul(60);
    if window.resets == 0 || now >= window.resets || length == 0 {
        return None;
    }
    let start = window.resets.checked_sub(length)?;
    let passed = now.checked_sub(start)?;
    let used = window.used.clamp(0.0, 100.0);
    if passed * 10 < length || used <= 0.0 || used >= 100.0 {
        return None;
    }
    let at = start + (passed as f64 * 100.0 / used).round() as u64;
    (at < window.resets).then_some(at)
}

/// `14:38` in the local time given by `offset_ms`.
pub(crate) fn clock(seconds: u64, offset_ms: i64) -> String {
    let (_, _, _, hour, minute, _) = crate::clock::civil(seconds.saturating_mul(1000).saturating_add_signed(offset_ms));
    format!("{hour:02}:{minute:02}")
}

/// `14:38` today, otherwise `Saturday`, or a date a week or more away.
pub(crate) fn when(seconds: u64, now: u64, offset_ms: i64) -> String {
    let day = |s: u64| (s.saturating_mul(1000).saturating_add_signed(offset_ms) / 86_400_000) as i64;
    match day(seconds) - day(now) {
        0 => clock(seconds, offset_ms),
        1 => format!("tomorrow at {}", clock(seconds, offset_ms)),
        2..=6 => {
            // 1970-01-01 was a Thursday.
            const DAYS: [&str; 7] = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"];
            format!("on {}", DAYS[day(seconds).rem_euclid(7) as usize])
        }
        _ => {
            let (year, month, date, ..) = crate::clock::civil(seconds.saturating_mul(1000).saturating_add_signed(offset_ms));
            format!("on {year:04}-{month:02}-{date:02}")
        }
    }
}

/// One thing that can run low, as the overview's sentence sees it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Figure {
    /// A subscription's tightest limit.
    Limit { name: String, left: f64, runs_out: Option<u64>, resets: u64 },
    /// A balance, written with its currency.
    Balance { name: String, amount: f64, text: String },
}

impl Figure {
    fn low(&self) -> bool {
        match self {
            Self::Limit { left, .. } => level(*left) != Level::Healthy,
            Self::Balance { amount, .. } => *amount < LOW_BALANCE,
        }
    }
    /// Lower is more urgent.
    fn urgency(&self) -> f64 {
        match self {
            Self::Limit { left, .. } => *left,
            Self::Balance { amount, .. } => amount / LOW_BALANCE * 25.0,
        }
    }
}

/// The quiet sentence beside the title. Nothing without figures.
pub(crate) fn sentence(figures: &[Figure], now: u64, offset_ms: i64) -> Option<String> {
    if figures.is_empty() {
        return None;
    }
    let Some(worst) = figures.iter().filter(|f| f.low()).min_by(|a, b| a.urgency().total_cmp(&b.urgency())) else {
        return Some("Plenty left.".to_owned());
    };
    let back = |resets: u64| (resets > now).then(|| when(resets, now, offset_ms));
    Some(match worst {
        Figure::Limit { name, left, resets, .. } if *left <= 0.0 => match back(*resets) {
            Some(at) => format!("{name} is used up. It comes back {}.", at_word(&at)),
            None => format!("{name} is used up."),
        },
        Figure::Limit { name, runs_out: Some(out), .. } => {
            format!("{name} is nearly used up. It lasts until about {}.", when(*out, now, offset_ms))
        }
        Figure::Limit { name, resets, .. } => match back(*resets) {
            Some(at) => format!("{name} is low. It comes back {}.", at_word(&at)),
            None => format!("{name} is low."),
        },
        Figure::Balance { name, text, .. } => format!("{name} has {text} left."),
    })
}

/// `at 14:38`, `tomorrow at 09:00`, `on Saturday`.
fn at_word(when: &str) -> String {
    if when.starts_with(|c: char| c.is_ascii_digit()) { format!("at {when}") } else { when.to_owned() }
}

/// The tightest limit of a plan: the one with the least left.
pub(crate) fn tightest(windows: &[Window], now: u64) -> Option<&Window> {
    windows.iter().min_by(|a, b| left(a, now).total_cmp(&left(b, now)))
}

/// Providers whose balance Typo may read, with the only address it is sent to.
const OFFICIAL: [(&str, &str); 2] = [("openrouter", "https://openrouter.ai/api/v1"), ("deepseek", "https://api.deepseek.com")];

/// The provider's own HTTPS address, when its configured address is exactly that one.
/// A key is never sent anywhere else: not to a look-alike host, not over http, not to
/// an address the user or an extension set.
pub(crate) fn official(provider: &str, base_url: &str) -> Option<&'static str> {
    let (_, home) = OFFICIAL.iter().find(|(id, _)| *id == provider)?;
    let given = base_url.trim_end_matches('/');
    let same = given == *home || (provider == "deepseek" && given == "https://api.deepseek.com/v1");
    same.then_some(*home)
}

/// What OpenRouter says about an account and its key.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct OpenRouter {
    /// From `/credits`; none when it was refused.
    pub balance: Option<f64>,
    /// The key's own limit and what is left of it.
    pub limit: Option<(f64, f64)>,
    /// `daily`, `weekly`, `monthly`, or none.
    pub reset: Option<String>,
}

/// `GET /api/v1/credits`: `{"data":{"total_credits":..,"total_usage":..}}`.
pub(crate) fn openrouter_credits(body: &json::JsonValue) -> Option<f64> {
    let data = &body["data"];
    Some(data["total_credits"].as_f64()? - data["total_usage"].as_f64()?)
}

/// `GET /api/v1/key`: `{"data":{"limit":..,"limit_remaining":..,"limit_reset":..}}`, any may be null.
pub(crate) fn openrouter_key(body: &json::JsonValue) -> (Option<(f64, f64)>, Option<String>) {
    let data = &body["data"];
    let limit = data["limit"].as_f64().zip(data["limit_remaining"].as_f64());
    let reset = data["limit_reset"].as_str().map(|s| crate::interactive::strip_ansi_and_controls(s, false));
    (limit, reset)
}

/// `GET /user/balance`: the balances by currency, `total_balance` written as a string.
pub(crate) fn deepseek(body: &json::JsonValue) -> Vec<(String, f64)> {
    body["balance_infos"]
        .members()
        .filter_map(|info| {
            let total = &info["total_balance"];
            let amount = total.as_str().and_then(|s| s.parse().ok()).or_else(|| total.as_f64())?;
            Some((crate::interactive::strip_ansi_and_controls(info["currency"].as_str()?, false), amount))
        })
        .collect()
}

/// `$24.10`, `¥110.00`, or the currency's code.
pub(crate) fn money(amount: f64, currency: &str) -> String {
    match currency {
        "USD" | "" => format!("${amount:.2}"),
        "CNY" => format!("¥{amount:.2}"),
        other => format!("{amount:.2} {other}"),
    }
}

/// `$38.20 of $50 left this week`.
pub(crate) fn limit_text(remaining: f64, limit: f64, reset: Option<&str>) -> String {
    let whole = if limit.fract() == 0.0 { format!("${limit:.0}") } else { format!("${limit:.2}") };
    let when = match reset {
        Some("daily") => " today",
        Some("weekly") => " this week",
        Some("monthly") => " this month",
        _ => "",
    };
    format!("${remaining:.2} of {whole} left{when}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(minutes: u64, used: f64, resets: u64) -> Window {
        Window { key: (minutes, String::new()), used, resets }
    }

    #[test]
    fn tones_follow_what_is_left() {
        assert_eq!(level(100.0), Level::Healthy);
        assert_eq!(level(25.0), Level::Healthy);
        assert_eq!(level(24.9), Level::Low);
        assert_eq!(level(10.0), Level::Low);
        assert_eq!(level(9.9), Level::Critical);
        assert_eq!(level(0.0), Level::Critical);
    }

    #[test]
    fn meters_fill_with_what_is_left_at_every_width() {
        for width in [1, 4, 8, 14, 46] {
            for left in [0.0, 0.5, 9.0, 50.0, 100.0, 140.0, -5.0] {
                assert_eq!(meter(left, width).chars().count(), width, "{left}% at {width}");
            }
        }
        assert_eq!(meter(0.0, 6), "──────");
        assert_eq!(meter(0.5, 6), "━─────");
        assert_eq!(meter(100.0, 6), "━━━━━━");
        assert_eq!(meter(50.0, 14), "━━━━━━━───────");
        assert_eq!(meter(9.0, 46).matches('━').count(), 4);
    }

    #[test]
    fn what_is_left_counts_a_reset_as_full() {
        assert_eq!(left(&window(300, 91.0, 2000), 1000), 9.0);
        assert_eq!(left(&window(300, 91.0, 2000), 2000), 100.0);
        assert_eq!(left(&window(300, 150.0, 0), 1000), 0.0);
    }

    #[test]
    fn the_forecast_is_a_straight_line_inside_the_window() {
        // A 5-hour window that began at 10_000 and resets at 28_000.
        let w = |used| window(300, used, 28_000);
        // Half the window gone and 80% used: out at 10_000 + 9_000 * 100 / 80.
        assert_eq!(runs_out(&w(80.0), 19_000), Some(21_250));
        // At this pace it lasts past the reset.
        assert_eq!(runs_out(&w(40.0), 19_000), None);
        // Under a tenth of the window passed: too early to say.
        assert_eq!(runs_out(&w(90.0), 11_000), None);
        assert_eq!(runs_out(&w(90.0), 11_800), Some(12_000));
        // Nothing used, all used, unknown reset, clock past the reset.
        assert_eq!(runs_out(&w(0.0), 19_000), None);
        assert_eq!(runs_out(&w(100.0), 19_000), None);
        assert_eq!(runs_out(&window(300, 80.0, 0), 19_000), None);
        assert_eq!(runs_out(&w(80.0), 28_000), None);
        assert_eq!(runs_out(&w(80.0), 30_000), None);
    }

    #[test]
    fn times_are_local() {
        // 1970-01-03 (Saturday) 13:38 UTC.
        let at = 2 * 86_400 + 13 * 3600 + 38 * 60;
        assert_eq!(clock(at, 0), "13:38");
        assert_eq!(clock(at, 3_600_000), "14:38");
        assert_eq!(clock(at, -14 * 3_600_000), "23:38");
        assert_eq!(when(at, at - 60, 3_600_000), "14:38");
        assert_eq!(when(at + 86_400, at, 0), "tomorrow at 13:38");
        assert_eq!(when(at + 2 * 86_400, at, 0), "on Monday");
        assert_eq!(when(at, 0, 0), "on Saturday");
        assert_eq!(when(at + 30 * 86_400, at, 0), "on 1970-02-02");
    }

    #[test]
    fn the_sentence_names_what_is_low() {
        let limit = |name: &str, left, runs_out, resets| Figure::Limit { name: name.into(), left, runs_out, resets };
        assert_eq!(sentence(&[], 0, 0), None);
        assert_eq!(sentence(&[limit("Claude", 80.0, None, 9_000), limit("Codex", 30.0, None, 0)], 0, 0).unwrap(), "Plenty left.");
        let at = 13 * 3600 + 38 * 60;
        assert_eq!(
            sentence(&[limit("Codex", 30.0, None, 0), limit("Claude", 9.0, Some(at), at + 3600)], at - 600, 3_600_000).unwrap(),
            "Claude is nearly used up. It lasts until about 14:38."
        );
        assert_eq!(sentence(&[limit("Claude", 20.0, None, at)], at - 600, 0).unwrap(), "Claude is low. It comes back at 13:38.");
        assert_eq!(sentence(&[limit("Claude", 20.0, None, 0)], at, 0).unwrap(), "Claude is low.");
        assert_eq!(sentence(&[limit("Claude", 0.0, None, at)], at - 600, 0).unwrap(), "Claude is used up. It comes back at 13:38.");
        // The clock is past the reset: no time in the past is promised.
        assert_eq!(sentence(&[limit("Claude", 0.0, None, at)], at + 5, 0).unwrap(), "Claude is used up.");
        let balance = Figure::Balance { name: "DeepSeek".into(), amount: 1.84, text: "$1.84".into() };
        assert_eq!(sentence(&[limit("Claude", 90.0, None, 0), balance.clone()], 0, 0).unwrap(), "DeepSeek has $1.84 left.");
        // The more urgent one is named.
        assert_eq!(sentence(&[balance, limit("Claude", 3.0, None, 0)], 0, 0).unwrap(), "Claude is low.");
    }

    #[test]
    fn the_tightest_limit_is_the_one_with_least_left() {
        let windows = [window(300, 10.0, 0), window(10_080, 76.0, 0)];
        assert_eq!(tightest(&windows, 0).unwrap().key.0, 10_080);
        assert!(tightest(&[], 0).is_none());
    }

    #[test]
    fn keys_go_only_to_the_official_address() {
        assert_eq!(official("openrouter", "https://openrouter.ai/api/v1"), Some("https://openrouter.ai/api/v1"));
        assert_eq!(official("openrouter", "https://openrouter.ai/api/v1/"), Some("https://openrouter.ai/api/v1"));
        assert_eq!(official("deepseek", "https://api.deepseek.com"), Some("https://api.deepseek.com"));
        assert_eq!(official("deepseek", "https://api.deepseek.com/v1"), Some("https://api.deepseek.com"));
        for bad in [
            "http://openrouter.ai/api/v1",
            "https://openrouter.ai.evil.com/api/v1",
            "https://evil.com/openrouter.ai/api/v1",
            "https://openrouter.ai@evil.com/api/v1",
            "https://openrouter.ai:8443/api/v1",
            "https://OPENROUTER.AI/api/v1x",
            "https://xopenrouter.ai/api/v1",
            " https://openrouter.ai/api/v1",
            "",
        ] {
            assert_eq!(official("openrouter", bad), None, "{bad}");
        }
        assert_eq!(official("deepseek", "https://api.deepseek.com.cn"), None);
        assert_eq!(official("deepseek", "https://openrouter.ai/api/v1"), None);
        // Only these two providers are read.
        assert_eq!(official("openai", "https://api.openai.com/v1"), None);
    }

    #[test]
    fn documented_answers_are_read() {
        // https://openrouter.ai/docs/api-reference/get-credits
        let credits = json::parse(r#"{"data":{"total_credits":50.5,"total_usage":26.4}}"#).unwrap();
        assert!((openrouter_credits(&credits).unwrap() - 24.1).abs() < 1e-9);
        assert_eq!(openrouter_credits(&json::parse(r#"{"error":{"code":403,"message":"no"}}"#).unwrap()), None);
        // https://openrouter.ai/docs/api-reference/api-keys/get-current-key
        let key = json::parse(r#"{"data":{"label":"sk-or-v1-0e6...1c96","limit":50,"limit_remaining":38.2,"limit_reset":"weekly","usage":11.8,"is_free_tier":false}}"#).unwrap();
        assert_eq!(openrouter_key(&key), (Some((50.0, 38.2)), Some("weekly".into())));
        let unlimited = json::parse(r#"{"data":{"limit":null,"limit_remaining":null,"limit_reset":null}}"#).unwrap();
        assert_eq!(openrouter_key(&unlimited), (None, None));
        // https://api-docs.deepseek.com/api/get-user-balance
        let deepseek_body = json::parse(r#"{"is_available":true,"balance_infos":[{"currency":"CNY","total_balance":"110.00","granted_balance":"10.00","topped_up_balance":"100.00"}]}"#).unwrap();
        assert_eq!(deepseek(&deepseek_body), [("CNY".to_owned(), 110.0)]);
        assert_eq!(deepseek(&json::parse("{}").unwrap()), []);
        assert_eq!(money(110.0, "CNY"), "¥110.00");
        assert_eq!(money(1.84, "USD"), "$1.84");
        assert_eq!(limit_text(38.2, 50.0, Some("weekly")), "$38.20 of $50 left this week");
        assert_eq!(limit_text(1.0, 2.5, None), "$1.00 of $2.50 left");
    }
}
