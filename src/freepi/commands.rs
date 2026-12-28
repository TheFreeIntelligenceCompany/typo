//! FreePi interactive slash commands (`/usage`, `/buy-credits`, `/dashboard`,
//! `/tos`, `/privacy-policy`, `/close-other-session`, `/invite`, `/referrals`,
//! `/redeem`, `/feedback`, `/gift`, `/whats-new`).

use crate::{
    Error,
    freepi::{self, api, auth, credentials, credits, tools::active_jwt},
    resources,
};

fn parse_gift_credits(raw: &str) -> Option<u64> {
    let mut digits = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        match byte {
            b'0'..=b'9' => digits.push(char::from(byte)),
            b',' | b'_' => {}
            _ => return None,
        }
    }
    if digits.is_empty() {
        return None;
    }
    digits.parse().ok()
}

/// `/bug` in FreePi mode: the text goes to FreePi's `/bug-reports`.
pub(crate) fn bug_report(text: &str, model: Option<&str>) -> Result<String, Error> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Usage: /bug <what happened>".into());
    }
    let jwt = active_jwt()?;
    let session = freepi::state().lock().ok().map(|s| s.session_id.clone());
    let reply = api::send_bug_report(&freepi::base_url(), &jwt, text, session.as_deref(), model)
        .map_err(|error| plain_words(error, "bug"))?;
    let id = reply["id"].as_str().unwrap_or("recorded");
    Ok(format!("Thanks. Bug report received (#{id})."))
}

/// Dispatch a FreePi slash command. Returns `Ok(Some(output))` if handled,
/// or `Ok(None)` if `name` is not a FreePi command.
pub fn handle_slash(name: &str, arg: &str) -> Result<Option<String>, Error> {
    handle_for_mode(name, arg, true)
}

pub(crate) fn handle_for_mode(name: &str, arg: &str, free: bool) -> Result<Option<String>, Error> {
    run_command(name, arg, free).map_err(|error| plain_words(error, name))
}

/// Rule 8 for FreePi commands. The HTTP layer keeps its raw text, which other callers match on.
fn plain_words(error: Error, command: &str) -> Error {
    command_words(&error.to_string(), &freepi::base_url(), command).map_or(error, Into::into)
}

/// The server's sentence or "Could not reach FreePi", with a next step. None keeps the text.
fn command_words(raw: &str, base: &str, command: &str) -> Option<String> {
    let lost = ["curl", "FreePi API request timed out", "Empty or invalid HTTP response"];
    if lost.iter().any(|start| raw.starts_with(start)) {
        let endpoint = ("FreePi".to_owned(), base.to_owned());
        return Some(
            crate::interactive::transcript::plain_error(raw, Some(&endpoint))
                .unwrap_or_else(|| "Could not reach FreePi. Check your connection, then try again.".into()),
        );
    }
    let rest = raw.strip_prefix("HTTP ")?;
    let status: u16 = rest.get(..3)?.parse().ok()?;
    if status == 401 {
        return Some("Your FreePi sign-in has expired. Run /login.".into());
    }
    let said = rest.split_once(": ").map_or("", |(_, said)| said);
    let said = crate::interactive::strip_ansi_and_controls(said, false);
    let mut said = said.trim().to_owned();
    // A proxy's error page is not a sentence.
    if said.is_empty() || said.starts_with(['<', '{']) {
        said = format!("FreePi refused the request (HTTP {status})");
    }
    if !said.ends_with(['.', '!', '?']) {
        said.push('.');
    }
    if said.contains(" /") {
        return Some(said);
    }
    let step = match command {
        _ if status == 429 || status >= 500 => "Try again in a moment.".to_owned(),
        "redeem" => "Check the code, then run /redeem again.".to_owned(),
        _ => format!("Try /{command} again later."),
    };
    Some(format!("{said} {step}"))
}

fn run_command(name: &str, arg: &str, free: bool) -> Result<Option<String>, Error> {
    let base = freepi::base_url();
    match name {
        "buy-credits" => {
            let jwt = active_jwt()?;
            let me = api::fetch_me(&base, &jwt)?;
            if !freepi::publish_account(&base, &jwt, me.clone()) {
                return Err("FreePi sign-in changed. Run the command again.".into());
            }
            let url = me
                .buy_url
                .as_deref()
                .unwrap_or("https://freepi.ai/extra-credits");
            let opened = auth::open_browser(url);
            Ok(Some(format!(
                "Buy FreePi credits: {url}{}\nPacks: $5 → 50k credits · $10 → 100k · $50 → 525k · $250 → 2.75M (card or USDC)",
                if opened { " (opened in browser)" } else { "" }
            )))
        }
        "dashboard" => {
            let url = "https://freepi.ai/dashboard";
            let opened = auth::open_browser(url);
            Ok(Some(format!(
                "FreePi Dashboard: {url}{}",
                if opened { " (opened in browser)" } else { "" }
            )))
        }
        "tos" => Ok(Some("Terms of Service: https://freepi.ai/terms".into())),
        "privacy-policy" => Ok(Some("Privacy Policy: https://freepi.ai/privacy".into())),
        "close-other-session" => {
            let jwt = active_jwt()?;
            let val = api::reset_session(&base, &jwt)?;
            let released = val["released"].as_bool().unwrap_or(true);
            if released {
                Ok(Some(
                    "Released the other active FreePi session lease.".into(),
                ))
            } else {
                Ok(Some(
                    "No other active FreePi session lease was held.".into(),
                ))
            }
        }
        "invite" => {
            let jwt = active_jwt()?;
            let val = api::fetch_referral(&base, &jwt)?;
            let code = val["code"].as_str().unwrap_or("(unavailable)");
            let url = val["url"]
                .as_str()
                .or_else(|| val["link"].as_str())
                .unwrap_or("");
            if url.is_empty() {
                Ok(Some(format!("Your FreePi referral code: {code}")))
            } else {
                Ok(Some(format!(
                    "Your FreePi referral code: {code}\nShare link: {url}"
                )))
            }
        }
        "referrals" => {
            let jwt = active_jwt()?;
            let val = api::fetch_referral_status(&base, &jwt)?;
            Ok(Some(credits::format_referral_status(&val)))
        }
        "redeem" => {
            let code = arg.trim();
            if code.is_empty() {
                return Err("Usage: /redeem <code>".into());
            }
            let jwt = active_jwt()?;
            let val = api::redeem_code(&base, &jwt, code)?;
            Ok(Some(match val["credits_added"].as_i64() {
                Some(added) => format!("Redeemed code {code}: +{} credits added.", credits::format_number(added)),
                None => format!("Redeemed code {code}."),
            }))
        }
        "feedback" => {
            let text = arg.trim();
            if text.is_empty() {
                return Err("Usage: /feedback <message>".into());
            }
            let jwt = active_jwt()?;
            let sid = freepi::state().lock().ok().map(|s| s.session_id.clone());
            let val =
                api::send_bug_report(&base, &jwt, &format!("[feedback] {text}"), sid.as_deref(), None)?;
            let id = val["id"].as_str().unwrap_or("recorded");
            Ok(Some(format!("Feedback submitted (id: {id}). Thank you!")))
        }
        "gift" => {
            let jwt = active_jwt()?;
            if !api::fetch_me(&base, &jwt)?.owner_unlimited {
                return Err("Gift codes require the FreePi owner account.".into());
            }
            let trimmed = arg.trim();
            if trimmed.eq_ignore_ascii_case("list") {
                let val = api::list_gift_codes(&base, &jwt)?;
                Ok(Some(credits::format_gift_codes(&val).unwrap_or_else(
                    || "FreePi returned an invalid gift code list.".into(),
                )))
            } else {
                let amount = parse_gift_credits(trimmed)
                    .filter(|amount| *amount > 0)
                    .ok_or("Usage: /gift <credits|list>")?;
                let val = api::mint_gift_code(&base, &jwt, amount)?;
                Ok(Some(
                    credits::format_gift_mint(&val, amount)
                        .unwrap_or_else(|| "FreePi returned an invalid gift code response.".into()),
                ))
            }
        }
        "update" => {
            let current = freepi::typo_version();
            let mut lines = vec![format!("Typo v{current}")];
            if !free && arg.trim().eq_ignore_ascii_case("--check") {
                let latest = crate::packages::latest_version()?;
                lines.push(format!("Latest Typo release: v{latest}"));
            }
            if free && let Ok(info) = api::check_client_version(&base, active_jwt().ok().as_deref())
            {
                if let Some(ref typo_latest) = info.typo_latest {
                    lines.push(format!("Latest Typo release: v{typo_latest}"));
                }
                if let Some(ref notice) = info.typo_notice {
                    lines.push(notice.clone());
                }
            }
            if arg.trim().eq_ignore_ascii_case("--check") {
                lines.push(
                    "Run /update (or `typo update --self`) to install the latest Typo binary."
                        .into(),
                );
                return Ok(Some(lines.join("\n")));
            }
            // Invoke Typo's built-in SHA-256-verified self-updater (`typo update --self`).
            let mut update_args = vec!["update".to_owned(), "--self".to_owned()];
            if arg.trim().eq_ignore_ascii_case("--force") {
                update_args.push("--force".to_owned());
            }
            match crate::packages::run(update_args) {
                Ok(_) => {
                    lines.push("Done. If a new version was installed, /reload switches this session to it.".into());
                    Ok(Some(lines.join("\n")))
                }
                Err(err) => {
                    lines.push(format!("Not updated. {err}"));
                    Ok(Some(lines.join("\n")))
                }
            }
        }
        "tools" => super::tool_view::command(arg).map(Some),
        "whats-new" => {
            let current = freepi::typo_version();
            let mut out = format!("Typo v{current}\nRun /changelog for release notes.");
            if let Ok(st) = freepi::state().lock()
                && let Some(ref info) = st.latest_client_version
            {
                if let Some(latest) = info.typo_latest.as_ref().filter(|latest| *latest != current) {
                    out.push_str(&format!("\nLatest Typo release: v{latest}"));
                }
                for notice in [&info.typo_notice, &info.notice].into_iter().flatten() {
                    out.push_str(&format!("\n{notice}"));
                }
            }
            Ok(Some(out))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::{command_words, handle_slash, parse_gift_credits};

    #[test]
    fn command_errors_say_what_happened_and_what_to_do() {
        let base = "https://freepi.ai/api";
        let words = |raw| command_words(raw, base, "redeem").unwrap();
        assert_eq!(words("HTTP 404 (not_found): No such code"), "No such code. Check the code, then run /redeem again.");
        assert_eq!(words("HTTP 502: <html>bad</html>"), "FreePi refused the request (HTTP 502). Try again in a moment.");
        assert_eq!(words("HTTP 401: nope"), "Your FreePi sign-in has expired. Run /login.");
        assert!(words("curl: (6) Could not resolve host: freepi.ai").starts_with("Could not reach FreePi (freepi.ai)."));
        assert_eq!(command_words("Usage: /redeem <code>", base, "redeem"), None);
    }

    #[test]
    fn whats_new_shows_typos_version_and_points_to_the_changelog() {
        let text = handle_slash("whats-new", "").unwrap().unwrap();
        let start = format!("Typo v{}\nRun /changelog for release notes.", crate::freepi::typo_version());
        assert!(text.starts_with(&start), "{text}");
    }

    #[test]
    fn parses_grouped_gift_amounts_and_rejects_zero_invalid_or_overflow() {
        assert_eq!(parse_gift_credits("50,000"), Some(50_000));
        assert_eq!(parse_gift_credits("50_000"), Some(50_000));
        assert_eq!(parse_gift_credits("0"), Some(0));
        assert_eq!(parse_gift_credits(""), None);
        assert_eq!(parse_gift_credits("1.5"), None);
        assert_eq!(parse_gift_credits("-10"), None);
        assert_eq!(parse_gift_credits("18446744073709551616"), None);
    }
}

/// Extract the Nth-most-recent fenced code block (1-indexed) from markdown text.
pub fn extract_code_block(markdown: &str, index_from_end: usize) -> Option<String> {
    super::copy_blocks::extract(markdown, index_from_end)
}

/// Fetch live FreePi `/usage` report when signed in to FreePi.
pub fn live_usage_report() -> Result<Option<String>, Error> {
    let dir = resources::agent_dir()?;
    let base = freepi::base_url();
    let Some(cred) = credentials::load_credential(&dir, &base) else {
        return Ok(None);
    };
    let me = api::fetch_me(&base, &cred.token).map_err(|error| plain_words(error, "usage"))?;
    let stats = api::fetch_stats(&base, &cred.token).ok();
    if !freepi::publish_account(&base, &cred.token, me.clone()) {
        return Err("FreePi sign-in changed. Run the command again.".into());
    }
    Ok(Some(credits::format_usage_report(&me, stats.as_ref())))
}
