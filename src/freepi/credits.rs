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

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) enum ModelTier {
    Unlimited,
    Daily,
    Credits,
    Unspecified,
}

pub(crate) fn model_tier(model: &Value) -> ModelTier {
    match model["freepiAccess"]
        .as_str()
        .or_else(|| model["freepiTier"].as_str())
    {
        Some("free_unlimited") => ModelTier::Unlimited,
        Some("free") => ModelTier::Daily,
        Some("premium_only" | "premium") => ModelTier::Credits,
        _ if model["freepiFree"] == true => ModelTier::Daily,
        _ => ModelTier::Unspecified,
    }
}

pub(crate) fn model_badge(model: &Value) -> String {
    let mut badge = match model_tier(model) {
        ModelTier::Unlimited => " · Free Unlimited",
        ModelTier::Daily => " · Free Daily Allowance",
        ModelTier::Credits => " · Credit-only",
        ModelTier::Unspecified => "",
    }
    .to_owned();
    let no_route = if model["freepiHealthy"] == false { " · no route" } else { "" };
    if model_tier(model) == ModelTier::Unlimited {
        badge.push_str(no_route);
        return badge;
    }
    let usage = &model["freepiUsageX"];
    if let Some(x) = usage
        .as_str()
        .map(str::to_owned)
        .or_else(|| usage.as_f64().map(|x| x.to_string()))
        && x.len() <= 12
        && x.trim_start_matches('<')
            .parse::<f64>()
            .is_ok_and(|n| n.is_finite() && n >= 0.0)
    {
        let estimate = if x.starts_with('<') { "" } else { "~" };
        badge.push_str(&format!(" · {estimate}{x}x"));
    }
    badge.push_str(no_route);
    badge
}

pub(crate) fn switch_label(model: &Value) -> String {
    let provider = model["provider"].as_str().unwrap_or_default();
    let id = super::catalog::picker_id(provider, model["id"].as_str().unwrap_or_default());
    crate::interactive::strip_ansi_and_controls(
        &format!("{provider}/{id}{}", model_badge(model)),
        false,
    )
}

/// FreePi warns on selection before the separate large-turn decision at send time.
pub(crate) fn switch_cost_notice(model: &Value, tokens: u64) -> Option<String> {
    let usage = &model["freepiUsageX"];
    let costlier = usage
        .as_f64()
        .or_else(|| usage.as_str()?.parse::<f64>().ok())
        .is_some_and(|x| x.is_finite() && x > 1.0);
    if tokens < 2_000 || (!costlier && model_tier(model) != ModelTier::Credits) {
        return None;
    }
    let count = format_number(i64::try_from(tokens).unwrap_or(i64::MAX));
    Some(format!(
        "Your next message resends about {count} tokens at the new rate. This model cannot reuse the previous model’s cache. Use /new to start fresh."
    ))
}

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
                "Guest access is busy right now. Try again soon, or run /login free-pi to sign in.".to_owned()
            } else {
                "Your guest trial is used up. Run /login free-pi to keep going.".to_owned()
            }
        }
        "daily_cap" => match when {
            Some(w) => format!(
                "You've used today's free credits. Credits refill {w}, or keep going with /buy-credits."
            ),
            None => "You've used today's free credits. Keep going with /buy-credits.".to_owned(),
        },
        // Bought credits do not lift this limit; FreePi's free models are not subject to it.
        "rolling_cap" => match when {
            Some(w) => format!("You've reached your usage limit for now. Back {w}, or switch to a free FreePi model with /model."),
            None => "You've reached your usage limit for now. Try again later, or switch to a free FreePi model with /model.".to_owned(),
        },
        "queue_wait" => match when {
            Some(w) => format!(
                "FreePi is busy right now. Try again {w}, or keep going with /buy-credits."
            ),
            None => "FreePi is busy right now. Try again soon, or keep going with /buy-credits."
                .to_owned(),
        },
        "global_cap" => {
            let back = when.map_or("Try again later".to_owned(), |w| format!("Back {w}"));
            format!("FreePi has reached its shared daily limit; this isn't your limit. {back}, or switch to another provider with /model.")
        }
        other => {
            let label = match other {
                "hourly_ceiling" => "Hourly limit reached".to_owned(),
                "concurrent" => "One request at a time".to_owned(),
                "concurrent_session" => "Another session is active".to_owned(),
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
            let step = match other {
                "concurrent" => "Wait for the other reply to finish, then try again.",
                "concurrent_session" => "Run /close-other-session, then try again.",
                _ => "Try again later, or switch to another provider with /model.",
            };
            format!("{}. {step}", bits.join(", "))
        }
    }
}

/// The active streak (two days or more) of a signed-in user.
fn streak(me: &MeResponse) -> Option<&Value> {
    let streak = &me.raw["streak"];
    (streak["eligible"] == true && streak["days"].as_f64().is_some_and(|d| d >= 2.0))
        .then_some(streak)
}

/// Startup line, as `formatStreakGreeting` in free-pi-cli.
pub(crate) fn streak_greeting(me: &MeResponse) -> Option<String> {
    let streak = streak(me).filter(|_| !me.guest)?;
    safe_line(&streak["message"], 512)
        .or_else(|| safe_line(&streak["status_label"], 128))
        .or_else(|| {
            let badge = safe_line(&streak["badge"], 64).map(|b| format!(" ({b})")).unwrap_or_default();
            Some(format!("{}-day streak{badge}.", streak["days"].as_f64()?.floor()))
        })
}

/// Format the concise footer credits status string for `Footer`.
pub fn format_meter_status(me: &MeResponse) -> Option<String> {
    let status = meter_status(me)?;
    Some(match streak(me).and_then(|s| safe_line(&s["status_label"], 128)) {
        Some(label) if me.earn_reward_model.is_none() => format!("{status} · {label}"),
        _ => status,
    })
}

fn meter_status(me: &MeResponse) -> Option<String> {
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
    if let Some(login) = me
        .github_login
        .as_deref()
        .and_then(|login| safe_text(login, 80))
    {
        lines.push(format!("Account: @{login}"));
    } else if me.guest {
        lines.push("Account: Guest trial (run /login for a daily free allowance)".into());
    }
    let plan = if me.raw["subscription"].is_object() {
        subscription_line(&me.raw["subscription"])
    } else {
        stats.and_then(|s| {
            s["subscription"]
                .is_object()
                .then(|| subscription_line(&s["subscription"]))
                .flatten()
        })
    };
    if let Some(plan) = plan {
        lines.push(plan);
    }
    let stats_remaining = stats.and_then(|s| nonnegative_i64(&s["remaining_credits_today"]));
    let stats_allowance = stats.and_then(|s| nonnegative_i64(&s["allowance_credits"]));
    let remaining = stats_remaining.or_else(|| me.remaining_credits_today.filter(|n| *n >= 0));
    let allowance = stats_allowance.or_else(|| me.allowance_credits.filter(|n| *n >= 0));
    if let Some(rem) = remaining {
        let base = if let Some(total) = allowance {
            format!(
                "Daily allowance: {} / {} credits left today",
                format_number(rem),
                format_number(total)
            )
        } else {
            format!("Daily free credits: {} left today", format_number(rem))
        };
        let refill = stats.and_then(|s| format_refill(&s["refill_at"]));
        lines.push(match refill {
            Some(refill) if allowance.is_some() => {
                format!("{base} · refills {refill}")
            }
            _ => base,
        });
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
    if let Some(s) = stats.filter(|s| s.is_object()) {
        if let Some(reqs) = nonnegative_i64(&s["total_requests"]) {
            lines.push(format!("Lifetime requests: {}", format_number(reqs)));
        }
        if let (Some(prompt), Some(completion)) = (
            nonnegative_i64(&s["prompt_tokens_today"]),
            nonnegative_i64(&s["completion_tokens_today"]),
        ) {
            lines.push(format!(
                "Today tokens: {} prompt / {} completion",
                format_number(prompt),
                format_number(completion)
            ));
        }
        let lifetime_tokens = (
            nonnegative_i64(&s["lifetime"]["prompt_tokens"]),
            nonnegative_i64(&s["lifetime"]["completion_tokens"]),
        );
        if let (Some(prompt), Some(completion)) = lifetime_tokens {
            lines.push(format!(
                "Lifetime tokens: {} prompt / {} completion",
                format_number(prompt),
                format_number(completion)
            ));
        } else if let Some(tokens) = nonnegative_i64(&s["total_tokens"]) {
            lines.push(format!("Lifetime tokens: {}", format_number(tokens)));
        }
        if let Some(streak) = safe_line(&s["streak"]["message"], 512) {
            lines.push(streak);
        }
    }
    if let Some(notice) = me.notice.as_deref().and_then(|text| safe_text(text, 1024)) {
        lines.push(format!("Notice: {notice}"));
    }
    if lines.is_empty() {
        "No usage data available yet.".into()
    } else {
        lines.join("\n")
    }
}

/// Format only the public numeric status fields; never print the raw payload.
pub fn format_referral_status(status: &Value) -> String {
    let Some(signups) = nonnegative_i64(&status["signups"]) else {
        return "Referral status is unavailable.".into();
    };
    let mut lines = Vec::new();
    if signups == 0 {
        lines.push("No referrals yet. Run /invite to get your link.".into());
    } else {
        lines.push(format!("Signups via your code: {}", format_number(signups)));
        if let Some(qualified) = nonnegative_i64(&status["qualified"]) {
            lines.push(format!(
                "Qualified (made a first request): {}",
                format_number(qualified)
            ));
        }
        if let Some(active) = nonnegative_i64(&status["active_bonuses"]) {
            let mut line = format!("Active bonuses: {}", format_number(active));
            if active > 0
                && let Some(per_day) = nonnegative_i64(&status["active_bonus_credits_per_day"])
            {
                line.push_str(&format!(" (+{} credits/day extra)", format_number(per_day)));
            }
            lines.push(line);
        }
        if let Some(end) = format_date(&status["latest_bonus_ends_at"]) {
            lines.push(format!("Latest bonus ends: {end}"));
        }
    }
    let bonus = &status["own_bonus"];
    if bonus.is_object()
        && let (Some(credits), Some(end)) = (
            nonnegative_i64(&bonus["credits_per_day"]),
            format_date(&bonus["ends_at"]),
        )
    {
        lines.push(format!(
            "Your signup bonus: +{} credits/day until {end}",
            format_number(credits)
        ));
    }
    lines.join("\n")
}

/// Format the owner-only gift code list using only validated display fields.
pub fn format_gift_codes(response: &Value) -> Option<String> {
    let codes = &response["codes"];
    if !codes.is_array() {
        return None;
    }
    let total = codes.members().count();
    if total == 0 {
        return Some("No gift codes yet. Make one with /gift <credits>.".into());
    }
    const MAX_ROWS: usize = 100;
    let mut lines = Vec::new();
    for row in codes.members().take(MAX_ROWS) {
        let Some(code) = row["code"].as_str().and_then(safe_gift_code) else {
            continue;
        };
        let Some(amount) = nonnegative_i64(&row["credits"]) else {
            continue;
        };
        let mut line = format!("{code}  {} credits", format_number(amount));
        if let Some(date) = format_date(&row["created_at"]) {
            line.push_str(&format!("  {date}"));
        }
        if let Some(handle) = row["redeemed_by"]
            .as_str()
            .and_then(|handle| safe_text(handle, 80))
        {
            line.push_str(&format!("  used by {handle}"));
        } else if nonnegative_i64(&row["redemptions"]).is_some_and(|n| n > 0) {
            line.push_str("  used");
        } else {
            line.push_str("  unused");
        }
        lines.push(line);
    }
    if lines.is_empty() {
        return Some("No valid gift codes to show.".into());
    }
    if total > MAX_ROWS {
        lines.push(format!(
            "Showing the first {MAX_ROWS} of {total} gift codes."
        ));
    }
    Some(lines.join("\n"))
}

/// Format a newly minted owner gift code without printing invalid server text.
pub fn format_gift_mint(response: &Value, amount: u64) -> Option<String> {
    let code = safe_gift_code(response["code"].as_str()?)?;
    let mut text = format!("Gift code: {code}\n{} credits", format_unsigned(amount));
    if let Some(share) = response["share"].as_str().and_then(|s| safe_text(s, 2048)) {
        text.push('\n');
        text.push_str(&share);
    }
    Some(text)
}

fn safe_gift_code(code: &str) -> Option<String> {
    (!code.is_empty()
        && code.len() <= 128
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
    .then(|| code.to_owned())
}

fn format_unsigned(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn subscription_line(subscription: &Value) -> Option<String> {
    if !subscription.is_object() {
        return None;
    }
    let name = safe_text(subscription["plan_name"].as_str()?, 80)?;
    let end = format_date(&subscription["period_end"]);
    let line = match end {
        Some(end)
            if subscription["source"].as_str() == Some("stripe_sub")
                && subscription["cancel_at_period_end"].as_bool() == Some(false) =>
        {
            format!("Plan: {name} (renews {end})")
        }
        Some(end) => format!("Plan: {name} (ends {end})"),
        None => format!("Plan: {name}"),
    };
    Some(line)
}

fn nonnegative_i64(value: &Value) -> Option<i64> {
    value.as_i64().filter(|n| *n >= 0)
}

fn safe_line(value: &Value, limit: usize) -> Option<String> {
    safe_text(value.as_str()?, limit)
}

fn safe_text(value: &str, limit: usize) -> Option<String> {
    if value.is_empty() || value.chars().count() > limit {
        return None;
    }
    let cleaned = crate::interactive::strip_ansi_and_controls(value, false);
    let cleaned = cleaned.trim();
    (!cleaned.is_empty() && cleaned.chars().count() <= limit).then(|| cleaned.to_owned())
}

fn format_refill(value: &Value) -> Option<String> {
    // /me/stats supplies UTC; the published CLI labels this value in Eastern
    // Time, including the US daylight-saving transition dates.
    let raw = value.as_str()?;
    let (year, month, day) = parse_date_parts(raw)?;
    let time = raw.get(10..)?.strip_prefix('T')?;
    let bytes = time.as_bytes();
    if bytes.len() < 8 || bytes[2] != b':' || !raw.ends_with('Z') {
        return None;
    }
    let hour = std::str::from_utf8(&bytes[..2]).ok()?.parse::<u8>().ok()?;
    let minute = std::str::from_utf8(&bytes[3..5]).ok()?.parse::<u8>().ok()?;
    let second = std::str::from_utf8(&bytes[6..8]).ok()?.parse::<u8>().ok()?;
    if hour > 23 || minute > 59 || second > 59 || bytes[5] != b':' {
        return None;
    }
    let year = i64::from(year);
    let day_number = civil_days(year, i64::from(month), i64::from(day));
    let march_first = civil_days(year, 3, 1);
    let november_first = civil_days(year, 11, 1);
    let second_sunday_march = 8 + (7 - weekday(march_first)) % 7;
    let first_sunday_november = 1 + (7 - weekday(november_first)) % 7;
    let dst_start = civil_days(year, 3, second_sunday_march);
    let dst_end = civil_days(year, 11, first_sunday_november);
    let utc_seconds = u32::from(hour) * 3600 + u32::from(minute) * 60 + u32::from(second);
    let daylight = (day_number > dst_start || day_number == dst_start && utc_seconds >= 7 * 3600)
        && (day_number < dst_end || day_number == dst_end && utc_seconds < 6 * 3600);
    let offset_minutes = if daylight { -4 * 60 } else { -5 * 60 };
    let local_minutes =
        (i32::from(hour) * 60 + i32::from(minute) + offset_minutes).rem_euclid(24 * 60);
    let local_hour = (local_minutes / 60) as u8;
    let hour_12 = match local_hour % 12 {
        0 => 12,
        hour => hour,
    };
    let meridiem = if local_hour < 12 { "AM" } else { "PM" };
    let local_minute = local_minutes % 60;
    Some(format!("{hour_12}:{local_minute:02} {meridiem} ET"))
}

fn format_date(value: &Value) -> Option<String> {
    let (year, month, day) = parse_date_parts(value.as_str()?)?;
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    Some(format!(
        "{} {day}, {year}",
        *MONTHS.get(usize::from(month.checked_sub(1)?))?
    ))
}

fn parse_date_parts(raw: &str) -> Option<(u16, u8, u8)> {
    if raw.len() < 10 || !raw.is_char_boundary(10) {
        return None;
    }
    if raw.len() != 10 && (!raw[10..].starts_with('T') || !raw.ends_with('Z')) {
        return None;
    }
    if raw.len() > 10 {
        let time = raw.get(11..)?.strip_suffix('Z')?;
        let bytes = time.as_bytes();
        if bytes.len() < 8 || bytes[2] != b':' || bytes[5] != b':' {
            return None;
        }
        let hour = std::str::from_utf8(&bytes[..2]).ok()?.parse::<u8>().ok()?;
        let minute = std::str::from_utf8(&bytes[3..5]).ok()?.parse::<u8>().ok()?;
        let second = std::str::from_utf8(&bytes[6..8]).ok()?.parse::<u8>().ok()?;
        if hour > 23
            || minute > 59
            || second > 59
            || (bytes.len() > 8 && (bytes[8] != b'.' || bytes.len() == 9))
            || (bytes.len() > 9 && !bytes[9..].iter().all(u8::is_ascii_digit))
        {
            return None;
        }
    }
    let date = &raw[..10];
    let bytes = date.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year = std::str::from_utf8(&bytes[..4]).ok()?.parse::<u16>().ok()?;
    let month = std::str::from_utf8(&bytes[5..7]).ok()?.parse::<u8>().ok()?;
    let day = std::str::from_utf8(&bytes[8..10])
        .ok()?
        .parse::<u8>()
        .ok()?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if day == 0 || day > days_in_month {
        return None;
    }
    Some((year, month, day))
}

fn civil_days(year: i64, month: i64, day: i64) -> i64 {
    let year = year - if month <= 2 { 1 } else { 0 };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_part = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * month_part + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn weekday(days_since_epoch: i64) -> i64 {
    (days_since_epoch + 4).rem_euclid(7)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_message_names_a_step_that_lifts_that_limit() {
        let notice = |limit: &str| {
            format_limit_notice(&LimitNoticeFields { limit: limit.into(), retry_after_seconds: None, remaining_credits_today: 0, lane: None, hourly_ceiling: None })
        };
        // The server applies these whatever was bought.
        for limit in ["rolling_cap", "global_cap", "hourly_ceiling", "concurrent", "concurrent_session"] {
            assert!(!notice(limit).contains("/buy-credits"), "{limit}");
        }
        assert!(notice("rolling_cap").ends_with("switch to a free FreePi model with /model."));
        assert!(notice("concurrent_session").contains("/close-other-session"));
        assert!(notice("daily_cap").contains("/buy-credits"));
    }

    #[test]
    fn model_switch_explains_resending_history_only_for_costly_models() {
        let mut model = json::object! {
            provider:"free-pi", id:"deepseek-v4.1-flash-1017-ultrafast",
            freepiAccess:"premium_only", freepiFree:true
        };
        assert_eq!(
            switch_label(&model),
            "free-pi/deepseek-v4.1-flash-600tps · Credit-only"
        );
        assert!(switch_cost_notice(&model, 1999).is_none());
        let notice = switch_cost_notice(&model, 2000).unwrap();
        assert!(notice.contains("2,000") && notice.contains("/new"));
        model["freepiAccess"] = "free".into();
        assert!(switch_cost_notice(&model, 9000).is_none());
        model["freepiUsageX"] = "1.2".into();
        assert!(switch_cost_notice(&model, 9000).is_some());
        model["freepiUsageX"] = "<0.1".into();
        assert!(switch_cost_notice(&model, 9000).is_none());
    }

    #[test]
    fn picker_distinguishes_daily_credit_and_unlimited_despite_legacy_free_flag() {
        let daily = json::object! {freepiAccess:"free",freepiFree:true,freepiUsageX:"<0.1"};
        let limited = json::object! {freepiAccess:"premium_only",freepiFree:true,freepiUsageX:"2"};
        let unlimited = json::object! {freepiAccess:"free_unlimited",freepiUsageX:"3"};
        assert_eq!(model_badge(&daily), " · Free Daily Allowance · <0.1x");
        assert_eq!(model_badge(&limited), " · Credit-only · ~2x");
        assert_eq!(model_badge(&unlimited), " · Free Unlimited");
        assert!(model_tier(&unlimited) < model_tier(&daily));
        assert!(model_tier(&daily) < model_tier(&limited));
        assert_eq!(
            model_badge(&json::object! {freepiFree:true}),
            " · Free Daily Allowance"
        );
        assert_eq!(model_badge(&json::object! {freepiUsageX:"bad\\nvalue"}), "");
    }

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

    #[test]
    fn an_unhealthy_model_is_badged_in_the_picker() {
        let model = json::object! {freepiAccess:"free_unlimited", freepiHealthy:false};
        assert_eq!(model_badge(&model), " · Free Unlimited · no route");
    }

    #[test]
    fn a_streak_greets_and_labels_the_meter_from_two_days() {
        let mut me = MeResponse { remaining_credits_today: Some(5), ..Default::default() };
        me.raw = json::parse(r#"{"streak":{"eligible":true,"days":3,"status_label":"3-day streak"}}"#).unwrap();
        assert_eq!(streak_greeting(&me).as_deref(), Some("3-day streak"));
        assert_eq!(format_meter_status(&me).as_deref(), Some("5 credits left today · 3-day streak"));
        me.raw["streak"]["days"] = 1.into();
        assert_eq!(streak_greeting(&me), None);
        assert_eq!(format_meter_status(&me).as_deref(), Some("5 credits left today"));
    }

    #[test]
    fn usage_report_shows_plan_refill_tokens_and_streak_from_plain_data() {
        let me = MeResponse {
            remaining_credits_today: Some(12_400),
            allowance_credits: Some(15_000),
            raw: json::parse(
                r#"{"subscription":{"plan_name":"Pro","source":"stripe_sub","period_end":"2027-04-21T00:00:00Z","cancel_at_period_end":false}}"#,
            )
            .unwrap(),
            ..Default::default()
        };
        let stats = json::parse(
            r#"{"remaining_credits_today":12400,"allowance_credits":15000,"refill_at":"2026-12-21T00:00:00Z","prompt_tokens_today":1200,"completion_tokens_today":350,"lifetime":{"prompt_tokens":9000,"completion_tokens":2400},"streak":{"message":"Five-day streak: 400 bonus credits tomorrow."}}"#,
        )
        .unwrap();

        let report = format_usage_report(&me, Some(&stats));
        assert!(report.contains("Plan: Pro (renews Apr 21, 2027)"));
        assert!(report.contains("12,400 / 15,000 credits left today · refills 7:00 PM ET"));
        assert!(report.contains("Today tokens: 1,200 prompt / 350 completion"));
        assert!(report.contains("Lifetime tokens: 9,000 prompt / 2,400 completion"));
        assert!(report.contains("Five-day streak: 400 bonus credits tomorrow."));
    }

    #[test]
    fn refill_time_uses_eastern_standard_and_daylight_time() {
        assert_eq!(
            format_refill(&json::parse(r#""2026-12-21T00:00:00Z""#).unwrap()).as_deref(),
            Some("7:00 PM ET")
        );
        assert_eq!(
            format_refill(&json::parse(r#""2026-06-21T00:00:00Z""#).unwrap()).as_deref(),
            Some("8:00 PM ET")
        );
        assert!(format_refill(&json::parse(r#""not-a-date""#).unwrap()).is_none());
    }

    #[test]
    fn usage_report_handles_missing_and_invalid_optional_stats() {
        let me = MeResponse::default();
        assert_eq!(
            format_usage_report(&me, Some(&json::parse("{}").unwrap())),
            "No usage data available yet."
        );

        let stats = json::parse(
            r#"{"subscription":{"plan_name":"\u001b[31mPro","period_end":"too-long-invalid-date"},"refill_at":"not-a-date","prompt_tokens_today":999999999999999999999999,"completion_tokens_today":"many","lifetime":{"prompt_tokens":-1,"completion_tokens":2},"streak":{"message":"\u001b[31m"}}"#,
        )
        .unwrap();
        let report = format_usage_report(&me, Some(&stats));
        assert!(!report.contains("not-a-date"));
        assert!(!report.contains("999999999999999999999999"));
        assert!(!report.contains("many"));
        assert!(!report.contains("\u{1b}"));
        assert!(!report.contains("Lifetime tokens: -1"));
    }

    #[test]
    fn referral_status_formats_counts_bonuses_and_dates_without_raw_json() {
        let status = json::parse(
            r#"{"signups":4,"qualified":2,"active_bonuses":1,"active_bonus_credits_per_day":400,"latest_bonus_ends_at":"2027-04-21T00:00:00Z","own_bonus":{"credits_per_day":200,"ends_at":"2027-05-03T00:00:00Z"},"ignored":"private"}"#,
        )
        .unwrap();
        assert_eq!(
            format_referral_status(&status),
            "Signups via your code: 4\nQualified (made a first request): 2\nActive bonuses: 1 (+400 credits/day extra)\nLatest bonus ends: Apr 21, 2027\nYour signup bonus: +200 credits/day until May 3, 2027"
        );
    }

    #[test]
    fn referral_status_handles_empty_invalid_and_oversized_data() {
        assert_eq!(
            format_referral_status(&json::parse(r#"{"signups":0}"#).unwrap()),
            "No referrals yet. Run /invite to get your link."
        );
        let invalid = json::parse(
            r#"{"signups":999999999999999999999999,"qualified":"many","active_bonuses":-1,"latest_bonus_ends_at":"bad","own_bonus":{"credits_per_day":5,"ends_at":"bad"},"extra":"x"}"#,
        )
        .unwrap();
        assert_eq!(
            format_referral_status(&invalid),
            "Referral status is unavailable."
        );
    }

    #[test]
    fn gift_list_formats_balances_and_redemption_state() {
        let status = json::parse(
            r#"{"codes":[{"code":"GIFT-AB12","credits":50000,"created_at":"2027-04-21T00:00:00Z","redeemed_by":"alice","redemptions":1},{"code":"GIFT-CD34","credits":25000,"created_at":"2027-05-03T00:00:00Z","redeemed_by":null,"redemptions":0}]}"#,
        )
        .unwrap();
        assert_eq!(
            format_gift_codes(&status).as_deref(),
            Some(
                "GIFT-AB12  50,000 credits  Apr 21, 2027  used by alice\nGIFT-CD34  25,000 credits  May 3, 2027  unused"
            )
        );
    }

    #[test]
    fn gift_list_handles_empty_and_invalid_rows_without_printing_raw_data() {
        assert_eq!(
            format_gift_codes(&json::parse(r#"{"codes":[]}"#).unwrap()).as_deref(),
            Some("No gift codes yet. Make one with /gift <credits>.")
        );
        let invalid = json::parse(
            r#"{"codes":[{"code":"\u001b[31msecret","credits":999999999999999999999999,"created_at":"bad","redemptions":"many"}]}"#,
        )
        .unwrap();
        assert_eq!(
            format_gift_codes(&invalid).as_deref(),
            Some("No valid gift codes to show.")
        );
    }

    #[test]
    fn gift_list_caps_large_results() {
        let row = r#"{"code":"GIFT-AB12","credits":50000,"redemptions":0}"#;
        let rows = std::iter::repeat_n(row, 101).collect::<Vec<_>>().join(",");
        let status = json::parse(&format!(r#"{{"codes":[{rows}]}}"#)).unwrap();
        let report = format_gift_codes(&status).unwrap();
        assert!(report.contains("Showing the first 100 of 101 gift codes."));
        assert_eq!(report.lines().count(), 101);
    }

    #[test]
    fn gift_mint_formats_only_valid_server_text() {
        let response =
            json::parse(r#"{"code":"GIFT-AB12","share":"https://freepi.ai/gift"}"#).unwrap();
        assert_eq!(
            format_gift_mint(&response, 50_000).as_deref(),
            Some("Gift code: GIFT-AB12\n50,000 credits\nhttps://freepi.ai/gift")
        );
        let invalid = json::parse(r#"{"code":"\u001b[31msecret"}"#).unwrap();
        assert!(format_gift_mint(&invalid, 50_000).is_none());
    }
}
