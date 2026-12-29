//! How much of a subscription's 5-hour and weekly limits is left, for the footer and `/usage`.
//! Claude's figures come from the running Claude Code, Codex's from the address its own
//! `/status` reads.
use crate::{Error, provider::Cancellation};
use json::JsonValue as Value;
use std::{collections::BTreeMap, sync::Mutex, time::{Duration, Instant}};

pub(crate) const CODEX: &str = "openai-codex";
const CODEX_URL: &str = "https://chatgpt.com/backend-api/wham/usage";
/// Codex is asked again after a reply at most this often.
const EVERY: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Window {
    /// How long it lasts in minutes, then the one model it is for. Also the order shown.
    pub key: (u64, String),
    pub used: f64,
    /// Seconds since 1970; 0 when not said.
    pub resets: u64,
}

#[derive(Clone, Default, Debug, PartialEq)]
pub(crate) struct Plan {
    pub windows: Vec<Window>,
    /// Codex: how many times the user may still reset the limits early.
    pub reset_credits: u64,
}

impl Plan {
    /// The highest share used now of its limits, 0 to 100: a limit whose reset time has passed
    /// counts as empty, as the footer shows it.
    pub(crate) fn used_now(&self) -> Option<f64> {
        self.windows.iter().map(Window::percent).reduce(f64::max)
    }

    /// When the limits that are used up now are back (seconds since 1970), 0 when not said.
    pub(crate) fn back(&self) -> u64 {
        self.windows.iter().filter(|w| w.percent() >= 100.0).map(|w| w.resets).max().unwrap_or(0)
    }
}

/// The figures of one account, by its figures key; never another account's.
pub(crate) fn of(key: &str) -> Option<Plan> {
    plans().get(key).filter(|plan| !plan.windows.is_empty()).cloned()
}

#[cfg(test)]
pub(crate) fn put(key: &str, plan: Plan) {
    plans().insert(key.to_owned(), plan);
}

static PLANS: Mutex<BTreeMap<String, Plan>> = Mutex::new(BTreeMap::new());
static RUNNING: Mutex<Option<(Cancellation, std::thread::JoinHandle<()>)>> = Mutex::new(None);
/// When a provider's figures last came in.
static UPDATED: Mutex<BTreeMap<String, Instant>> = Mutex::new(BTreeMap::new());
/// When Codex was asked, and for which account.
/// By figures key (`key(CODEX, id)`): when it was asked, and for which ChatGPT account.
static ASKED: Mutex<BTreeMap<String, (Instant, String)>> = Mutex::new(BTreeMap::new());

/// Figures are kept by account: the provider's id for its first account, `provider#id` for
/// another, so that one account's answer never shows on another.
pub(crate) fn key(provider: &str, account: &str) -> String {
    if account == crate::accounts::FIRST { provider.to_owned() } else { format!("{provider}#{account}") }
}

fn plans() -> std::sync::MutexGuard<'static, BTreeMap<String, Plan>> {
    PLANS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn all() -> Vec<(String, Plan)> {
    plans().iter().filter(|(_, plan)| !plan.windows.is_empty()).map(|(name, plan)| (name.clone(), plan.clone())).collect()
}

/// Signed out, or another ChatGPT account in that place: what was known of it is forgotten.
/// `signed_in`: each saved sign-in's figures key and the workspace and user it is for. `ASKED`
/// is taken once, and let go before the figures are cleared.
fn drop_stale(signed_in: &[(String, String)]) {
    let stale: Vec<String> = {
        let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
        let stale: Vec<String> = asked.iter().filter(|(k, (_, account))| !signed_in.iter().any(|(key, now)| key == *k && now == account))
            .map(|(k, _)| k.clone()).collect();
        for k in &stale {
            asked.remove(k);
        }
        stale
    };
    for k in stale {
        forget(&k);
    }
}

/// The sign-in of the account with figures key `key` changed: what is known of it belongs to
/// another sign-in. Its figures go, its read timer too, and a read still running for it is
/// dropped when it answers (it no longer matches [`ASKED`]).
pub(crate) fn forget(key: &str) {
    plans().remove(key);
    UPDATED.lock().unwrap_or_else(|e| e.into_inner()).remove(key);
    ASKED.lock().unwrap_or_else(|e| e.into_inner()).remove(key);
}

fn updated_now(key: &str) {
    UPDATED.lock().unwrap_or_else(|e| e.into_inner()).insert(key.to_owned(), Instant::now());
}

/// When figures for `provider` last came in, in this process.
pub(crate) fn updated(provider: &str) -> Option<Instant> {
    UPDATED.lock().unwrap_or_else(|e| e.into_inner()).get(provider).copied()
}

fn seconds(value: &Value) -> u64 {
    value.as_u64().or_else(|| Some(crate::session::parse_timestamp(value.as_str()?)? / 1000)).unwrap_or(0)
}

const FIVE_HOURS: u64 = 300;
const WEEK: u64 = 10_080;

/// Claude Code's `get_usage` answer. It is marked experimental: anything not understood is left out.
pub(crate) fn claude_report(key: &str, usage: &Value) {
    let limits = &usage["rate_limits"];
    let window = |minutes: u64, model: &str, used: &Value, resets: &Value| Some(Window {
        key: (minutes, crate::interactive::strip_ansi_and_controls(model, false)), used: used.as_f64()?, resets: seconds(resets),
    });
    let mut windows: Vec<Window> = [("five_hour", FIVE_HOURS), ("seven_day", WEEK)].into_iter()
        .filter_map(|(name, minutes)| window(minutes, "", &limits[name]["utilization"], &limits[name]["resets_at"])).collect();
    windows.extend(limits["limits"].members().filter(|limit| limit["kind"] == "weekly_scoped")
        .filter_map(|limit| window(WEEK, limit["scope"]["model"]["display_name"].as_str()?, &limit["percent"], &limit["resets_at"])));
    if !windows.is_empty() {
        plans().insert(key.to_owned(), Plan { windows, reset_credits: 0 });
        updated_now(key);
    }
}

/// The `rate_limit_info` Claude Code sends with a reply. It may name only some of the limits.
pub(crate) fn claude_event(key: &str, info: &Value) {
    let mut plans = plans();
    let plan = plans.entry(key.to_owned()).or_default();
    for (name, minutes) in [("five_hour", FIVE_HOURS), ("seven_day", WEEK)] {
        let now = &info["unifiedWindows"][name];
        let Some(used) = now["utilization"].as_f64() else { continue };
        let window = (minutes, String::new());
        plan.windows.retain(|known| known.key != window);
        plan.windows.push(Window { key: window, used: used * 100.0, resets: seconds(&now["resetsAt"]) });
        updated_now(key);
    }
    plan.windows.sort_by(|a, b| a.key.cmp(&b.key));
}

fn codex_plan(body: &Value) -> Plan {
    let limit = &body["rate_limit"];
    let mut windows: Vec<Window> = ["primary_window", "secondary_window"].into_iter().filter_map(|name| Some(Window {
        key: (limit[name]["limit_window_seconds"].as_u64()?.div_ceil(60), String::new()),
        used: limit[name]["used_percent"].as_f64()?, resets: seconds(&limit[name]["reset_at"]),
    })).collect();
    windows.sort_by(|a, b| a.key.cmp(&b.key));
    Plan { windows, reset_credits: body["rate_limit_reset_credits"]["available_count"].as_u64().unwrap_or(0) }
}

fn read_codex(key: &str, token: &str, account: &str, cancel: &Cancellation) -> Result<(), Error> {
    let workspace = account.split('/').next().unwrap_or_default();
    let headers = [
        format!("Authorization: Bearer {token}"), format!("chatgpt-account-id: {workspace}"), "originator: pi".to_owned(),
        format!("User-Agent: {}", crate::connection::user_agent()), "Accept: application/json".to_owned(),
    ];
    let (status, body) = crate::catalog::fetch_endpoint(CODEX_URL, &headers, cancel)?;
    if status != 200 {
        return Err(format!("Codex answered {status}").into());
    }
    let plan = codex_plan(&json::parse(&body)?);
    let asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    // Only while that record still holds this ChatGPT account: never on another.
    if asked.get(key).is_some_and(|(_, now)| now == account) {
        plans().insert(key.to_owned(), plan);
        updated_now(key);
    }
    Ok(())
}

/// Every saved Codex sign-in, the one in use and those parked beside it, also with none in use:
/// its figures key, the workspace and user it is for, its token and when that runs out.
fn codex_sign_ins(auth: &Value) -> Vec<(String, String, String, u64)> {
    crate::account_records::accounts(auth, CODEX).list.iter().filter_map(|account| {
        let record = crate::account_records::record(auth, CODEX, &account.id);
        let token = record["access"].as_str()?.to_owned();
        let who = crate::codex_responses::identity(&token).map(|(w, u)| format!("{w}/{u}"))?;
        Some((key(CODEX, &account.id), who, token, record["expires"].as_u64().unwrap_or(0)))
    }).collect()
}

/// Ask Codex in the background, when its subscription is signed in. What was known stays when it fails.
/// The sign-in is used as it is: renewing it here could be cut off by the end of Typo and lose it.
pub(crate) fn refresh_codex(registry: &crate::catalog::ProviderRegistrations, offline: bool) {
    let Ok(dir) = crate::resources::agent_dir() else { return };
    // An extension's own Codex sign-in is not for ChatGPT's address.
    let auth = (!registry.has_extension_oauth(CODEX)).then(|| crate::account_records::read(&dir, CODEX).ok()).flatten();
    let signed_in = auth.as_ref().map(codex_sign_ins).unwrap_or_default();
    drop_stale(&signed_in.iter().map(|(key, who, ..)| (key.clone(), who.clone())).collect::<Vec<_>>());
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    if crate::resources::offline(offline) || reading_codex() {
        return;
    }
    // A sign-in is used as it is: renewing a parked one here could be cut off by the end of Typo.
    let due: Vec<(String, String, String)> = signed_in.into_iter()
        .filter(|(key, _, _, expires)| *expires > crate::session::millis() && asked.get(key).is_none_or(|(at, _)| at.elapsed() >= EVERY))
        .map(|(key, account, token, _)| (key, account, token)).collect();
    if due.is_empty() {
        return;
    }
    for (key, account, _) in &due {
        asked.insert(key.clone(), (Instant::now(), account.clone()));
    }
    drop(asked);
    let cancel = Cancellation::default();
    let stop = cancel.clone();
    // One after another: one request at a time.
    let thread = std::thread::spawn(move || {
        for (key, account, token) in due {
            if cancel.aborted() {
                break;
            }
            let _ = read_codex(&key, &token, &account, &cancel);
        }
    });
    *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) = Some((stop, thread));
}

/// Whether Codex is being asked now.
pub(crate) fn reading_codex() -> bool {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|(_, thread)| !thread.is_finished())
}

/// Held while the chat is open. A request still running then ends with it.
pub(crate) struct Open;

impl Drop for Open {
    fn drop(&mut self) {
        crate::claude_code::end_limits();
        let running = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((stop, thread)) = running {
            stop.abort();
            let _ = thread.join();
        }
    }
}

/// `3h`, `6d`, or none when it is over or unknown.
fn until(resets: u64, now: u64) -> Option<String> {
    let minutes = resets.checked_sub(now).filter(|left| *left > 0)?.div_ceil(60);
    Some(match minutes {
        ..=90 => format!("{minutes}m"),
        ..=2880 => format!("{}h", minutes.div_ceil(60)),
        _ => format!("{}d", minutes.div_ceil(1440)),
    })
}

fn now() -> u64 {
    crate::session::millis() / 1000
}

impl Window {
    pub(crate) fn name(&self) -> String {
        let length = match self.key.0 {
            WEEK => "Week".to_owned(),
            43_200.. => "Month".to_owned(),
            1440 => "1 day".to_owned(),
            minutes if minutes % 1440 == 0 => format!("{} days", minutes / 1440),
            ..=60 => "1 hour".to_owned(),
            minutes => format!("{} hours", minutes.div_ceil(60)),
        };
        if self.key.1.is_empty() { length } else { format!("{length}, {} only", self.key.1) }
    }

    /// What is used now: a limit that has reset since is empty again.
    pub(crate) fn percent(&self) -> f64 {
        if self.resets > 0 && self.resets <= now() { 0.0 } else { self.used.clamp(0.0, 100.0) }
    }
}

/// Rounding never says that nothing is left, or that nothing was used.
pub(crate) fn percent_left(left: f64) -> String {
    match left {
        l if l > 0.0 && l < 1.0 => "under 1% left".to_owned(),
        l if l > 99.0 && l < 100.0 => "over 99% left".to_owned(),
        l => format!("{l:.0}% left"),
    }
}

/// `5h 88% left, resets in 3h · week 87% left, resets in 6d`
fn line(plan: &Plan, resets: bool) -> String {
    plan.windows.iter().filter(|window| window.key.1.is_empty()).map(|window| {
        let name = match window.key.0 {
            WEEK => "week".to_owned(),
            43_200.. => "month".to_owned(),
            minutes if minutes % 1440 == 0 => format!("{}d", minutes / 1440),
            minutes => format!("{}h", minutes.div_ceil(60)),
        };
        let resets = until(window.resets, now()).filter(|_| resets).map(|left| format!(", resets in {left}")).unwrap_or_default();
        format!("{name} {}{resets}", percent_left(100.0 - window.percent()))
    }).collect::<Vec<_>>().join(" · ")
}

/// For the footer of a chat, by the figures key of its account; without the reset times where
/// it is narrow.
pub(crate) fn footer(key: &str, resets: bool) -> Option<String> {
    plans().get(key).map(|plan| line(plan, resets)).filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_of_one_hour_or_one_day_is_named_in_the_singular() {
        let name = |minutes| Window { key: (minutes, String::new()), used: 0.0, resets: 0 }.name();
        assert_eq!((name(60).as_str(), name(1440).as_str()), ("1 hour", "1 day"));
        assert_eq!((name(300).as_str(), name(2880).as_str()), ("5 hours", "2 days"));
    }

    #[test]
    fn a_stale_sign_in_is_forgotten_without_waiting_on_itself() {
        let key = "openai-codex#cstale0000000";
        ASKED.lock().unwrap().insert(key.to_owned(), (Instant::now(), "w/old".into()));
        plans().insert(key.to_owned(), Plan::default());
        // Within a time limit: taking the same lock twice would never return.
        let done = std::thread::spawn(|| drop_stale(&[("openai-codex#cstale0000000".to_owned(), "w/new".to_owned())]));
        let until = Instant::now() + std::time::Duration::from_secs(5);
        while !done.is_finished() {
            assert!(Instant::now() < until, "drop_stale did not return");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!ASKED.lock().unwrap().contains_key(key) && !plans().contains_key(key));
    }

    #[test]
    fn a_codex_account_left_after_signing_out_of_the_other_still_has_its_limits_read() {
        use base64::Engine;
        let sign_in = |user: &str| {
            let claims = json::object! {"https://api.openai.com/auth":{chatgpt_account_id:"w",chatgpt_user_id:user}};
            let token = format!("made-up.{}.made-up", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(claims.dump()));
            json::object! {"type":"oauth",access:token,refresh:user,expires:1}
        };
        let mut auth = json::object! {"openai-codex":sign_in("a")};
        crate::account_records::add(&mut auth, CODEX, &sign_in("b"), true).unwrap();
        let both = codex_sign_ins(&auth);
        assert_eq!(both.len(), 2);
        let b = crate::account_records::in_use(&auth, CODEX);
        crate::account_records::logout(&mut auth, CODEX, b.as_deref()).unwrap();
        // None is in use now; the other keeps its figures, under the same key.
        assert!(!auth.has_key(CODEX));
        let left = codex_sign_ins(&auth);
        assert_eq!((left.len(), left[0].1.as_str()), (1, "w/a"));
        assert!(both.contains(&left[0]));
    }

    #[test]
    fn figures_belong_to_one_account_and_a_passed_reset_counts_as_empty() {
        let full = |resets: u64| Window { key: (300, String::new()), used: 100.0, resets };
        let gone_by = Plan { windows: vec![full(now() - 5)], reset_credits: 0 };
        assert_eq!((gone_by.used_now(), gone_by.back()), (Some(0.0), 0));
        let later = Plan { windows: vec![full(now() + 600), Window { key: (WEEK, String::new()), used: 40.0, resets: now() + 9000 }], reset_credits: 0 };
        assert_eq!((later.used_now(), later.back()), (Some(100.0), now() + 600));
        // Kept by account; another account's are never found in its place.
        let first = "test-figures";
        let second = key(first, "c0123456789ab");
        plans().insert(first.to_owned(), later.clone());
        assert!(of(&second).is_none());
        // A sign-in that changed forgets its own figures, timer and pending read alone.
        plans().insert(second.clone(), later.clone());
        ASKED.lock().unwrap().insert(second.clone(), (Instant::now(), "w/u".into()));
        forget(&second);
        assert!(of(&second).is_none() && !ASKED.lock().unwrap().contains_key(&second));
        assert_eq!(of(first), Some(later));
        forget(first);
    }

    #[test]
    fn an_exhausted_plan_is_back_after_the_last_exhausted_window_resets() {
        let mut plan = codex_plan(&json::object! {rate_limit:{
            primary_window:{used_percent:100,limit_window_seconds:18000,reset_at:3600},
            secondary_window:{used_percent:100,limit_window_seconds:604800,reset_at:90000}
        }});
        let row = |plan: &Plan, clock| crate::interactive::panel::usage_row(plan, clock, 0).unwrap().1;
        assert_eq!(row(&plan, 0), "used up until 01:00 tomorrow");
        plan.windows.reverse();
        assert_eq!(row(&plan, 0), "used up until 01:00 tomorrow");
        assert_eq!(row(&plan, 3600), "used up until 01:00 tomorrow");
        assert_eq!(row(&plan, 90000), "100% left");
    }

    #[test]
    fn both_subscriptions_are_read_and_shown_alike() {
        // As Claude Code 2.1.358 answered `get_usage`, with the times moved.
        let at = |seconds: u64| crate::session::timestamp((now() + seconds) * 1000).replace(".000Z", "+00:00");
        claude_report("claude-code", &json::object! {rate_limits:{five_hour:null,seven_day:{utilization:13,resets_at:at(6*86400-60)},
            limits:[{kind:"weekly_all",percent:13},{kind:"weekly_scoped",percent:2,resets_at:at(60),scope:{model:{display_name:"Fable"}}}]}});
        assert_eq!(footer("claude-code", true).unwrap(), "week 87% left, resets in 6d");
        // A reply names both, and the limit for one model stays.
        claude_event("claude-code", &json::object! {unifiedWindows:{five_hour:{utilization:0.5,resetsAt:now()+3*3600-60},seven_day:{utilization:0.14,resetsAt:now()-5}}});
        assert_eq!(footer("claude-code", true).unwrap(), "5h 50% left, resets in 3h · week 100% left");
        assert_eq!(footer("claude-code", false).unwrap(), "5h 50% left · week 100% left");
        let plan = plans()["claude-code"].clone();
        assert_eq!(plan.windows.iter().map(Window::name).collect::<Vec<_>>(), ["5 hours", "Week", "Week, Fable only"]);

        // The fields of Codex's own client.
        let plan = codex_plan(&json::object! {rate_limit:{secondary_window:{used_percent:40,limit_window_seconds:604800,reset_at:now()+86400*3-60},
            primary_window:{used_percent:7,limit_window_seconds:18000,reset_at:now()+1740}},rate_limit_reset_credits:{available_count:2}});
        assert_eq!((line(&plan, true).as_str(), plan.reset_credits), ("5h 93% left, resets in 29m · week 60% left, resets in 3d", 2));
        assert_eq!(codex_plan(&json::object! {}), Plan::default());
    }

    #[test]
    fn an_answer_for_one_account_never_shows_on_another() {
        let work = key("claude-code", "a7");
        assert_eq!((key("claude-code", crate::accounts::FIRST).as_str(), work.as_str()), ("claude-code", "claude-code#a7"));
        claude_event(&work, &json::object! {unifiedWindows:{five_hour:{utilization:0.9,resetsAt:now()+60}}});
        assert!(plans()[&work].windows[0].used > 89.0);
        assert!(plans().get("claude-code#a8").is_none());
        assert!(updated("claude-code#a8").is_none() && updated(&work).is_some());
        forget(&work);
        assert!(plans().get(&work).is_none());
    }
}
