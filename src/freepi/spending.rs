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
    Unknown,
    Ask { credits: i64 },
}

pub fn saved_credit_stake(access: Option<&str>, balances: Balances) -> i64 {
    match access {
        Some("premium_only" | "saved_free") => balances.premium_credits.unwrap_or(0).max(0),
        Some("free") if balances.remaining_credits_today.is_some_and(|n| n <= 0) => {
            balances.bonus_credits.unwrap_or(0).max(0)
        }
        _ => 0,
    }
}

fn saved_decision(access: Option<&str>, balances: Balances) -> SavedDecision {
    let missing = match access {
        Some("unknown") => true,
        Some("premium_only" | "saved_free") => balances.premium_credits.is_none(),
        Some("free") => balances
            .remaining_credits_today
            .is_none_or(|remaining| remaining <= 0 && balances.bonus_credits.is_none()),
        _ => false,
    };
    if missing {
        return SavedDecision::Unknown;
    }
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
    candidates
        .iter()
        .copied()
        .find(|model| !model.unavailable && model.healthy != Some(false))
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
    // No route for this model: take the server's suggestion when it is a free one.
    if error.reason.as_deref() == Some("route_unavailable") {
        let id = error.suggested_model.as_deref().filter(|id| *id != current_id)?;
        return unlimited_candidates(models)
            .into_iter()
            .chain(allowance_candidates(models))
            .find(|model| model.id == id && !model.unavailable && model.healthy != Some(false))
            .map(model_target);
    }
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

fn model_access<'a>(
    models: &'a [CatalogModel],
    provider: &str,
    id: &str,
) -> Option<&'a CatalogModel> {
    let id = if provider == freepi::PROVIDER_ID {
        super::catalog::alias_target(id).unwrap_or(id)
    } else {
        id
    };
    models.iter().find(|m| {
        let route = match m.section.as_deref() {
            Some("defense") => freepi::DEFENSE_PROVIDER_ID,
            Some("private") => freepi::PRIVATE_PROVIDER_ID,
            _ => freepi::PROVIDER_ID,
        };
        m.id == id && route == provider
    })
}

fn consent_key(access: Option<&str>, cached: bool) -> Option<&'static str> {
    match access {
        // An old daily allowance price may have changed to premium. Permission
        // to spend the daily overflow must not also cover this uncertainty.
        Some("free") if cached => Some("saved_free"),
        Some("free") => Some("free"),
        Some("premium_only") => Some("premium_only"),
        Some("free_unlimited") => None,
        _ => Some("unknown"),
    }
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
pub fn check(agent: &mut Agent, prompt: &mut String, sink: &crate::events::Events) -> Result<Action, Error> {
    check_submission(agent, prompt, Some(sink))
}

pub(crate) fn check_queued(agent: &mut Agent, prompt: &mut String) -> Result<Action, Error> {
    check_submission(agent, prompt, None)
}

fn check_submission(
    agent: &mut Agent,
    prompt: &mut String,
    sink: Option<&crate::events::Events>,
) -> Result<Action, Error> {
    let queued = sink.is_none();
    // The caller has already dispatched local slash commands. A template,
    // literal slash prefix or image-only input can still make a paid request.
    if !agent.interactive_prompt_available {
        return Ok(Action::Send);
    }
    let selected = agent.selected()?;
    let (provider, model_id) = (selected.provider.clone(), selected.model.clone());
    if !freepi::is_freepi_provider(&provider) {
        return Ok(Action::Send);
    }
    let models = catalog_models();
    let fusion = super::fusion::is_model(&provider, &model_id);
    if fusion && super::fusion::premium_available() == Some(false) {
        return Err(super::fusion::PREMIUM_REFUSAL.into());
    }
    let live = model_access(&models, &provider, &model_id);
    let cached = live.is_none() || super::catalog::using_cached_list();
    let descriptor = &selected.descriptor;
    let (name, tier, access, input, output) = if let Some(model) = live {
        (
            display_name(model),
            model.tier.as_deref(),
            model.access.as_deref(),
            model.input_credits_per_mtok,
            model.output_credits_per_mtok,
        )
    } else {
        (
            descriptor["name"].as_str().unwrap_or(&model_id),
            descriptor["freepiTier"].as_str(),
            descriptor["freepiAccess"].as_str(),
            descriptor["freepiInputCreditsPerMtok"].as_f64(),
            descriptor["freepiOutputCreditsPerMtok"].as_f64(),
        )
    };
    let name = name.to_owned();
    let owned_access = access.map(str::to_owned);
    let access = owned_access.as_deref();
    let premium = tier == Some("premium");
    let access = if fusion || (premium && access.is_none()) {
        Some("premium_only")
    } else {
        access
    };
    let rates = input
        .zip(output)
        .filter(|(input, output)| {
            input.is_finite() && *input >= 0.0 && output.is_finite() && *output >= 0.0
        })
        .map(|(input, output)| Rates {
            input_credits_per_mtok: input,
            output_credits_per_mtok: output,
        });
    if premium && rates.is_none() {
        return Err(
            "Could not verify the selected FreePi model's credit rates; nothing was sent.".into(),
        );
    }
    let session = session_id(agent);
    let saved_key = consent_key(access, cached);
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
    let needs_balances =
        premium || (!auto && saved_key.is_some_and(|key| key != "unknown") && !accepted_saved);
    let balances = if needs_balances {
        current_balances()
    } else {
        None
    };
    let saved = if auto || accepted_saved {
        SavedDecision::NoPrompt
    } else {
        saved_decision(saved_key, balances.unwrap_or_default())
    };
    // An unavailable balance is different from a verified zero balance.
    // Consent to this message must not waive subsequent checks.
    if saved == SavedDecision::Unknown
        || (premium && balances.and_then(|b| b.premium_credits).is_none())
    {
        // This path authorizes only one send. Ask before the lookup and
        // show the final estimate with the guide included before sending.
        if let Some(sink) = sink && agent.guide_pending() {
            let answer = crate::session_picker::select_dialog_with_message(
                "This message may use saved credits. Load the guide before deciding?",
                None,
                &["Edit message", "Load guide"],
                Some(0),
                false,
            )?;
            if answer.as_deref() != Some("Load guide") {
                return Ok(Action::Edit);
            }
            agent.expand_after_consent(prompt, sink)?;
        }
        let estimate = rates.map(|r| {
            format!(
                "Estimated cost for this message is {} credits.",
                estimate_turn_credits(input_tokens(agent, prompt), r)
            )
        });
        let title = if saved_key == Some("unknown") {
            "FreePi couldn't verify this model’s price. This message may use saved credits."
        } else {
            "FreePi couldn't check your balance. This message may use saved credits."
        };
        let answer = crate::session_picker::select_dialog_with_message(
            title,
            estimate.as_deref(),
            &["Edit message", "Send once"],
            Some(0),
            false,
        )?;
        return Ok(if answer.as_deref() == Some("Send once") {
            Action::Send
        } else {
            Action::Edit
        });
    }
    if let SavedDecision::Ask { credits } = saved {
        let title = if saved_key == Some("saved_free") {
            format!(
                "FreePi couldn't confirm current prices. This message may use premium credits ({} left). Use them?",
                format_credits(credits)
            )
        } else if access == Some("free") {
            format!(
                "Today's free credits are used up. This message will use the credits you bought or were given ({} left). Use them?",
                format_credits(credits)
            )
        } else {
            format!(
                "{} uses premium credits, not the daily free credits ({} left). Use them?",
                name,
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
            write_auto(true).map_err(|_| "Could not save the credit preference. Choose “Use them” to continue for this session.")?;
        } else if let Some(key) = saved_key {
            STATE
                .get_or_init(Default::default)
                .lock()
                .map_err(|_| "Spending state unavailable")?
                .accepted_saved
                .insert(key);
        }
    }

    // A declined saved-credit prompt must not contact the guide service
    // or materialize its files. The large-turn check needs the full text.
    if let Some(sink) = sink {
        agent.expand_after_consent(prompt, sink)?;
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
    if !premium {
        let switch_notice = if access == Some("free")
            && after_switch
            && context_tokens >= SWITCH_MIN_TOKENS
        {
            let key = (session.clone(), model_id.clone());
            state.notified_model_switch.insert(key).then(|| format!(
                "You switched to {}. This first message reloads the prompt cache and sends the whole conversation again (about {} tokens), so it uses more of today's credits than usual. /new starts fresh.",
                name, context_tokens.div_ceil(1_000).saturating_mul(1_000)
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
                name,
                crate::freepi::credits::format_number(estimate.min(i64::MAX as u64) as i64)
            )
        } else {
            format!(
                "This message will use about {} credits ({}% of your premium balance). Send it?",
                crate::freepi::credits::format_number(estimate.min(i64::MAX as u64) as i64),
                estimate.saturating_mul(100) / balance as u64
            )
        };
        let can_compact = !queued
            && provider != freepi::PRIVATE_PROVIDER_ID
            && context_tokens >= COMPACT_OFFER_MIN_TOKENS
            && compact_free_model(&models, &model_id).is_some();
        let options: &[&str] = if queued {
            &["Send it", "Cancel"]
        } else if can_compact {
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
            Some("Start fresh with /new") if !queued => return Ok(Action::Fresh),
            _ => return Ok(Action::Edit),
        }
    }
    let switch_notice = if access == Some("free")
        && after_switch
        && context_tokens >= SWITCH_MIN_TOKENS
    {
        let key = (session.clone(), model_id.clone());
        if state.notified_model_switch.insert(key) {
            Some(format!(
                "You switched to {}. This first message reloads the prompt cache and sends the whole conversation again (about {} tokens), so it uses more of today's credits than usual. /new starts fresh.",
                name,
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

/// A new account has its own balance, model history and large-turn thresholds.
pub(super) fn reset_account() {
    *STATE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = GuardState::default();
}

/// A different session must ask again, even when the account stays the same.
pub fn reset_saved_credit_consent() {
    if let Ok(mut state) = STATE.get_or_init(Default::default).lock() {
        state.accepted_saved.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slash_prompts_and_queued_followups_cannot_skip_price_checks() {
        use std::fs;
        let Some(root) = freepi::isolated_test_home(
            "freepi::spending::tests::slash_prompts_and_queued_followups_cannot_skip_price_checks",
        ) else {
            return;
        };
        fs::create_dir(root.join("prompts")).unwrap();
        let file = root.join("prompts/review.md");
        fs::write(&file, format!("/Review $1\n{}", "detail ".repeat(6000))).unwrap();
        let args = crate::Args {
            offline: true,
            no_extensions: true,
            ..Default::default()
        };
        let mut agent = Agent::load(&args, None).unwrap();
        agent.set_interactive_prompt_available(true);
        let mut entry = freepi::catalog::fallback_model(freepi::DEFAULT_BASE_URL, None);
        entry["freepiTier"] = "premium".into();
        entry["freepiAccess"] = "premium_only".into();
        entry.remove("freepiInputCreditsPerMtok");
        agent.connection = Some(
            crate::connection::Connection::catalog_model(&entry, &agent.prompt_resources.providers)
                .unwrap(),
        );
        let mut sink = crate::events::Events::terminal(false, false, false);
        let (mut expanded, _) = agent
            .prepare_interactive_prompt(("/review file".into(), Vec::new()), &mut sink)
            .unwrap()
            .unwrap();
        assert!(expanded.starts_with("/Review file"));
        assert!(input_tokens(&agent, &expanded) > input_tokens(&agent, "/review file") + 10_000);
        assert!(
            check(&mut agent, &mut expanded, &sink)
                .unwrap_err()
                .to_string()
                .contains("credit rates")
        );
        agent.args.offline = false;
        sink.queue = Some(Default::default());
        sink.set_editor_cursor("keep ".into(), "typing".into());
        for (delivery, line) in [("steer", "/review file"), ("followUp", "then summarize")] {
            sink.queue
                .as_ref()
                .unwrap()
                .lock()
                .unwrap()
                .push_user((line.into(), Vec::new()), &delivery.into())
                .unwrap();
        }
        assert!(agent.dequeue_checked(&sink, false).unwrap().is_empty());
        assert_eq!(
            sink.draft_handle().lock().unwrap().declined_prompts,
            ["/review file"]
        );
        assert!(agent.dequeue_checked(&sink, true).unwrap().is_empty());
        assert!(
            sink.queue
                .as_ref()
                .unwrap()
                .lock()
                .unwrap()
                .restore()
                .is_empty()
        );
        let draft = sink.draft_handle();
        let draft = draft.lock().unwrap();
        assert_eq!(draft.declined_prompts, ["/review file", "then summarize"]);
        assert_eq!((&*draft.before, &*draft.after), ("keep ", "typing"));
        drop(draft);

        let model = &mut agent.connection.as_mut().unwrap().descriptor;
        model["freepiTier"] = "free".into();
        model["freepiAccess"] = "free_unlimited".into();
        sink.queue
            .as_ref()
            .unwrap()
            .lock()
            .unwrap()
            .push_user(("/review file".into(), Vec::new()), &"followUp".into())
            .unwrap();
        let accepted = agent.dequeue_checked(&sink, true).unwrap();
        assert!(
            matches!(&accepted[..], [crate::rpc::TurnInput::User((text, _))] if text == &expanded)
        );
    }

    #[test]
    fn missing_access_metadata_is_not_an_unlimited_model() {
        for access in [None, Some("unrecognized")] {
            assert_eq!(
                saved_decision(consent_key(access, true), Balances::default()),
                SavedDecision::Unknown
            );
        }
        assert_eq!(
            saved_decision(
                consent_key(Some("free_unlimited"), true),
                Balances::default()
            ),
            SavedDecision::NoPrompt
        );
    }

    #[test]
    fn cached_free_list_needs_its_own_premium_credit_decision() {
        assert_eq!(consent_key(Some("free"), true), Some("saved_free"));
        assert_ne!(
            consent_key(Some("free"), true),
            consent_key(Some("free"), false)
        );
        assert_eq!(consent_key(Some("free_unlimited"), true), None);
        assert_eq!(
            consent_key(Some("premium_only"), true),
            Some("premium_only")
        );
        let balances = Balances {
            remaining_credits_today: Some(3_000),
            bonus_credits: Some(20),
            premium_credits: Some(800),
        };
        assert_eq!(
            saved_decision(Some("free"), balances),
            SavedDecision::NoPrompt
        );
        assert_eq!(
            saved_decision(Some("saved_free"), balances),
            SavedDecision::Ask { credits: 800 }
        );
        assert_eq!(
            saved_decision(Some("saved_free"), Balances::default()),
            SavedDecision::Unknown
        );
    }

    #[test]
    fn cached_catalog_preserves_pricing_for_turn_estimates() {
        let mut paid = model("paid", "premium_only", "main", false);
        paid.tier = Some("premium".into());
        paid.input_credits_per_mtok = Some(20_000.0);
        paid.output_credits_per_mtok = Some(100_000.0);
        let descriptor = freepi::catalog::catalog_model_to_json(
            freepi::PROVIDER_ID,
            freepi::DEFAULT_BASE_URL,
            &paid,
        );
        assert_eq!(
            descriptor["freepiInputCreditsPerMtok"].as_f64(),
            paid.input_credits_per_mtok
        );
        assert_eq!(
            descriptor["freepiOutputCreditsPerMtok"].as_f64(),
            paid.output_credits_per_mtok
        );
    }

    #[test]
    fn unknown_balances_cannot_silently_authorize_saved_credit_use() {
        for access in ["premium_only", "free"] {
            assert_ne!(
                saved_decision(Some(access), Balances::default()),
                SavedDecision::NoPrompt
            );
        }
        assert_ne!(
            saved_decision(
                Some("free"),
                Balances {
                    remaining_credits_today: Some(0),
                    ..Default::default()
                }
            ),
            SavedDecision::NoPrompt,
        );
        assert_eq!(
            saved_decision(
                Some("free"),
                Balances {
                    remaining_credits_today: Some(2),
                    ..Default::default()
                }
            ),
            SavedDecision::NoPrompt,
        );
        assert_eq!(
            saved_decision(Some("free_unlimited"), Balances::default()),
            SavedDecision::NoPrompt
        );
    }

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
    fn a_model_without_a_route_offers_only_a_listed_free_suggestion() {
        let models = vec![
            model("spare", "free_unlimited", "main", false),
            model("paid", "premium_only", "main", false),
        ];
        let refusal = |suggested: &str| {
            freepi::errors::parse_provider_error(&format!(
                r#"503: {{"code":"no_serving_step","message":"no route","reason":"route_unavailable","suggested_model":"{suggested}"}}"#
            ))
            .unwrap()
        };
        assert_eq!(
            fallback_from(&models, &refusal("spare"), "daily"),
            Some((freepi::PROVIDER_ID.into(), "spare".into()))
        );
        assert_eq!(fallback_from(&models, &refusal("paid"), "daily"), None);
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
            healthy: None,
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
            server_wording: false,
            reason: None,
            suggested_model: None,
        }
    }
}
