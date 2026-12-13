//! FreePi interactive slash commands (`/usage`, `/buy-credits`, `/dashboard`,
//! `/tos`, `/privacy-policy`, `/close-other-session`, `/invite`, `/referrals`,
//! `/redeem`, `/feedback`, `/gift`, `/whats-new`).

use crate::{
    Error,
    freepi::{self, api, auth, credentials, credits},
    resources,
};

fn active_jwt() -> Result<String, Error> {
    let dir = resources::agent_dir()?;
    let base = freepi::base_url();
    credentials::load_credential(&dir, &base)
        .map(|c| c.token)
        .ok_or_else(|| "Not signed in to FreePi. Run /login first.".into())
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
            if let Ok(mut st) = freepi::state().lock() {
                st.latest_me = Some(me.clone());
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
                Ok(Some("Released the other active FreePi session lease.".into()))
            } else {
                Ok(Some("No other active FreePi session lease was held.".into()))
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
            Ok(Some(val.pretty(2)))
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
            Ok(Some(format!("Redeemed code {code}: +{added} credits added.")))
        }
        "feedback" => {
            let text = arg.trim();
            if text.is_empty() {
                return Err("Usage: /feedback <message>".into());
            }
            let jwt = active_jwt()?;
            let sid = freepi::state()
                .lock()
                .ok()
                .map(|s| s.session_id.clone());
            let val = api::send_bug_report(
                &base,
                &jwt,
                &format!("[feedback] {text}"),
                sid.as_deref(),
            )?;
            let id = val["id"].as_str().unwrap_or("recorded");
            Ok(Some(format!("Feedback submitted (id: {id}). Thank you!")))
        }
        "gift" => {
            let jwt = active_jwt()?;
            let trimmed = arg.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("list") {
                let val = api::list_gift_codes(&base, &jwt)?;
                Ok(Some(val.pretty(2)))
            } else {
                let amount: u64 = trimmed
                    .parse()
                    .map_err(|_| "Usage: /gift <credits|list>")?;
                let val = api::mint_gift_code(&base, &jwt, amount)?;
                let code = val["code"].as_str().unwrap_or("");
                let share = val["share"].as_str().unwrap_or("");
                Ok(Some(if share.is_empty() {
                    format!("Minted gift code ({amount} credits): {code}")
                } else {
                    format!("Minted gift code ({amount} credits): {code}\n{share}")
                }))
            }
        }
        "update" => {
            let current = freepi::typo_version();
            let mut lines = vec![format!("Typo v{current}")];
            if !free && arg.trim().eq_ignore_ascii_case("--check") {
                let latest = crate::packages::latest_version()?;
                lines.push(format!("Latest Typo release: v{latest}"));
            }
            if free && let Ok(info) = api::check_client_version(&base, active_jwt().ok().as_deref()) {
                if let Some(ref typo_latest) = info.typo_latest {
                    lines.push(format!("Latest Typo release: v{typo_latest}"));
                }
                if let Some(ref notice) = info.typo_notice {
                    lines.push(notice.clone());
                }
            }
            if arg.trim().eq_ignore_ascii_case("--check") {
                lines.push("Run /update (or `typo update --self`) to install the latest Typo binary.".into());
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
        "tools" => {
            let dir = resources::agent_dir()?;
            let path = dir.join("tools-mode");
            let mode = arg.trim().to_ascii_lowercase();
            if mode.is_empty() {
                let current = std::fs::read_to_string(&path)
                    .ok()
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "compact".into());
                Ok(Some(format!(
                    "Tool output display mode: {current} (usage: /tools compact|full|hidden)"
                )))
            } else if matches!(mode.as_str(), "compact" | "full" | "hidden") {
                std::fs::create_dir_all(&dir)?;
                std::fs::write(&path, format!("{mode}\n"))?;
                Ok(Some(format!("Tool output display mode set to: {mode}")))
            } else {
                Err("Usage: /tools [compact|full|hidden]".into())
            }
        }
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

/// Extract the Nth-most-recent fenced code block (1-indexed) from markdown text.
pub fn extract_code_block(markdown: &str, index_from_end: usize) -> Option<String> {
    let mut blocks = Vec::new();
    let mut in_fence = false;
    let mut current = Vec::new();
    for line in markdown.lines() {
        if line.trim_start().starts_with("```") {
            if in_fence {
                blocks.push(current.join("\n"));
                current.clear();
                in_fence = false;
            } else {
                in_fence = true;
            }
        } else if in_fence {
            current.push(line);
        }
    }
    if blocks.is_empty() || index_from_end == 0 || index_from_end > blocks.len() {
        return None;
    }
    Some(blocks[blocks.len() - index_from_end].clone())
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
    if let Ok(mut st) = freepi::state().lock() {
        st.latest_me = Some(me.clone());
    }
    Ok(Some(credits::format_usage_report(&me, stats.as_ref())))
}
