//! Replay the last session request shortly before its prompt cache expires.
use crate::{
    Error,
    connection::Connection,
    events::Events,
    extensions::Extensions,
    provider::{self, Cancellation},
    session::millis,
};
use json::{JsonValue as Value, object};
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, mpsc::SyncSender},
    time::Duration,
};

pub(crate) fn prompt_tokens(usage: &Value) -> u64 {
    ["input", "cacheRead", "cacheWrite"]
        .into_iter()
        .map(|k| usage[k].as_u64().unwrap_or(0))
        .fold(0, u64::saturating_add)
}
fn decision(model: &Value, tokens: u64, idle: bool) -> Value {
    let price = |k: &str| model["cost"][k].as_f64().unwrap_or(0.) / 1_000_000.;
    let read = tokens as f64 * price("cacheRead");
    let write = price("cacheWrite");
    let miss = tokens as f64 * if write > 0. { write } else { price("input") };
    let miss_cost = (miss - read).max(0.);
    let warm = read + price("output");
    let probability = if idle { 0.15 } else { 1. };
    let savings = probability * miss_cost - warm;
    object! {phase:if idle{"idle"}else{"streaming"},warmCost:warm,missCost:miss_cost,continuationProbability:probability,expectedSavings:savings,economicsAvailable:tokens>0 &&(read>0.||miss>0.),action:if savings>=0.05{"warm"}else{"stop"}}
}
pub(crate) fn lifetime(descriptor: &Value) -> u64 {
    lifetime_for(descriptor, std::env::var("PI_CACHE_RETENTION").as_deref() == Ok("long"))
}

fn lifetime_for(descriptor: &Value, long: bool) -> u64 {
    let tier = if long && descriptor["compat"]["supportsLongCacheRetention"] != false {
        "long"
    } else {
        "short"
    };
    (descriptor["promptCache"][tier].as_f64().unwrap_or(0.) * 1000.) as u64
}

pub(crate) fn delay(ttl: u64) -> Option<u64> {
    (ttl > 10_000).then(|| {
        (ttl / 10 * 9 + (ttl % 10 * 9) / 10)
            .min(ttl - 10_000)
            .max(1)
    })
}
struct Run {
    started: u64,
    next: u64,
    deadline: u64,
    idle: bool,
    refreshing: bool,
    overridden: bool,
    cancel: Cancellation,
    model: Value,
    tokens: u64,
    extension_context: Option<Arc<Mutex<Value>>>,
}
struct State {
    generation: u64,
    run: Option<Run>,
    inactive: Value,
    pending: VecDeque<(String, Value)>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            generation: 0,
            run: None,
            inactive: object! {state:"inactive",reason:"waiting for first request"},
            pending: Default::default(),
        }
    }
}
impl State {
    fn stop(&mut self, reason: &str) {
        self.generation = self.generation.wrapping_add(1);
        if let Some(run) = self.run.take() {
            run.cancel.abort();
        }
        self.inactive = object! {state:"inactive",reason:reason};
    }
    fn horizon(&self) -> Option<&'static str> {
        let run = self.run.as_ref()?;
        let limit = if run.idle { 1_800_000 } else { 3_600_000 };
        let end = run.started.saturating_add(limit);
        (run.next > end || millis() >= end).then_some(if run.idle {
            "30-minute idle safety limit reached"
        } else {
            "one-hour safety limit reached"
        })
    }
}
type Shared = Arc<(Mutex<State>, Condvar)>;
#[derive(Default)]
pub(crate) struct CacheWarmer {
    shared: Shared,
}
impl Drop for CacheWarmer {
    fn drop(&mut self) {
        self.cancel("inactive");
    }
}
pub(crate) struct Replay {
    pub connection: Connection,
    pub messages: Value,
    pub tools: Value,
    pub session_id: String,
    pub block_images: bool,
    pub extensions: Option<(Extensions, Arc<Mutex<Value>>)>,
    pub notify: Option<SyncSender<crate::rpc::Input>>,
}
impl Replay {
    fn refresh(&self, cancel: &Cancellation) -> Result<Option<Value>, Error> {
        let mut sink = Events::new(false);
        sink.cancel = cancel.clone();
        let observer = if let Some((extensions, ctx)) = &self.extensions {
            extensions.observe_provider(|| Ok(ctx.lock().unwrap().clone()), cancel, false)?
        } else {
            None
        };
        let options = provider::RequestOptions {
            message_start: None,
            observer: observer.as_ref(),
            output_limit: 1,
            block_images: self.block_images,
            cache_retention: None,
            cache_session: Some(&self.session_id),
            sdk_hooks: None,
            request_metadata: None,
        };
        let mut stream = crate::stream::Stream::default();
        let (_, reason) = provider::complete_warm(
            &self.connection,
            &self.messages,
            &self.tools,
            &options,
            &mut stream,
            &mut sink,
        )?;
        if !matches!(
            reason.as_str(),
            "stop" | "end" | "length" | "tool_calls" | "function_call"
        ) {
            return Ok(None);
        }
        let mut result = object! {provider:self.connection.provider.as_str(),model:self.connection.model.as_str(),usage:crate::session_message::normalized_usage(&Value::Null,&self.connection.descriptor)};
        stream.finish_message(&mut result, &self.connection.descriptor);
        if matches!(result["stopReason"].as_str(), Some("aborted" | "error")) {
            return Ok(None);
        }
        Ok(Some(
            object! {"type":"usage",kind:"cache_warm",provider:result["provider"].clone(),model:result["responseModel"].as_str().or(result["model"].as_str()),usage:result["usage"].clone()},
        ))
    }
    fn action(&self, choice: &Value, idle: bool, cancel: &Cancellation) -> String {
        let mut action = choice["action"].as_str().unwrap_or("stop").to_owned();
        if let Some((extensions, ctx)) = &self.extensions
            && extensions.listens("cache_warming_decision")
        {
            let event = object! {"type":"cache_warming_decision",warmCost:choice["warmCost"].clone(),missCost:choice["missCost"].clone(),continuationProbability:choice["continuationProbability"].clone(),action:action.as_str()};
            let mut ctx = ctx.lock().unwrap().clone();
            ctx["busy"] = (!idle).into();
            if let Ok(res) = extensions
                .commands
                .lifecycle(&event, ctx, cancel, |update| {
                    if let Some(tx) = &self.notify {
                        tx.send(crate::rpc::Input::Event(update))
                            .map_err(|_| "RPC output closed")?;
                    }
                    Ok(())
                })
                && let Some(next @ ("warm" | "stop")) = res["action"].as_str()
            {
                action = next.into();
            }
        }
        action
    }
}
impl CacheWarmer {
    pub fn cancel(&self, reason: &str) {
        let (lock, wake) = &*self.shared;
        let mut s = lock.lock().unwrap();
        s.stop(reason);
        wake.notify_all();
    }
    pub fn reconcile(&self, mode: &str, settled: bool) {
        let (lock, wake) = &*self.shared;
        let mut s = lock.lock().unwrap();
        if mode == "off" {
            s.stop("cache warming disabled");
        } else if let Some(run) = s.run.as_mut() {
            run.idle |= settled;
            if mode == "streaming" && run.idle {
                s.stop("agent run settled");
            } else if let Some(reason) = s.horizon() {
                s.stop(reason);
            }
        }
        wake.notify_all();
    }
    pub fn tokens(&self, n: u64) {
        if let Some(run) = self.shared.0.lock().unwrap().run.as_mut() {
            run.tokens = n;
        }
    }
    pub fn update_context(&self, build: impl FnOnce() -> Result<Value, Error>) {
        let ctx = self
            .shared
            .0
            .lock()
            .unwrap()
            .run
            .as_ref()
            .and_then(|run| run.extension_context.clone());
        if let Some(ctx) = ctx
            && let Ok(value) = build()
        {
            *ctx.lock().unwrap() = value;
        }
    }
    pub fn start(
        &self,
        mode: &str,
        conn: &Connection,
        tokens: u64,
        prepare: impl FnOnce() -> Result<Replay, Error>,
    ) {
        if mode == "off" {
            self.cancel("cache warming disabled");
            return;
        }
        // FreePi publishes cache lifetimes for idle compaction only; replaying a request there
        // would be an extra inference call, so an extension cannot turn it on either.
        if crate::freepi::is_freepi_provider(&conn.provider) {
            self.cancel("not used with FreePi models");
            return;
        }
        if conn.thinking != "off"
            && conn.descriptor["api"] == "anthropic-messages"
            && conn.descriptor["compat"]["forceAdaptiveThinking"] != true
        {
            self.cancel("request cannot be replayed safely");
            return;
        }
        let ttl = lifetime(&conn.descriptor);
        let Some(wait) = delay(ttl) else {
            self.cancel("cache lifetime unavailable");
            return;
        };
        self.cancel("inactive");
        let Ok(replay) = prepare() else {
            self.cancel("cache warming unavailable");
            return;
        };
        let cancel = Cancellation::default();
        let now = millis();
        let next = now.saturating_add(wait);
        let mut s = self.shared.0.lock().unwrap();
        s.run = Some(Run {
            started: now,
            next,
            deadline: next.saturating_add((ttl - wait) / 2),
            idle: false,
            refreshing: false,
            overridden: false,
            cancel: cancel.clone(),
            model: conn.descriptor.clone(),
            tokens,
            extension_context: replay.extensions.as_ref().map(|(_, ctx)| ctx.clone()),
        });
        if let Some(reason) = s.horizon() {
            s.stop(reason);
            return;
        }
        let generation = s.generation;
        drop(s);
        let shared = self.shared.clone();
        let spawn = std::thread::Builder::new()
            .name("pi-cache-warm".into())
            .spawn(move || worker(shared, generation, replay, cancel, ttl, wait));
        if spawn.is_err() {
            self.cancel("cache warming unavailable");
        }
    }
    pub fn take(&self) -> VecDeque<(String, Value)> {
        std::mem::take(&mut self.shared.0.lock().unwrap().pending)
    }
    pub fn monitor(&self) -> impl Fn() -> (bool, bool) + use<> {
        let state = self.shared.clone();
        move || {
            let s = state.0.lock().unwrap();
            (s.run.is_some(), !s.pending.is_empty())
        }
    }
    pub fn status(&self, mode: &str) -> Value {
        let s = self.shared.0.lock().unwrap();
        if mode == "off" {
            return object! {state:"inactive",reason:"cache warming disabled"};
        }
        let Some(run) = &s.run else {
            return s.inactive.clone();
        };
        let d = decision(&run.model, run.tokens, run.idle);
        if d["economicsAvailable"] == false && !run.refreshing {
            return object! {state:"inactive",reason:"cache economics unavailable"};
        }
        object! {state:if run.refreshing{"refreshing"}else{"scheduled"},nextWarmAt:run.next,decision:d,extensionOverride:run.overridden}
    }
}
fn worker(
    shared: Shared,
    generation: u64,
    replay: Replay,
    cancel: Cancellation,
    ttl: u64,
    wait: u64,
) {
    let (lock, wake) = &*shared;
    loop {
        let mut s = lock.lock().unwrap();
        while s.generation == generation {
            let Some(run) = &s.run else { return };
            let remaining = run.next.saturating_sub(millis());
            if remaining == 0 {
                break;
            }
            s = wake
                .wait_timeout(s, Duration::from_millis(remaining))
                .unwrap()
                .0;
        }
        if s.generation != generation {
            return;
        }
        let run = s.run.as_mut().unwrap();
        if millis() > run.deadline {
            s.stop("cache refresh deadline missed");
            return;
        }
        run.refreshing = true;
        let idle = run.idle;
        let d = decision(&run.model, run.tokens, idle);
        drop(s);
        let action = replay.action(&d, idle, &cancel);
        let mut s = lock.lock().unwrap();
        if s.generation != generation {
            return;
        }
        if millis() > s.run.as_ref().unwrap().deadline {
            s.stop("cache refresh deadline missed");
            return;
        }
        let override_action = d["action"] != action.as_str();
        if action == "stop" {
            s.stop(if override_action {
                "stopped by extension"
            } else if d["economicsAvailable"] == true {
                "expected savings below threshold"
            } else {
                "cache economics unavailable"
            });
            s.inactive["extensionOverride"] = override_action.into();
            s.inactive["decision"] = d;
            return;
        }
        s.run.as_mut().unwrap().overridden = override_action;
        drop(s);
        let result = replay.refresh(&cancel);
        let mut s = lock.lock().unwrap();
        if s.generation != generation {
            return;
        }
        let mut notify = false;
        if let Ok(Some(mut entry)) = result {
            if override_action {
                entry["note"] = "extension override".into();
            }
            s.pending.push_back((replay.session_id.clone(), entry));
            notify = true;
        }
        let run = s.run.as_mut().unwrap();
        run.next = millis().saturating_add(wait);
        run.deadline = run.next.saturating_add((ttl - wait) / 2);
        run.refreshing = false;
        run.overridden = false;
        let stop = s.horizon();
        if let Some(reason) = stop {
            s.stop(reason);
        }
        drop(s);
        if notify && let Some(tx) = &replay.notify {
            let _ = tx.send(crate::rpc::Input::CacheWarmed);
        }
        if stop.is_some() {
            return;
        }
    }
}
pub(crate) fn describe(status: &Value) -> String {
    let d = &status["decision"];
    let reason = status["reason"].as_str().unwrap_or("unknown reason");
    if !d.is_object()
        || status["state"] == "inactive"
            && d["economicsAvailable"] != true
            && status["extensionOverride"] != true
    {
        return format!("Inactive ({reason})");
    }
    let economics = if d["economicsAvailable"] != true {
        "cache economics unavailable".to_owned()
    } else {
        let probability = d["continuationProbability"].as_f64().unwrap_or(0.) * 100.;
        let savings = d["expectedSavings"].as_f64().unwrap_or(0.);
        format!(
            "{probability:.0}% continuation probability{}, expected savings {}\u{24}{:.3} {} $0.050",
            if d["phase"] == "streaming" {
                " while agent is running"
            } else {
                ""
            },
            if savings < 0. { "-" } else { "" },
            savings.abs(),
            if d["action"] == "warm" { ">=" } else { "<" }
        )
    };
    let details = if status["extensionOverride"] == true {
        format!("extension override, {economics}")
    } else {
        format!("{economics} -> {}", d["action"])
    };
    let label = match status["state"].as_str() {
        Some("refreshing") => "Warming cache".into(),
        Some("inactive") => "Stopped".into(),
        _ => {
            let n = status["nextWarmAt"]
                .as_u64()
                .unwrap_or(0)
                .saturating_sub(millis())
                .div_ceil(1000);
            if n == 0 {
                "Decision now".into()
            } else {
                let units = [(n / 3600, "h"), (n / 60 % 60, "m"), (n % 60, "s")]
                    .into_iter()
                    .filter(|(v, _)| *v > 0)
                    .map(|(v, u)| format!("{v}{u}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                format!("Decision in {units}")
            }
        }
    };
    format!("{label} ({details})")
}

pub(crate) fn entry_text(entry: &Value) -> Option<String> {
    if entry["type"] != "usage" || entry["kind"] != "cache_warm" {
        return None;
    }
    let note = entry["note"]
        .as_str()
        .map(|s| format!(" ({})", crate::interactive::printable(s)))
        .unwrap_or_default();
    let total = entry["usage"]["cost"]["total"].as_f64().unwrap_or(0.);
    if total > 0. && total < 0.001 {
        return Some(format!("Cache warmed{note}: {}", crate::usage::money(total)));
    }
    let mut cost = format!("{total:.6}");
    while cost.ends_with('0')
        && cost
            .split_once('.')
            .is_some_and(|(_, digits)| digits.len() > 3)
    {
        cost.pop();
    }
    Some(format!("Cache warmed{note}: ${cost}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_lifetime_respects_the_requested_tier_and_model_support() {
        let mut descriptor = object! {promptCache:{short:300,long:3600},compat:{}};
        assert_eq!(lifetime_for(&descriptor, true), 3_600_000);
        assert_eq!(lifetime_for(&descriptor, false), 300_000);
        descriptor["compat"]["supportsLongCacheRetention"] = false.into();
        assert_eq!(lifetime_for(&descriptor, true), 300_000);
        assert_eq!(lifetime_for(&Value::Null, false), 0);
    }

    #[test]
    fn refresh_delay_and_decisions_match_the_source_thresholds() {
        assert_eq!(delay(10000), None);
        assert_eq!(delay(10001), Some(1));
        assert_eq!(delay(30_000), Some(20_000));
        assert_eq!(delay(300_000), Some(270_000));
        let model = object! {cost:{input:20,cacheRead:1,output:8,cacheWrite:0}};
        let stream = decision(&model, 5000, false);
        let idle = decision(&model, 5000, true);
        assert_eq!(stream["action"], "warm");
        assert_eq!(idle["action"], "stop");
        assert!((stream["missCost"].as_f64().unwrap() - 0.095).abs() < 1e-12);
        assert_eq!(decision(&model, 0, false)["economicsAvailable"], false);
        assert_eq!(
            prompt_tokens(&object! {input:10,output:12,cacheRead:7,cacheWrite:3}),
            20
        );
    }

    #[test]
    fn safety_windows_are_anchored_to_the_real_request() {
        let now = millis();
        let mut state = State {
            run: Some(Run {
                started: now,
                next: now + 1_800_001,
                deadline: now + 1_805_001,
                idle: false,
                refreshing: false,
                overridden: false,
                cancel: Default::default(),
                model: Value::Null,
                tokens: 0,
                extension_context: None,
            }),
            ..State::default()
        };
        assert_eq!(state.horizon(), None);
        state.run.as_mut().unwrap().idle = true;
        assert_eq!(state.horizon(), Some("30-minute idle safety limit reached"));
        let run = state.run.as_mut().unwrap();
        run.idle = false;
        run.next = now + 3_600_001;
        assert_eq!(state.horizon(), Some("one-hour safety limit reached"));
    }

    #[test]
    fn renders_cache_warming_usage_and_override() {
        let mut entry = object! {"type":"usage",kind:"cache_warm",usage:{cost:{total:0.002300}}};
        assert_eq!(entry_text(&entry).as_deref(), Some("Cache warmed: $0.0023"));
        entry["note"] = "extension override".into();
        entry["usage"]["cost"]["total"] = 0.into();
        assert_eq!(
            entry_text(&entry).as_deref(),
            Some("Cache warmed (extension override): $0.000")
        );
    }
}
