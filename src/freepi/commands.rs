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
    let reply = api::send_bug_report(&freepi::base_url(), &jwt, text, session.as_deref(), model)?;
    let id = reply["id"].as_str().unwrap_or("recorded");
    Ok(format!("Thanks. Bug report received (#{id})."))
}

/// Dispatch a FreePi slash command. Returns `Ok(Some(output))` if handled,
/// or `Ok(None)` if `name` is not a FreePi command.
pub fn handle_slash(name: &str, arg: &str) -> Result<Option<String>, Error> {
    handle_for_mode(name, arg, true)
}

pub(crate) fn handle_for_mode(name: &str, arg: &str, free: bool) -> Result<Option<String>, Error> {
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
            let added = val["credits_added"]
                .as_i64()
                .map(credits::format_number)
                .unwrap_or_else(|| "credits".into());
            Ok(Some(format!(
                "Redeemed code {code}: +{added} credits added."
            )))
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
                    lines.push("Self-update finished. Run /reload-app to hot-reload the new binary in place.".into());
                    Ok(Some(lines.join("\n")))
                }
                Err(err) => {
                    lines.push(format!("Self-update skipped/failed: {err}"));
                    lines.push("You can also update manually via `npx -y free-typo-code@latest` or `cargo install --locked --force free-typo-code`.".into());
                    Ok(Some(lines.join("\n")))
                }
            }
        }
        "tools" => super::tool_view::command(arg).map(Some),
        "whats-new" => {
            let mut out = format!("Typo FreePi Harness v{}", freepi::client_version());
            if let Ok(st) = freepi::state().lock()
                && let Some(ref info) = st.latest_client_version
            {
                if let Some(ref latest) = info.latest {
                    out.push_str(&format!("\nLatest FreePi CLI: {latest}"));
                }
                if let Some(ref notice) = info.notice {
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
    use super::parse_gift_credits;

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
    let me = api::fetch_me(&base, &cred.token)?;
    let stats = api::fetch_stats(&base, &cred.token).ok();
    if !freepi::publish_account(&base, &cred.token, me.clone()) {
        return Err("FreePi sign-in changed. Run the command again.".into());
    }
    Ok(Some(credits::format_usage_report(&me, stats.as_ref())))
}
