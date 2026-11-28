//! Counters behind the public Codex WebSocket debug accessors.
//!
//! Upstream keeps one plain object per `sessionId` and exposes it through
//! `getOpenAICodexWebSocketDebugStats` in
//! `packages/ai/src/api/openai-codex-responses.ts`. The Rust transport owns the
//! same lifecycle decisions, so it owns the counters too; the extension host
//! keeps the last published snapshot so the accessors stay synchronous.
use json::{JsonValue as Value, object};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};

#[derive(Clone, Default)]
pub(crate) struct Session {
    requests: u64,
    connections_created: u64,
    connections_reused: u64,
    cached_context_requests: u64,
    store_true_requests: u64,
    full_context_requests: u64,
    delta_requests: u64,
    last_input_items: u64,
    last_delta_input_items: Option<u64>,
    last_previous_response_id: Option<String>,
    websocket_failures: u64,
    sse_fallbacks: u64,
    websocket_fallback_active: Option<bool>,
    last_websocket_error: Option<String>,
}

impl Session {
    fn snapshot(&self) -> Value {
        let mut stats = object! {
            requests:self.requests,
            connectionsCreated:self.connections_created,
            connectionsReused:self.connections_reused,
            cachedContextRequests:self.cached_context_requests,
            storeTrueRequests:self.store_true_requests,
            fullContextRequests:self.full_context_requests,
            deltaRequests:self.delta_requests,
            lastInputItems:self.last_input_items,
            websocketFailures:self.websocket_failures,
            sseFallbacks:self.sse_fallbacks,
        };
        // Upstream assigns `undefined` to the delta fields after a full-context
        // request, so a serialized snapshot omits them again.
        if let Some(items) = self.last_delta_input_items {
            stats["lastDeltaInputItems"] = items.into();
        }
        if let Some(id) = &self.last_previous_response_id {
            stats["lastPreviousResponseId"] = id.as_str().into();
        }
        if let Some(active) = self.websocket_fallback_active {
            stats["websocketFallbackActive"] = active.into();
        }
        if let Some(error) = &self.last_websocket_error {
            stats["lastWebSocketError"] = error.as_str().into();
        }
        stats
    }
}

fn registry() -> &'static Mutex<HashMap<String, Session>> {
    static STATS: OnceLock<Mutex<HashMap<String, Session>>> = OnceLock::new();
    STATS.get_or_init(Mutex::default)
}

fn with_session(session: &str, update: impl FnOnce(&mut Session)) -> Value {
    let mut stats = registry().lock().unwrap();
    let entry = stats.entry(session.to_owned()).or_default();
    update(entry);
    entry.snapshot()
}

/// Record one WebSocket request after its frame has been prepared, mirroring
/// the stats block in upstream `processWebSocketStream`.
pub(crate) fn record_request(
    session: &str,
    reused: bool,
    cached_context: bool,
    frame: &Value,
) -> Value {
    let previous = frame["previous_response_id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    let input = frame["input"].members().count() as u64;
    with_session(session, |stats| {
        stats.requests += 1;
        if reused {
            stats.connections_reused += 1;
        } else {
            stats.connections_created += 1;
        }
        if cached_context {
            stats.cached_context_requests += 1;
        }
        if frame["store"] == true {
            stats.store_true_requests += 1;
        }
        stats.last_input_items = input;
        if let Some(id) = previous {
            stats.delta_requests += 1;
            stats.last_delta_input_items = Some(input);
            stats.last_previous_response_id = Some(id);
        } else {
            stats.full_context_requests += 1;
            stats.last_delta_input_items = None;
            stats.last_previous_response_id = None;
        }
    })
}

/// A WebSocket transport failure permanently switches the session to SSE and
/// records the message the debug accessor reports.
pub(crate) fn record_failure(session: &str, error: &str) -> Value {
    with_session(session, |stats| {
        stats.websocket_failures += 1;
        stats.last_websocket_error = Some(error.to_owned());
        stats.websocket_fallback_active = Some(true);
    })
}

/// Count one attempt that was routed to SSE because the session previously
/// failed. Upstream also calls this for every suppressed WebSocket attempt.
pub(crate) fn record_sse_fallback(session: &str) -> Value {
    with_session(session, |stats| {
        stats.sse_fallbacks += 1;
        stats.websocket_fallback_active = Some(true);
    })
}

pub(crate) fn snapshot(session: &str) -> Option<Value> {
    registry()
        .lock()
        .unwrap()
        .get(session)
        .map(Session::snapshot)
}

pub(crate) fn reset(session: Option<&str>) {
    let mut stats = registry().lock().unwrap();
    if let Some(session) = session {
        stats.remove(session);
    } else {
        stats.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(Mutex::default).lock().unwrap()
    }

    fn frame(body: &str) -> Value {
        json::parse(body).unwrap()
    }

    #[test]
    fn records_the_upstream_request_lifecycle_including_delta_clearing() {
        let _guard = test_lock();
        let session = "stats-lifecycle";
        reset(Some(session));

        let cold = record_request(
            session,
            false,
            false,
            &frame(r#"{"input":[{"role":"user"}],"store":true}"#),
        );
        assert_eq!(cold["requests"], 1);
        assert_eq!(cold["connectionsCreated"], 1);
        assert_eq!(cold["connectionsReused"], 0);
        assert_eq!(cold["cachedContextRequests"], 0);
        assert_eq!(cold["storeTrueRequests"], 1);
        assert_eq!(cold["fullContextRequests"], 1);
        assert_eq!(cold["deltaRequests"], 0);
        assert_eq!(cold["lastInputItems"], 1);
        assert!(!cold.has_key("lastDeltaInputItems"));
        assert!(!cold.has_key("lastPreviousResponseId"));

        let delta = record_request(
            session,
            true,
            true,
            &frame(r#"{"input":[1,2],"previous_response_id":"resp_1","store":true}"#),
        );
        assert_eq!(delta["requests"], 2);
        assert_eq!(delta["connectionsCreated"], 1);
        assert_eq!(delta["connectionsReused"], 1);
        assert_eq!(delta["cachedContextRequests"], 1);
        assert_eq!(delta["storeTrueRequests"], 2);
        assert_eq!(delta["fullContextRequests"], 1);
        assert_eq!(delta["deltaRequests"], 1);
        assert_eq!(delta["lastDeltaInputItems"], 2);
        assert_eq!(delta["lastPreviousResponseId"], "resp_1");

        let full = record_request(session, true, true, &frame(r#"{"input":[1]}"#));
        assert_eq!(full["requests"], 3);
        assert_eq!(full["fullContextRequests"], 2);
        assert_eq!(full["deltaRequests"], 1);
        assert_eq!(full["lastInputItems"], 1);
        assert!(!full.has_key("lastDeltaInputItems"));
        assert!(!full.has_key("lastPreviousResponseId"));

        reset(Some(session));
        assert!(snapshot(session).is_none());
    }

    #[test]
    fn records_failures_and_suppressed_sse_fallbacks() {
        let _guard = test_lock();
        let session = "stats-failure";
        reset(Some(session));

        record_request(session, false, false, &frame(r#"{"input":[]}"#));
        record_failure(session, "WebSocket connect timeout after 100ms");
        let failed = record_sse_fallback(session);
        assert_eq!(failed["requests"], 1);
        assert_eq!(failed["websocketFailures"], 1);
        assert_eq!(failed["sseFallbacks"], 1);
        assert_eq!(failed["websocketFallbackActive"], true);
        assert_eq!(
            failed["lastWebSocketError"],
            "WebSocket connect timeout after 100ms"
        );

        record_sse_fallback(session);
        assert_eq!(snapshot(session).unwrap()["sseFallbacks"], 2);
        reset(Some(session));
    }

    #[test]
    fn scopes_counters_per_session_and_resets_all_sessions() {
        let _guard = test_lock();
        reset(None);

        record_request("stats-session-a", false, false, &frame(r#"{"input":[]}"#));
        record_request("stats-session-b", false, false, &frame(r#"{"input":[]}"#));
        record_request("stats-session-b", true, true, &frame(r#"{"input":[]}"#));
        assert_eq!(snapshot("stats-session-a").unwrap()["requests"], 1);
        assert_eq!(snapshot("stats-session-b").unwrap()["requests"], 2);
        assert_eq!(snapshot("stats-session-b").unwrap()["connectionsReused"], 1);

        reset(None);
        assert!(snapshot("stats-session-a").is_none());
        assert!(snapshot("stats-session-b").is_none());
    }
}
