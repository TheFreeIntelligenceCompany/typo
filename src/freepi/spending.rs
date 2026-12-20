//! Conservative FreePi spending prompts and cost estimates.

use std::{
    collections::{HashMap, HashSet},
    sync::{Mutex, OnceLock},
};

use crate::{
    Error,
    agent::Agent,
    freepi::{
        self,
        api::{self, CatalogModel, MeResponse},
    },
};

const SPEND_SETTING: &str = "spendBonusCredits";
const PER_MILLION: f64 = 1_000_000.0;
const OUTPUT_TOKENS: u64 = 1_000;
const BIG_TURN_PERCENT: u64 = 10;
const BIG_TURN_MIN_CREDITS: u64 = 2_500;
const COMPACT_OFFER_MIN_TOKENS: u64 = 20_000;
const SWITCH_MIN_TOKENS: u64 = 20_000;
const LONG_SESSION_THRESHOLDS: [u64; 3] = [150_000, 300_000, 500_000];

pub const USE_THEM: &str = "Use them";
pub const NOT_NOW: &str = "Not now";
pub const ALWAYS_USE_THEM: &str = "Always use them (don't ask again)";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Balances {
    pub remaining_credits_today: Option<i64>,
    pub bonus_credits: Option<i64>,
    pub premium_credits: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rates {
    pub input_credits_per_mtok: f64,
    pub output_credits_per_mtok: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Send,
    SendWithNotice(String),
    Edit,
    Compact,
    Fresh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SavedDecision {
    NoPrompt,
    Ask { credits: i64 },
}

pub fn saved_credit_stake(access: Option<&str>, balances: Balances) -> i64 {
    match access {
        Some("premium_only") => balances.premium_credits.unwrap_or(0).max(0),
        Some("free") if balances.remaining_credits_today.is_some_and(|n| n <= 0) => {
            balances.bonus_credits.unwrap_or(0).max(0)
        }
        _ => 0,
    }
}

fn saved_decision(access: Option<&str>, balances: Balances) -> SavedDecision {
    match saved_credit_stake(access, balances) {
        credits if credits > 0 => SavedDecision::Ask { credits },
        _ => SavedDecision::NoPrompt,
    }
}

fn saved_credit_answer(answer: Option<&str>) -> Action {
    match answer {
        Some(USE_THEM | ALWAYS_USE_THEM) => Action::Send,
        _ => Action::Edit,
    }
}

pub fn estimate_turn_credits(input_tokens: u64, rates: Rates) -> u64 {
    if !rates.input_credits_per_mtok.is_finite()
        || !rates.output_credits_per_mtok.is_finite()
        || rates.input_credits_per_mtok < 0.0
        || rates.output_credits_per_mtok < 0.0
    {
        return 0;
    }
    let micro = (input_tokens as f64) * rates.input_credits_per_mtok
        + (OUTPUT_TOKENS as f64) * rates.output_credits_per_mtok;
    if !micro.is_finite() || micro >= (u64::MAX as f64) * PER_MILLION {
        return u64::MAX;
    }
    (micro / PER_MILLION).ceil() as u64
}

fn turn_micro_credits(input_tokens: u64, rates: Rates) -> f64 {
    (input_tokens as f64).ceil() * rates.input_credits_per_mtok
        + (OUTPUT_TOKENS as f64) * rates.output_credits_per_mtok
}

pub fn is_big_turn(input_tokens: u64, rates: Rates, premium_balance: i64) -> bool {
    if premium_balance <= 0
        || !rates.input_credits_per_mtok.is_finite()
        || !rates.output_credits_per_mtok.is_finite()
        || rates.input_credits_per_mtok < 0.0
        || rates.output_credits_per_mtok < 0.0
    {
        return false;
    }
    let micro = turn_micro_credits(input_tokens, rates);
    micro * 100.0 > (premium_balance as f64) * (BIG_TURN_PERCENT as f64) * PER_MILLION
        || micro >= (BIG_TURN_MIN_CREDITS as f64) * PER_MILLION
}

#[derive(Default)]
struct GuardState {
    accepted_saved: HashSet<&'static str>,
    asked_big_turn: HashMap<(String, String), u64>,
    last_sent_model: HashMap<String, String>,
    notified_model_switch: HashSet<(String, String)>,
    warned_long_threshold: HashMap<String, u64>,
}
static STATE: OnceLock<Mutex<GuardState>> = OnceLock::new();

fn read_auto() -> bool {
    crate::resources::agent_dir()
        .ok()
        .and_then(|dir| crate::resources::config(&dir, "settings.json").ok())
        .and_then(|settings| settings[SPEND_SETTING].as_bool())
        .unwrap_or(false)
}

fn write_auto(enabled: bool) -> Result<(), Error> {
    crate::resources::update_global_settings(|settings| {
        settings[SPEND_SETTING] = enabled.into();
        Ok(())
    })?;
    Ok(())
}

/// FreePi balance fields used by the pre-send saved-credit and big-turn guards.
fn current_balances() -> Option<Balances> {
    let dir = crate::resources::agent_dir().ok()?;
    let base = freepi::base_url();
    let credential = crate::freepi::credentials::load_credential(&dir, &base)?;
    let me = api::fetch_me(&base, &credential.token).ok()?;
    let balances = Balances::from(&me);
    freepi::publish_account(&base, &credential.token, me).then_some(balances)
}

impl From<&MeResponse> for Balances {
    fn from(me: &MeResponse) -> Self {
        Self {
            remaining_credits_today: me.remaining_credits_today,
            bonus_credits: me.bonus_credits,
            premium_credits: me.premium_credits,
        }
    }
}

fn catalog_models() -> Vec<CatalogModel> {
    freepi::state()
        .lock()
        .ok()
        .and_then(|state| {
            state
                .latest_client_version
                .as_ref()
                .map(|version| version.models.clone())
        })
        .unwrap_or_default()
}

fn unlimited_candidates(models: &[CatalogModel]) -> Vec<&CatalogModel> {
    let unlimited = |model: &&CatalogModel| {
        model.section.as_deref() != Some("private")
            && (model.access.as_deref() == Some("free_unlimited")
                || model.name.contains(crate::freepi::header::FREE_LABEL))
    };
    let main = models
        .iter()
        .filter(unlimited)
        .filter(|model| model.section.as_deref() != Some("defense"));
    let defense = models
        .iter()
        .filter(unlimited)
        .filter(|model| model.section.as_deref() == Some("defense"));
    main.chain(defense).collect()
}

fn allowance_candidates(models: &[CatalogModel]) -> Vec<&CatalogModel> {
    models
        .iter()
        .filter(|model| {
            model.access.as_deref() == Some("free")
                && model.section.as_deref() != Some("defense")
                && model.section.as_deref() != Some("private")
        })
        .collect()
}

fn fallback_candidate<'a>(
    candidates: &[&'a CatalogModel],
    current_id: &str,
) -> Option<&'a CatalogModel> {
    // Upstream avoids offering a model group if it already contains the active model,
    // even when another row in that group is available.
    if candidates.iter().any(|model| model.id == current_id) {
        return None;
    }
    candidates.iter().copied().find(|model| !model.unavailable)
}

fn model_target(model: &CatalogModel) -> (String, String) {
    let provider = if model.section.as_deref() == Some("defense") {
        freepi::DEFENSE_PROVIDER_ID
    } else {
        freepi::PROVIDER_ID
    };
    (provider.to_owned(), model.id.clone())
}

fn available_other<'a>(
    candidates: Vec<&'a CatalogModel>,
    current_id: &str,
) -> Option<&'a CatalogModel> {
    candidates
        .into_iter()
        .find(|model| !model.unavailable && model.id != current_id)
}

fn account_or_global_block(code: &str) -> bool {
    matches!(
        code,
        "ads_required"
            | "account_review"
            | "region_unavailable"
            | "concurrent_session"
            | "concurrent"
            | "guest_allowance"
            | "guest_unavailable"
            | "guest_login_required"
            | "global_cap"
            | "hourly_ceiling"
            | "upstream_error"
            | "upgrade_required"
            | "unauthorized"
            | "consent_required"
            | "ip_blocked"
            | "context_too_long"
            | "context_too_long_for_fallback"
            | "context_ceiling"
            | "first_prompt_too_long"
            | "payload_too_large"
            | "bad_request"
    )
}

fn paid_model_refusal(error: &freepi::errors::ParsedFreePiError) -> bool {
    if account_or_global_block(&error.code) {
        return false;
    }
    if matches!(
        error.code.as_str(),
        "model_requires_credits"
            | "premium_allowance"
            | "insufficient_credits"
            | "credits_required"
            | "premium_only"
            | "premium_required"
            | "insufficient_premium_credits"
            | "reward_required"
    ) {
        return true;
    }
    if error.status == Some(402) {
        return true;
    }
    if !matches!(error.status, Some(403 | 409 | 429)) {
        return false;
    }
    if matches!(
        error.limit.as_deref(),
        Some("spend_breaker" | "free_spend_stop" | "free-credits-three-models")
    ) {
        return true;
    }
    let message = error.message.to_ascii_lowercase();
    if message.contains("premium")
        || message.contains("credit_only")
        || message.contains("credits_only")
    {
        return true;
    }
    let words = message
        .split_whitespace()
        .map(|word| word.trim_matches(|ch: char| !ch.is_ascii_alphanumeric()))
        .collect::<Vec<_>>();
    words.windows(2).any(|pair| {
        matches!(pair[0], "require" | "requires") && matches!(pair[1], "credit" | "credits")
            || pair[0] == "insufficient" && matches!(pair[1], "credit" | "credits")
    })
}

fn daily_exhaustion_refusal(error: &freepi::errors::ParsedFreePiError) -> bool {
    matches!(
        error.code.as_str(),
        "daily_cap" | "rolling_cap" | "queue_wait" | "cap_hit"
    ) || error.code == "insufficient_credits"
        && (error.remaining_credits_today == Some(0)
            || error
                .message
                .to_ascii_lowercase()
                .contains("free allowance"))
}

fn free_offer_eligible(error: &freepi::errors::ParsedFreePiError) -> bool {
    !account_or_global_block(&error.code)
        && (freepi::errors::is_free_offer_code(&error.code) || paid_model_refusal(error))
}

/// Select the available FreePi fallback for a structured refusal. The caller decides whether
/// to show a choice or print a noninteractive `/model` hint; this function never sends a turn.
pub(crate) fn fallback(
    error: &freepi::errors::ParsedFreePiError,
    current_id: &str,
) -> Option<(String, String)> {
    let models = catalog_models();
    fallback_from(&models, error, current_id)
}

fn fallback_from(
    models: &[CatalogModel],
    error: &freepi::errors::ParsedFreePiError,
    current_id: &str,
) -> Option<(String, String)> {
    if !free_offer_eligible(error) {
        return None;
    }
    if matches!(
        current_id,
        crate::freepi::fusion::ID | crate::freepi::fusion::PICKER_ID
    ) {
        return None;
    }
    if let Some(model) = fallback_candidate(&unlimited_candidates(models), current_id) {
        return Some(model_target(model));
    }
    if daily_exhaustion_refusal(error)
        || !paid_model_refusal(error)
        || error.remaining_credits_today == Some(0)
    {
        return None;
    }
    fallback_candidate(&allowance_candidates(models), current_id).map(model_target)
}

/// Choose an available FreePi model for compaction, preferring free-unlimited models.
pub fn compact_free_model(models: &[CatalogModel], current_id: &str) -> Option<(String, String)> {
    available_other(unlimited_candidates(models), current_id)
        .or_else(|| available_other(allowance_candidates(models), current_id))
        .map(model_target)
}

fn session_id(agent: &Agent) -> String {
    agent
        .session
        .as_ref()
        .and_then(|s| s.header["id"].as_str())
        .unwrap_or("memory-session")
        .to_owned()
}

fn input_tokens(agent: &Agent, prompt: &str) -> u64 {
    let history = agent.history_tokens();
    let prompt_tokens = prompt.encode_utf16().count().div_ceil(4) as u64;
    history.saturating_add(prompt_tokens)
}

fn display_name(model: &CatalogModel) -> &str {
    model.display_name.as_deref().unwrap_or(&model.name)
}

fn model_access<'a>(models: &'a [CatalogModel], id: &str) -> Option<&'a CatalogModel> {
    models.iter().find(|m| m.id == id)
}

fn next_long_threshold(input_tokens: u64, previous: u64) -> Option<u64> {
    LONG_SESSION_THRESHOLDS
        .iter()
        .copied()
        .filter(|threshold| *threshold > previous && input_tokens >= *threshold)
        .max()
}

fn format_credits(n: i64) -> String {
    crate::freepi::credits::format_number(n)
}

/// Check one real interactive submission before it can spend saved or premium credits.
/// The caller applies `Compact`/`Fresh` and restores the prompt on `Edit`.
pub fn check(agent: &mut Agent, prompt: &str) -> Result<Action, Error> {
    let trimmed_prompt = prompt.trim_start();
    if trimmed_prompt.trim().is_empty()
        || (trimmed_prompt.starts_with('/') && !trimmed_prompt.starts_with("/skill:"))
        || !agent.interactive_prompt_available
    {
        return Ok(Action::Send);
    }
    let (provider, model_id) = {
        let selected = agent.selected()?;
        (selected.provider.clone(), selected.model.clone())
    };
    if !freepi::is_freepi_provider(&provider) {
        return Ok(Action::Send);
    }
    let models = catalog_models();
    let Some(model) = model_access(&models, &model_id) else {
        // The server controls access. A cold catalog is normal at startup,
        // and virtual models never appear in the server's physical rows.
        if super::fusion::is_model(&provider, &model_id) {
            return if super::fusion::premium_available() == Some(false) {
                Err(super::fusion::PREMIUM_REFUSAL.into())
            } else {
                Ok(Action::Send)
            };
        }
        return Ok(Action::Send);
    };
    let rates = model
        .input_credits_per_mtok
        .zip(model.output_credits_per_mtok)
        .filter(|(input, output)| {
            input.is_finite() && *input >= 0.0 && output.is_finite() && *output >= 0.0
        })
        .map(|(input, output)| Rates {
            input_credits_per_mtok: input,
            output_credits_per_mtok: output,
        });
    if model.tier.as_deref() == Some("premium") && rates.is_none() {
        return Err(
            "Could not verify the selected FreePi model's credit rates; nothing was sent.".into(),
        );
    }
    let access = model.access.as_deref();
    let session = session_id(agent);
    let saved_key = match access {
        Some("free") => Some("free"),
        Some("premium_only") => Some("premium_only"),
        _ => None,
    };
    let auto = read_auto();
    let accepted_saved = if let Some(key) = saved_key {
        STATE
            .get_or_init(Default::default)
            .lock()
            .map_err(|_| "Spending state unavailable")?
            .accepted_saved
            .contains(key)
    } else {
        false
    };
    let needs_balances = model.tier.as_deref() == Some("premium")
        || (!auto && saved_key.is_some() && !accepted_saved);
    let balances = if needs_balances {
        current_balances()
    } else {
        None
    };
    let saved = if auto {
        SavedDecision::NoPrompt
    } else {
        balances.map_or(SavedDecision::NoPrompt, |b| saved_decision(access, b))
    };
    if !accepted_saved {
        if let SavedDecision::Ask { credits } = saved {
            let title = if access == Some("free") {
                format!(
                    "Today's free credits are used up. This message will use the credits you bought or were given ({} left). Use them?",
                    format_credits(credits)
                )
            } else {
                format!(
                    "{} uses premium credits, not the daily free credits ({} left). Use them?",
                    display_name(model),
                    format_credits(credits)
                )
            };
            let answer = match crate::session_picker::select_dialog_with_message(
                &title,
                None,
                &[USE_THEM, NOT_NOW, ALWAYS_USE_THEM],
                Some(0),
                false,
            ) {
                Ok(answer) => answer,
                Err(e) => return Err(format!("Could not confirm credit use: {e}").into()),
            };
            if saved_credit_answer(answer.as_deref()) == Action::Edit {
                return Ok(Action::Edit);
            }
            if answer.as_deref() == Some(ALWAYS_USE_THEM) {
                if write_auto(true).is_err() {
                    return Ok(Action::SendWithNotice(
                        "Could not save the preference, so you will be asked again next time."
                            .into(),
                    ));
                }
            } else if let Some(key) = saved_key {
                STATE
                    .get_or_init(Default::default)
                    .lock()
                    .map_err(|_| "Spending state unavailable")?
                    .accepted_saved
                    .insert(key);
            }
        }
    }

    let context_tokens = input_tokens(agent, prompt);
    let mut state = STATE
        .get_or_init(Default::default)
        .lock()
        .map_err(|_| "Spending state unavailable")?;
    let after_switch = state
        .last_sent_model
        .get(&session)
        .is_some_and(|last| last != &model_id);
    let threshold_before = state
        .warned_long_threshold
        .get(&session)
        .copied()
        .unwrap_or(0);
    let long_threshold = (access != Some("free_unlimited"))
        .then(|| next_long_threshold(context_tokens, threshold_before))
        .flatten();
    let notice = long_threshold.map(|_| {
        format!("Long session (about {}k tokens): each turn resends the full conversation history, which uses more credits per turn. Run /compact to summarize history or /new to start fresh.", context_tokens.saturating_add(500) / 1_000)
    });
    if model.tier.as_deref() != Some("premium") {
        let switch_notice = if access == Some("free")
            && after_switch
            && context_tokens >= SWITCH_MIN_TOKENS
        {
            let key = (session.clone(), model_id.clone());
            state.notified_model_switch.insert(key).then(|| format!(
                "You switched to {}. This first message reloads the prompt cache and sends the whole conversation again (about {} tokens), so it uses more of today's credits than usual. /new starts fresh.",
                display_name(model), context_tokens.div_ceil(1_000).saturating_mul(1_000)
            ))
        } else {
            notice
        };
        if let Some(threshold) = long_threshold {
            state
                .warned_long_threshold
                .insert(session.clone(), threshold);
        }
        state.last_sent_model.insert(session, model_id);
        return Ok(switch_notice.map_or(Action::Send, Action::SendWithNotice));
    }
    let rates = rates.expect("premium model rates were checked before prompting");
    let balance = balances.and_then(|b| b.premium_credits).unwrap_or(0).max(0);
    let current_key = (session.clone(), model_id.clone());
    let estimate = estimate_turn_credits(context_tokens, rates);
    let asked_before = state.asked_big_turn.get(&current_key).copied();
    let may_reask = asked_before.is_none_or(|before| estimate >= before.saturating_mul(2));
    let switch_resend = after_switch && context_tokens >= SWITCH_MIN_TOKENS && balance > 0;
    let ask =
        balance > 0 && may_reask && (is_big_turn(context_tokens, rates, balance) || switch_resend);
    if ask {
        let title = if switch_resend {
            format!(
                "You switched to {}. This first message reloads the prompt cache and sends the whole conversation again: about {} credits. Send it?",
                display_name(model),
                crate::freepi::credits::format_number(estimate.min(i64::MAX as u64) as i64)
            )
        } else {
            format!(
                "This message will use about {} credits ({}% of your premium balance). Send it?",
                crate::freepi::credits::format_number(estimate.min(i64::MAX as u64) as i64),
                estimate.saturating_mul(100) / balance as u64
            )
        };
        let can_compact = provider != freepi::PRIVATE_PROVIDER_ID
            && context_tokens >= COMPACT_OFFER_MIN_TOKENS
            && compact_free_model(&models, &model_id).is_some();
        let options: &[&str] = if can_compact {
            &[
                "Compact with free model first",
                "Send it",
                "Start fresh with /new",
                "Cancel",
            ]
        } else {
            &["Send it", "Start fresh with /new", "Cancel"]
        };
        let title_message = notice.as_deref();
        let choice = crate::session_picker::select_dialog_with_message(
            &title,
            title_message,
            options,
            Some(if can_compact { 1 } else { 0 }),
            false,
        )
        .ok()
        .flatten();
        match choice.as_deref() {
            Some("Compact with free model first") if can_compact => return Ok(Action::Compact),
            Some("Send it") => {
                state.asked_big_turn.insert(current_key, estimate);
                if let Some(threshold) = long_threshold {
                    state
                        .warned_long_threshold
                        .insert(session.clone(), threshold);
                }
                state.last_sent_model.insert(session, model_id);
                return Ok(Action::Send);
            }
            Some("Start fresh with /new") => return Ok(Action::Fresh),
            _ => return Ok(Action::Edit),
        }
    }
    let switch_notice = if model.access.as_deref() == Some("free")
        && after_switch
        && context_tokens >= SWITCH_MIN_TOKENS
    {
        let key = (session.clone(), model_id.clone());
        if state.notified_model_switch.insert(key) {
            Some(format!(
                "You switched to {}. This first message reloads the prompt cache and sends the whole conversation again (about {} tokens), so it uses more of today's credits than usual. /new starts fresh.",
                display_name(model),
                context_tokens.div_ceil(1_000).saturating_mul(1_000)
            ))
        } else {
            None
        }
    } else {
        notice
    };
    if let Some(threshold) = long_threshold {
        state
            .warned_long_threshold
            .insert(session.clone(), threshold);
    }
    state.last_sent_model.insert(session, model_id);
    Ok(switch_notice.map_or(Action::Send, Action::SendWithNotice))
}

/// Read or update the persisted `/spend-bonus-credits` preference.
pub fn command(arg: &str) -> Result<String, Error> {
    let arg = arg.trim().to_ascii_lowercase();
    let auto = match arg.as_str() {
        "auto" | "on" => Some(true),
        "ask" | "off" => Some(false),
        "" => None,
        _ => return Ok("Usage: /spend-bonus-credits ask|off|auto|on".into()),
    };
    let enabled = if let Some(enabled) = auto {
        enabled
    } else {
        let current = read_auto();
        let selection = crate::session_picker::select_dialog_with_message(
            "Spend the credits you bought or were given:",
            None,
            &[
                if current {
                    "Ask before a message uses them"
                } else {
                    "Ask before a message uses them (current)"
                },
                if current {
                    "Use them without asking (current)"
                } else {
                    "Use them without asking"
                },
            ],
            Some(0),
            false,
        )?;
        let Some(selection) = selection else {
            return Ok(String::new());
        };
        selection.starts_with("Use them without asking")
    };
    write_auto(enabled)?;
    if enabled {
        Ok("Saved credits will be used without asking.".into())
    } else {
        STATE
            .get_or_init(Default::default)
            .lock()
            .map_err(|_| "Spending state unavailable")?
            .accepted_saved
            .clear();
        Ok("You will be asked before a message uses your saved credits.".into())
    }
}

/// Clear this process's one-time saved-credit consent after a user selects Ask.
pub fn reset_saved_credit_consent() {
    if let Ok(mut state) = STATE.get_or_init(Default::default).lock() {
        state.accepted_saved.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_credit_stake_uses_only_the_wallet_the_model_would_draw() {
        let b = Balances {
            remaining_credits_today: Some(0),
            bonus_credits: Some(900),
            premium_credits: Some(700),
        };
        assert_eq!(saved_credit_stake(Some("free"), b), 900);
        assert_eq!(saved_credit_stake(Some("premium_only"), b), 700);
        assert_eq!(saved_credit_stake(Some("free_unlimited"), b), 0);
        assert_eq!(saved_credit_stake(Some("unknown"), b), 0);
        assert_eq!(saved_credit_stake(Some("free"), Balances::default()), 0);
        assert_eq!(
            saved_credit_stake(Some("premium_only"), Balances::default()),
            0
        );
    }

    #[test]
    fn daily_allowance_prevents_a_bonus_credit_prompt() {
        assert_eq!(
            saved_credit_stake(
                Some("free"),
                Balances {
                    remaining_credits_today: Some(1),
                    bonus_credits: Some(99),
                    premium_credits: None,
                }
            ),
            0
        );
        assert_eq!(
            saved_credit_stake(
                Some("free"),
                Balances {
                    remaining_credits_today: Some(-1),
                    bonus_credits: Some(99),
                    premium_credits: None,
                }
            ),
            99
        );
    }

    #[test]
    fn percentage_boundary_is_strict_absolute_floor_is_inclusive_and_zero_never_prompts() {
        let rates = Rates {
            input_credits_per_mtok: 1_000_000.0,
            output_credits_per_mtok: 0.0,
        };
        assert!(!is_big_turn(100, rates, 1_000));
        assert!(is_big_turn(101, rates, 1_000));
        assert!(is_big_turn(2_500, rates, 1_000_000));
        assert!(!is_big_turn(10_000, rates, 0));
    }

    #[test]
    fn declined_or_dismissed_saved_credit_prompt_returns_editor_action() {
        assert_eq!(saved_credit_answer(Some(USE_THEM)), Action::Send);
        assert_eq!(saved_credit_answer(Some(ALWAYS_USE_THEM)), Action::Send);
        assert_eq!(saved_credit_answer(Some(NOT_NOW)), Action::Edit);
        assert_eq!(saved_credit_answer(None), Action::Edit);
        assert_eq!(saved_credit_answer(Some("unexpected")), Action::Edit);
    }

    #[test]
    fn daily_exhaustion_can_fall_back_to_unlimited_but_not_daily_allowance() {
        let models = vec![
            model("unlimited", "free_unlimited", "main", false),
            model("daily", "free", "main", false),
        ];
        let err = parsed_error(
            "daily_cap",
            Some(429),
            None,
            Some(0),
            "daily allowance used",
        );
        assert_eq!(
            fallback_from(&models, &err, "daily"),
            Some((freepi::PROVIDER_ID.into(), "unlimited".into()))
        );
        assert_eq!(fallback_from(&models, &err, "unlimited"), None);
        assert_eq!(
            fallback_from(&models, &err, crate::freepi::fusion::ID),
            None
        );
        assert_eq!(
            compact_free_model(&models, "daily"),
            Some((freepi::PROVIDER_ID.into(), "unlimited".into()))
        );
        assert_eq!(
            compact_free_model(&models, "unlimited"),
            Some((freepi::PROVIDER_ID.into(), "daily".into()))
        );
    }

    #[test]
    fn paid_refusal_uses_unlimited_first_then_daily_only_with_remaining_allowance() {
        let models = vec![model("daily", "free", "main", false)];
        let err = parsed_error(
            "premium_allowance",
            Some(402),
            None,
            Some(3),
            "premium credits required",
        );
        assert_eq!(
            fallback_from(&models, &err, "premium"),
            Some((freepi::PROVIDER_ID.into(), "daily".into()))
        );
        let exhausted = parsed_error(
            "insufficient_credits",
            Some(402),
            None,
            Some(0),
            "credits required",
        );
        assert_eq!(fallback_from(&models, &exhausted, "premium"), None);
        let daily_cap = parsed_error("daily_cap", Some(429), None, Some(3), "daily cap");
        assert_eq!(fallback_from(&models, &daily_cap, "premium"), None);
    }

    #[test]
    fn fallback_classifies_structured_paid_refusals_and_rejects_account_walls() {
        let models = vec![model("unlimited", "free_unlimited", "main", false)];
        let paid_text = parsed_error(
            "unknown",
            Some(403),
            Some("free_spend_stop"),
            None,
            "blocked",
        );
        assert_eq!(
            fallback_from(&models, &paid_text, "premium"),
            Some((freepi::PROVIDER_ID.into(), "unlimited".into()))
        );
        let paid_message =
            parsed_error("unknown", Some(429), None, None, "premium credits required");
        assert_eq!(
            fallback_from(&models, &paid_message, "premium"),
            Some((freepi::PROVIDER_ID.into(), "unlimited".into()))
        );
        for code in [
            "hourly_ceiling",
            "global_cap",
            "context_ceiling",
            "concurrent_session",
        ] {
            let blocked = parsed_error(code, Some(429), None, None, "try later");
            assert_eq!(fallback_from(&models, &blocked, "premium"), None, "{code}");
        }
    }

    #[test]
    fn fallback_skips_unavailable_private_and_current_groups_and_keeps_provider() {
        let models = vec![
            model("main-unlimited", "free_unlimited", "main", true),
            model("private-unlimited", "free_unlimited", "private", false),
            model("defense-unlimited", "free_unlimited", "defense", false),
            model("daily", "free", "main", false),
        ];
        let daily = parsed_error("daily_cap", Some(429), None, Some(0), "daily cap");
        assert_eq!(
            fallback_from(&models, &daily, "daily"),
            Some((
                freepi::DEFENSE_PROVIDER_ID.into(),
                "defense-unlimited".into()
            ))
        );
        let paid = parsed_error(
            "insufficient_credits",
            Some(402),
            None,
            Some(5),
            "premium credits",
        );
        assert_eq!(
            fallback_from(&models, &paid, "defense-unlimited"),
            Some((freepi::PROVIDER_ID.into(), "daily".into()))
        );
    }

    fn model(id: &str, access: &str, section: &str, unavailable: bool) -> CatalogModel {
        CatalogModel {
            id: id.into(),
            name: id.into(),
            display_name: None,
            section: Some(section.into()),
            access: Some(access.into()),
            tier: None,
            input_credits_per_mtok: None,
            output_credits_per_mtok: None,
            free: true,
            note: None,
            unavailable,
            vision: false,
            usage_x: None,
        }
    }

    fn parsed_error(
        code: &str,
        status: Option<u16>,
        limit: Option<&str>,
        remaining: Option<i64>,
        message: &str,
    ) -> freepi::errors::ParsedFreePiError {
        freepi::errors::ParsedFreePiError {
            status,
            code: code.into(),
            message: message.into(),
            limit: limit.map(str::to_owned),
            retry_after_seconds: None,
            remaining_credits_today: remaining,
            lane: None,
            hourly_ceiling: None,
        }
    }
}
