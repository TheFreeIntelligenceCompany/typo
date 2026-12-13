//! FreePi credits math, footer meter formatting, and limit notices.
//!
//! Mirrors `@freepi/shared/src/credits.ts` and `packages/pi-ads/src/meter.ts`.
//! Display-only: free usage is always shown in credits, never dollars.

use crate::freepi::api::MeResponse;
use json::JsonValue as Value;

/// Display peg: 1 USD of inference value = 40,000 / 3 credits.
pub const CREDITS_PER_USD: f64 = 40_000.0 / 3.0;
/// Fraction of daily allowance at or below which a low-credit warning is shown.
pub const LOW_CREDIT_FRACTION: f64 = 0.1;
/// Short footer label when running on spare capacity.
pub const SLOW_LANE_METER_LINE: &str = "spare capacity";

/// Convert USD to whole display credits.
pub fn usd_to_credits(usd: f64) -> i64 {
    (usd * CREDITS_PER_USD).round() as i64
}

/// Format an integer with US comma thousands separators (`12,400`).
pub fn format_number(n: i64) -> String {
    let negative = n < 0;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    for (i, ch) in digits.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if negative {
        out.push('-');
    }
    out.chars().rev().collect()
}

/// Fields used to format a plain-English quota/rate-limit notice.
#[derive(Debug, Clone)]
pub struct LimitNoticeFields {
    pub limit: String,
    pub retry_after_seconds: Option<u64>,
    pub remaining_credits_today: i64,
    pub lane: Option<String>,
    pub hourly_ceiling: Option<u64>,
}

/// Format a quota/rate-limit notice matching `@freepi/shared/src/credits.ts:formatLimitNotice`.
pub fn format_limit_notice(fields: &LimitNoticeFields) -> String {
    let slow = fields.lane.as_deref() == Some("slow")
        && fields.limit == "hourly_ceiling"
        && fields.hourly_ceiling.is_some();
    if slow {
        return "Our spare capacity is busy right now. Try again in a little while, or use /buy-credits to keep going at full speed.".to_owned();
    }

    let when = fields
        .retry_after_seconds
        .filter(|&s| s > 0)
        .map(|s| format!("in {} min", (s.div_ceil(60)).max(1)));

    match fields.limit.as_str() {
        "guest_allowance" => {
            if fields.remaining_credits_today > 0 {
                "Guest access is busy right now.".to_owned()
            } else {
                "Your guest trial is used up.".to_owned()
            }
        }
        "daily_cap" => match when {
            Some(w) => format!(
                "You've used today's free credits. Credits refill {w}, or keep going with /buy-credits."
            ),
            None => "You've used today's free credits. Keep going with /buy-credits.".to_owned(),
        },
        "rolling_cap" => match when {
            Some(w) => format!("You've reached your usage limit for now. Back {w}."),
            None => "You've reached your usage limit for now.".to_owned(),
        },
        "queue_wait" => match when {
            Some(w) => format!(
                "free-pi is busy right now. Try again {w}, or keep going with /buy-credits."
            ),
            None => {
                "free-pi is busy right now. Try again soon, or keep going with /buy-credits."
                    .to_owned()
            }
        },
        "global_cap" => match when {
            Some(w) => format!(
                "free-pi has reached its shared daily limit; this isn't your limit. Back {w}."
            ),
            None => "free-pi has reached its shared daily limit; this isn't your limit.".to_owned(),
        },
        other => {
            let label = match other {
                "hourly_ceiling" => "hourly limit".to_owned(),
                "concurrent" => "one request at a time".to_owned(),
                "concurrent_session" => "another session is active".to_owned(),
                _ => other.replace('_', " "),
            };
            let mut bits = vec![label];
            if let Some(w) = when {
                bits.push(format!("back {w}"));
            }
            bits.push(format!(
                "{} credits left today",
                format_number(fields.remaining_credits_today)
            ));
            bits.join(", ")
        }
    }
}

/// Format the concise footer credits status string for `Footer`.
pub fn format_meter_status(me: &MeResponse) -> Option<String> {
    if let Some(ref model) = me.earn_reward_model {
        let rem = me
            .earn_reward_remaining
            .map(format_number)
            .unwrap_or_else(|| "active".into());
        return Some(format!("★ REWARD MODE · {model} · {rem}"));
    }
    if me.lane.as_deref() == Some("fallback") {
        return Some(format!("0 credits · {SLOW_LANE_METER_LINE}"));
    }
    let remaining = me.remaining_credits_today?;
    let mut text = format_number(remaining);
    let extra = me.premium_credits.unwrap_or(0) + me.bonus_credits.unwrap_or(0);
    if extra > 0 {
        text.push_str(&format!(" + {}", format_number(extra)));
    }
    if me.guest {
        text.push_str(" credits left (guest)");
    } else {
        text.push_str(" credits left today");
    }
    Some(text)
}

/// Optional low-credit warning line when remaining daily credits <= 10% of allowance.
pub fn low_credit_warning(me: &MeResponse) -> Option<String> {
    let remaining = me.remaining_credits_today?;
    let allowance = me.allowance_credits?;
    if allowance <= 0 {
        return None;
    }
    if (remaining as f64) <= (allowance as f64) * LOW_CREDIT_FRACTION {
        let suffix = if let Some(ref url) = me.buy_url {
            format!(" · /buy-credits ({url})")
        } else {
            " · /buy-credits".to_owned()
        };
        if me.guest {
            Some(format!(
                "Low on credits: {} left · /login for a daily allowance",
                format_number(remaining)
            ))
        } else {
            Some(format!(
                "Low on credits: {} left today{suffix}",
                format_number(remaining)
            ))
        }
    } else {
        None
    }
}

/// Format `/usage` and `free_pi_usage` output from `/me` and `/me/stats`.
pub fn format_usage_report(me: &MeResponse, stats: Option<&Value>) -> String {
    let mut lines = Vec::new();
    if let Some(ref login) = me.github_login {
        lines.push(format!("Account: @{login}"));
    } else if me.guest {
        lines.push("Account: Guest trial (run /login for a daily free allowance)".into());
    }
    if let Some(rem) = me.remaining_credits_today {
        if let Some(total) = me.allowance_credits {
            lines.push(format!(
                "Daily free credits: {} / {} left today",
                format_number(rem),
                format_number(total)
            ));
        } else {
            lines.push(format!(
                "Daily free credits: {} left today",
                format_number(rem)
            ));
        }
    }
    if let Some(prem) = me.premium_credits
        && prem > 0
    {
        lines.push(format!("Purchased credits: {}", format_number(prem)));
    }
    if let Some(bonus) = me.bonus_credits
        && bonus > 0
    {
        lines.push(format!("Bonus credits: {}", format_number(bonus)));
    }
    if let Some(ref lane) = me.lane
        && lane == "fallback"
    {
        lines.push("Lane: spare capacity (use /buy-credits for full speed)".into());
    }
    if let Some(s) = stats
        && s.is_object()
    {
        if let Some(reqs) = s["total_requests"].as_i64() {
            lines.push(format!("Lifetime requests: {}", format_number(reqs)));
        }
        if let Some(tokens) = s["total_tokens"].as_i64() {
            lines.push(format!("Lifetime tokens: {}", format_number(tokens)));
        }
    }
    if let Some(ref notice) = me.notice
        && !notice.trim().is_empty()
    {
        lines.push(format!("Notice: {}", notice.trim()));
    }
    if lines.is_empty() {
        "No usage data available yet.".into()
    } else {
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usd_to_credits_matches_pack_peg() {
        assert_eq!(usd_to_credits(3.75), 50_000);
        assert_eq!(usd_to_credits(7.50), 100_000);
    }

    #[test]
    fn format_number_adds_commas() {
        assert_eq!(format_number(0), "0");
        assert_eq!(format_number(999), "999");
        assert_eq!(format_number(12_400), "12,400");
        assert_eq!(format_number(2_750_000), "2,750,000");
    }

    #[test]
    fn meter_status_formats_bonus_and_reward_mode() {
        let mut me = MeResponse {
            remaining_credits_today: Some(12_400),
            premium_credits: Some(50_000),
            ..Default::default()
        };
        assert_eq!(
            format_meter_status(&me).as_deref(),
            Some("12,400 + 50,000 credits left today")
        );
        me.earn_reward_model = Some("claude-opus-4-6".into());
        me.earn_reward_remaining = Some(25_000);
        assert_eq!(
            format_meter_status(&me).as_deref(),
            Some("★ REWARD MODE · claude-opus-4-6 · 25,000")
        );
    }
}
