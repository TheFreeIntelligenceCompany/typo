//! Native Fusion virtual-model routing and safety rules for FreePi.

use json::{JsonValue as Value, object};

pub(crate) const ID: &str = "fusion";
pub(crate) const PICKER_ID: &str = "🧨 fusion";
pub(crate) const PLAN_TOOL: &str = "fusion_plan";
pub(crate) const PLANNER_ID: &str = "deepseek-v4-pro";
pub(crate) const EXECUTOR_ID: &str = "deepseek-v4-flash";
pub(crate) const FALLBACK_PLANNER_ID: &str = "deepseek-v4-flash";
pub(crate) const PREMIUM_REFUSAL: &str = "This model needs premium credits. Get premium credits with /buy-credits, or switch to Particle-1, DeepSeek V4.1 Flash, GLM 5.3 Flash or Hy4 Flash with /model.";

pub(crate) const GUIDELINE: &str = "Fusion: if the task needs file changes, first gather context with read-only tools (read, ls, find, grep) and make no edits. Then call fusion_plan with what you found and what the task needs before any edit or write. When the latest message is a fusion_plan result, you are the Fusion planner: write the step-by-step plan with todo and make no edits or commands. Once the plan exists in todo, your turn is over; the executor carries out the unfinished items and finishes the task. Plain questions can be answered directly without fusion_plan.";
pub(crate) const PLAN_RESULT: &str = "You are now the Fusion planning model. Write a concrete step-by-step plan and record it with the todo tool, one item per step. Do not edit files or run commands. Another model will carry out the plan.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Explore,
    Plan,
    Build,
}

impl Phase {
    fn parse(value: &Value) -> Self {
        match value.as_str() {
            Some("plan") => Self::Plan,
            Some("build") => Self::Build,
            _ => Self::Explore,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Explore => "explore",
            Self::Plan => "plan",
            Self::Build => "build",
        }
    }
}

/// A catalog entry for Fusion. Caller inserts it into FreePi's virtual-model registry.
pub(crate) fn virtual_model(default_model_id: &str) -> Value {
    object! {
        id:ID,
        provider:crate::freepi::PROVIDER_ID,
        name:"🧨 Fusion",
        api:"pi-virtual",
        input:["text"],
        reasoning:true,
        baseUrl:"",
        contextWindow:crate::freepi::catalog::CONTEXT_WINDOW,
        maxTokens:32_768,
        defaultModel:default_model_id
    }
}

/// Tool definition for model-only plan handoff.
pub(crate) fn definition() -> Value {
    object! {
        type:"function",
        function:{
            name:PLAN_TOOL,
            description:"Hand off to the Fusion planning model after read-only exploration. Provide a concise summary of findings and the task.",
            parameters:{
                type:"object",
                properties:{summary:{type:"string",description:"What you found and what the task needs"}},
                required:["summary"]
            }
        }
    }
}

pub(crate) fn result() -> Value {
    object! {content:[{type:"text",text:PLAN_RESULT}],details:{}}
}

/// Gate edits until a successful handoff in the latest user turn; planner may only use todo.
pub(crate) fn gate(tool_name: &str, messages: &[Value], planner_id: &str) -> Option<&'static str> {
    let latest_user = messages.iter().rposition(|m| m["role"] == "user")?;
    let turn = &messages[latest_user + 1..];
    let planner = turn.iter().rev().find(|m| m["role"] == "assistant");
    if planner.is_some_and(|m| m["model"].as_str() == Some(planner_id)) {
        if tool_name != "todo" {
            return Some(
                "Fusion planner: record the plan with todo only; the executor makes the changes.",
            );
        }
        return None;
    }
    if matches!(tool_name, "edit" | "write")
        && !turn.iter().any(|m| {
            m["role"] == "toolResult" && m["toolName"] == PLAN_TOOL && m["isError"] != true
        })
    {
        return Some(
            "Fusion requires read-only exploration and a successful fusion_plan handoff before edits.",
        );
    }
    None
}

/// Plan-tool declaration guard. Model-only exposure and active-tool filtering remain caller duties.
pub(crate) fn is_plan_tool(name: &str) -> bool {
    name == PLAN_TOOL
}

pub(crate) fn is_model(provider: &str, id: &str) -> bool {
    provider == crate::freepi::PROVIDER_ID && matches!(id, ID | PICKER_ID)
}

pub(crate) fn selected_phase(session: &crate::session::Session) -> Option<&str> {
    session
        .branch_entries()
        .take_while(|e| e["message"]["role"] != "user")
        .find(|entry| {
            entry["customType"] == "pi.virtual-model-state"
                && entry["data"]["provider"] == crate::freepi::PROVIDER_ID
                && entry["data"]["modelId"]
                    .as_str()
                    .is_some_and(|id| matches!(id, ID | PICKER_ID))
        })
        .and_then(|entry| entry["data"]["state"]["phase"].as_str())
}

pub(crate) fn resolve(
    request: &Value,
    providers: &crate::catalog::ProviderRegistrations,
) -> Result<Value, crate::Error> {
    let rows = crate::catalog::available(providers)?;
    let ids = rows
        .iter()
        .filter(|row| row["provider"] == super::PROVIDER_ID && row["api"] != "pi-virtual")
        .filter_map(|row| row["id"].as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    let fallback = request["model"]["defaultModel"]
        .as_str()
        .filter(|id| ids.iter().any(|item| item == id))
        .or_else(|| ids.first().map(String::as_str))
        .ok_or("No physical FreePi model is available for Fusion.")?;
    let catalog = super::state()
        .lock()
        .ok()
        .and_then(|s| s.latest_client_version.clone());
    let planner = catalog.as_ref().and_then(|c| c.fusion_planner.as_deref());
    let executor = catalog.as_ref().and_then(|c| c.fusion_executor.as_deref());
    let route = route(request, &ids, planner, executor, fallback);
    if route["fusionPremiumRefused"] == true {
        return Err(PREMIUM_REFUSAL.into());
    }
    if route["model"]["provider"] != super::PROVIDER_ID
        || !ids.iter().any(|id| route["model"]["id"] == id.as_str())
    {
        return Err("Fusion could not resolve an available FreePi model.".into());
    }
    Ok(route)
}

/// Select one physical FreePi model and return route state for transcript persistence.
pub(crate) fn route(
    request: &Value,
    catalog_ids: &[String],
    server_planner: Option<&str>,
    server_executor: Option<&str>,
    default_model_id: &str,
) -> Value {
    route_with_premium(
        request,
        catalog_ids,
        server_planner,
        server_executor,
        default_model_id,
        premium_available(),
    )
}

fn route_with_premium(
    request: &Value,
    catalog_ids: &[String],
    server_planner: Option<&str>,
    server_executor: Option<&str>,
    default_model_id: &str,
    premium: Option<bool>,
) -> Value {
    if premium == Some(false) {
        return object! {
            model:{provider:crate::freepi::PROVIDER_ID,id:default_model_id},
            thinkingLevel:request["thinkingLevel"].clone(),
            state:{phase:"explore"},
            fusionPremiumRefused:true
        };
    }
    let contains = |id: &str| catalog_ids.iter().any(|item| item == id);
    let server_pair = server_planner
        .zip(server_executor)
        .filter(|(p, e)| contains(p) && contains(e));
    let planner = server_pair.map(|(p, _)| p).unwrap_or_else(|| {
        if contains(PLANNER_ID) {
            PLANNER_ID
        } else {
            FALLBACK_PLANNER_ID
        }
    });
    let executor = server_pair.map(|(_, e)| e).unwrap_or(EXECUTOR_ID);
    let phase = Phase::parse(&request["state"]["phase"]);
    let messages = request["messages"].members().collect::<Vec<_>>();
    let reason = request["reason"].as_str().unwrap_or("continuation");
    let restart = reason == "user" || (reason == "retry" && has_new_user_input(request));
    let mut next = phase;
    let selected = if reason == "direct" {
        let target = if contains(executor) {
            executor
        } else {
            default_model_id
        };
        return object! {model:{provider:crate::freepi::PROVIDER_ID,id:target},thinkingLevel:request["thinkingLevel"].clone()};
    } else if reason == "retry" && !restart {
        let failed = &request["failed"]["model"];
        if request["failed"].is_null() || failed["id"].as_str() == Some(planner) {
            next = Phase::Build;
            executor
        } else {
            return object! {model:failed.clone(),thinkingLevel:request["failed"]["thinkingLevel"].clone(),state:{phase:next.as_str()}};
        }
    } else if restart {
        next = Phase::Explore;
        executor
    } else if phase != Phase::Explore {
        next = Phase::Build;
        executor
    } else if edited_this_turn(&messages) {
        next = Phase::Build;
        executor
    } else if handoff_this_turn(&messages) {
        next = Phase::Plan;
        planner
    } else {
        next = Phase::Explore;
        executor
    };
    let provider = request["model"]["provider"]
        .as_str()
        .unwrap_or(crate::freepi::PROVIDER_ID);
    let model = if selected == planner || selected == executor {
        if !contains(selected) {
            default_model_id
        } else {
            selected
        }
    } else {
        selected
    };
    object! {
        model:{provider:provider,id:model},
        thinkingLevel:request["thinkingLevel"].clone(),
        state:{phase:next.as_str()}
    }
}

/// Known premium balance blocks Fusion before dispatch. Missing or unreadable `/me`
/// data leaves the server as the final authority.
pub(crate) fn premium_available() -> Option<bool> {
    let state = crate::freepi::state().lock().ok()?;
    let me = state.latest_me.as_ref()?;
    if me.owner_unlimited {
        return Some(true);
    }
    Some(me.premium_credits? > 0)
}

fn handoff_this_turn(messages: &[&Value]) -> bool {
    messages
        .iter()
        .rev()
        .take_while(|m| m["role"] != "user")
        .any(|m| m["role"] == "toolResult" && m["toolName"] == PLAN_TOOL && m["isError"] != true)
}

fn edited_this_turn(messages: &[&Value]) -> bool {
    messages
        .iter()
        .rev()
        .take_while(|m| m["role"] != "user")
        .any(|m| {
            (matches!(m["toolName"].as_str(), Some("edit" | "write"))
                && m["role"] == "toolResult"
                && m["isError"] != true)
                || (m["toolName"] == "codemode"
                    && m["details"]["calls"].members().any(|call| {
                        matches!(call["name"].as_str(), Some("edit" | "write"))
                            && call["status"] == "ok"
                    }))
        })
}

fn has_new_user_input(request: &Value) -> bool {
    let failed_at = request["failed"]["message"]["timestamp"]
        .as_u64()
        .unwrap_or(0);
    request["messages"]
        .members()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .find(|m| m["role"] == "user")
        .and_then(|m| m["timestamp"].as_u64())
        .is_some_and(|stamp| stamp > failed_at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Vec<String> {
        [
            PLANNER_ID,
            EXECUTOR_ID,
            "default",
            "custom-plan",
            "custom-exec",
        ]
        .map(str::to_owned)
        .to_vec()
    }

    fn request(reason: &str, state: &str, messages: Value) -> Value {
        object! {
            model:{provider:crate::freepi::PROVIDER_ID,id:ID},
            thinkingLevel:"medium",reason:reason,state:{phase:state},messages:messages
        }
    }

    #[test]
    fn route_explores_then_plans_once_then_builds() {
        let cat = catalog();
        let user = object! {role:"user",timestamp:1};
        let read = object! {role:"toolResult",toolName:"read",isError:false};
        let plan = object! {role:"toolResult",toolName:PLAN_TOOL,isError:false};
        let first = route_with_premium(
            &request("user", "build", json::array![user.clone()]),
            &cat,
            None,
            None,
            "default",
            Some(true),
        );
        assert_eq!(first["model"]["id"], EXECUTOR_ID);
        assert_eq!(first["state"]["phase"], "explore");
        let next = route_with_premium(
            &request(
                "continuation",
                "explore",
                json::array![user.clone(), read, plan.clone()],
            ),
            &cat,
            None,
            None,
            "default",
            Some(true),
        );
        assert_eq!(next["model"]["id"], PLANNER_ID);
        assert_eq!(next["state"]["phase"], "plan");
        let build = route_with_premium(
            &request("continuation", "plan", json::array![user, plan]),
            &cat,
            None,
            None,
            "default",
            Some(true),
        );
        assert_eq!(build["model"]["id"], EXECUTOR_ID);
        assert_eq!(build["state"]["phase"], "build");
    }

    #[test]
    fn server_ids_require_valid_pair_and_advertised_models() {
        let cat = catalog();
        let req = request("user", "explore", json::array![{role:"user",timestamp:1}]);
        let custom = route_with_premium(
            &req,
            &cat,
            Some("custom-plan"),
            Some("custom-exec"),
            "default",
            Some(true),
        );
        assert_eq!(custom["model"]["id"], "custom-exec");
        let fallback = route_with_premium(
            &req,
            &cat,
            Some("missing-plan"),
            Some(EXECUTOR_ID),
            "default",
            Some(true),
        );
        assert_eq!(fallback["model"]["id"], EXECUTOR_ID);
    }

    #[test]
    fn zero_known_premium_balance_routes_to_default_without_fusion_call() {
        let cat = catalog();
        let req = request("user", "explore", json::array![{role:"user",timestamp:1}]);
        let routed = route_with_premium(&req, &cat, None, None, "default", Some(false));
        assert_eq!(routed["model"]["id"], "default");
        assert_eq!(routed["fusionPremiumRefused"], true);
    }

    #[test]
    fn gate_requires_successful_handoff_and_limits_planner() {
        let user = object! {role:"user"};
        let failed = object! {role:"toolResult",toolName:PLAN_TOOL,isError:true};
        let ok = object! {role:"toolResult",toolName:PLAN_TOOL,isError:false};
        let planner = object! {role:"assistant",model:PLANNER_ID};
        assert!(gate("edit", &[user.clone(), failed], PLANNER_ID).is_some());
        assert!(
            gate(
                "write",
                &[user.clone(), ok.clone(), planner.clone()],
                PLANNER_ID
            )
            .is_some()
        );
        assert!(gate("todo", &[user.clone(), ok.clone(), planner], PLANNER_ID).is_none());
        assert!(gate("edit", &[user.clone(), ok], PLANNER_ID).is_none());
        assert!(
            gate(
                "edit",
                &[user, object! {role:"toolResult",toolName:"edit"}],
                PLANNER_ID
            )
            .is_some()
        );
    }

    #[test]
    fn tool_contract_and_virtual_entry_are_stable() {
        assert_eq!(definition()["function"]["name"], PLAN_TOOL);
        assert_eq!(result()["content"][0]["text"], PLAN_RESULT);
        assert_eq!(virtual_model("default")["api"], "pi-virtual");
        assert!(is_model(crate::freepi::PROVIDER_ID, PICKER_ID));
        assert!(GUIDELINE.contains(PLAN_TOOL));
    }
}
