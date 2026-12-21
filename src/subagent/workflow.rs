//! Request validation for FreePi subagent execution modes.

use crate::Error;
use crate::freepi::choice::MAX_PLAN_TASKS;
use json::{JsonValue as Value, array, object};

pub(super) const TEXT_LIMIT: usize = 16 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Request {
    Single,
    Parallel(Vec<Task>),
    Chain(Vec<Task>),
    Workflow(String),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Task {
    pub agent: String,
    pub task: String,
}

const ROLES: [&str; 4] = ["scout", "planner", "worker", "reviewer"];

fn invalid(message: &'static str) -> Error {
    std::io::Error::other(message).into()
}

fn bounded_text(value: &Value, field: &'static str) -> Result<String, Error> {
    let Some(text) = value.as_str() else {
        return Err(invalid(field));
    };
    if text.len() > TEXT_LIMIT {
        return Err(invalid(
            "Each group task or workflow goal must fit in 16 KiB.",
        ));
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(invalid(field));
    }
    Ok(trimmed.to_owned())
}

fn parse_tasks(value: &Value) -> Result<Vec<Task>, Error> {
    if !value.is_array() || value.is_empty() || value.len() > MAX_PLAN_TASKS {
        return Err(invalid("Subagent task list must contain 1 to 8 tasks."));
    }

    value
        .members()
        .map(|item| {
            if !item.is_object()
                || item.entries().count() != 2
                || !item.has_key("agent")
                || !item.has_key("task")
            {
                return Err(invalid(
                    "Each subagent task must contain only agent and task.",
                ));
            }
            let Some(agent) = item["agent"].as_str() else {
                return Err(invalid("Subagent task agent must be a string."));
            };
            if !ROLES.contains(&agent) {
                return Err(invalid("Unknown subagent role."));
            }
            Ok(Task {
                agent: agent.to_owned(),
                task: bounded_text(&item["task"], "Subagent task must be nonempty text.")?,
            })
        })
        .collect()
}

/// Validate exactly one FreePi subagent request mode before any work starts.
pub(super) fn parse(args: &Value) -> Result<Request, Error> {
    if !args.is_object() {
        return Err(invalid("Subagent arguments must be an object."));
    }

    let modes = ["tasks", "chain", "workflow"]
        .into_iter()
        .filter(|key| args.has_key(key))
        .collect::<Vec<_>>();

    if !modes.is_empty() {
        if modes.len() != 1 || args.entries().count() != 1 {
            return Err(invalid(
                "Use exactly one subagent mode and no extra properties for grouped requests.",
            ));
        }
        return match modes[0] {
            "tasks" => Ok(Request::Parallel(parse_tasks(&args["tasks"])?)),
            "chain" => Ok(Request::Chain(parse_tasks(&args["chain"])?)),
            "workflow" => {
                let workflow = &args["workflow"];
                if !workflow.is_object()
                    || workflow.entries().count() != 1
                    || !workflow.has_key("goal")
                {
                    return Err(invalid("Workflow must contain only a goal."));
                }
                Ok(Request::Workflow(bounded_text(
                    &workflow["goal"],
                    "Workflow goal must be nonempty text.",
                )?))
            }
            _ => unreachable!("mode key came from the fixed mode list"),
        };
    }

    let Some(task) = args["task"].as_str() else {
        return Err(invalid("Single subagent request needs a task."));
    };
    if task.trim().is_empty() {
        return Err(invalid("Single subagent task must be nonempty."));
    }
    if args.has_key("agent")
        && args["agent"]
            .as_str()
            .is_none_or(|agent| agent.trim().is_empty())
    {
        return Err(invalid("Single subagent agent must be nonempty text."));
    }
    Ok(Request::Single)
}

/// Extend the existing single-subagent function parameters with the FreePi
/// group modes. The caller passes `function.parameters`, not the outer schema.
pub(super) fn extend_schema(parameters: &mut Value) {
    let props = &mut parameters["properties"];
    props["tasks"] = task_list_schema("Parallel mode: independent tasks run concurrently.");
    props["chain"] = task_list_schema(
        "Chain mode: each task receives the previous step's final text as {previous}.",
    );
    props["workflow"] = object! {
        "type": "object",
        "description": "Workflow mode: a planner splits the goal into parallel tasks, then a reviewer checks the result.",
        "properties": {
            "goal": {
                "type": "string",
                "minLength": 1,
                "maxLength": TEXT_LIMIT,
                "description": "The workflow goal.",
            },
        },
        "required": ["goal"],
        "additionalProperties": false,
    };

    let mut required = array![];
    if parameters["required"].is_array() {
        for name in parameters["required"].members() {
            if name.as_str() != Some("task") {
                let _ = required.push(name.clone());
            }
        }
    }
    parameters["required"] = required;
}

fn task_list_schema(description: &str) -> Value {
    object! {
        "type": "array",
        "description": description,
        "minItems": 1,
        "maxItems": MAX_PLAN_TASKS,
        "items": {
            "type": "object",
            "properties": {
                "agent": {
                    "type": "string",
                    "enum": ["scout", "planner", "worker", "reviewer"],
                    "description": "scout | planner | worker | reviewer",
                },
                "task": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": TEXT_LIMIT,
                    "description": "The task for this agent.",
                },
            },
            "required": ["agent", "task"],
            "additionalProperties": false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{Request, extend_schema, parse};
    fn args(raw: &str) -> json::JsonValue {
        json::parse(raw).expect("test arguments are valid JSON")
    }

    #[test]
    fn accepts_legacy_single_request_with_custom_agent() {
        let parsed = parse(&args(
            r#"{"agent":"custom-mode","task":"  inspect this  "}"#,
        ))
        .expect("single request should parse");
        assert!(matches!(parsed, Request::Single));
    }

    #[test]
    fn parses_parallel_and_chain_task_lists() {
        let parallel = parse(&args(
            r#"{"tasks":[{"agent":"scout","task":" map the code "},{"agent":"worker","task":"fix the bug"}]}"#,
        ))
        .expect("parallel request should parse");
        let Request::Parallel(tasks) = parallel else {
            panic!("expected parallel mode");
        };
        assert_eq!(tasks.len(), 2);
        assert_eq!(
            (&*tasks[0].agent, &*tasks[0].task),
            ("scout", "map the code")
        );
        assert_eq!(
            (&*tasks[1].agent, &*tasks[1].task),
            ("worker", "fix the bug")
        );

        let chain = parse(&args(
            r#"{"chain":[{"agent":"planner","task":"plan"},{"agent":"reviewer","task":"review"}]}"#,
        ))
        .expect("chain request should parse");
        let Request::Chain(tasks) = chain else {
            panic!("expected chain mode");
        };
        assert_eq!(tasks.len(), 2);
        assert_eq!((&*tasks[0].agent, &*tasks[0].task), ("planner", "plan"));
        assert_eq!((&*tasks[1].agent, &*tasks[1].task), ("reviewer", "review"));
    }

    #[test]
    fn parses_workflow_goal_and_trims_outer_whitespace() {
        assert!(matches!(
            parse(&args(r#"{"workflow":{"goal":"  ship the fix  "}}"#))
                .expect("workflow request should parse"),
            Request::Workflow(goal) if goal == "ship the fix"
        ));
    }

    #[test]
    fn rejects_mixed_unknown_and_malformed_modes() {
        for raw in [
            r#"{"task":"single","tasks":[{"agent":"worker","task":"parallel"}]}"#,
            r#"{"tasks":[{"agent":"worker","task":"work"}],"background":true}"#,
            r#"{"tasks":null}"#,
            r#"{"chain":[]}"#,
            r#"{"tasks":[{"agent":"unknown","task":"work"}]}"#,
            r#"{"tasks":[{"agent":"worker","task":"work","tools":[] }]}"#,
            r#"{"workflow":{"goal":"work","agent":"planner"}}"#,
            r#"{"workflow":{"goal":"  "}}"#,
            r#"{"task":"  "}"#,
            r#"{"unrecognized":true}"#,
            r#"null"#,
        ] {
            assert!(parse(&args(raw)).is_err(), "accepted invalid request {raw}");
        }
    }

    #[test]
    fn group_count_and_text_limits_are_enforced() {
        let eight = (0..8)
            .map(|_| r#"{"agent":"worker","task":"x"}"#)
            .collect::<Vec<_>>()
            .join(",");
        assert!(parse(&args(&format!("{{\"tasks\":[{eight}]}}"))).is_ok());

        let nine = format!("{eight},{{\"agent\":\"worker\",\"task\":\"x\"}}");
        assert!(parse(&args(&format!("{{\"tasks\":[{nine}]}}"))).is_err());

        let at_limit = "x".repeat(16 * 1024);
        let over_limit = "x".repeat(16 * 1024 + 1);
        assert!(
            parse(&args(&format!(
                "{{\"tasks\":[{{\"agent\":\"worker\",\"task\":\"{at_limit}\"}}]}}"
            )))
            .is_ok()
        );
        assert!(
            parse(&args(&format!(
                "{{\"workflow\":{{\"goal\":\"{over_limit}\"}}}}"
            )))
            .is_err()
        );
    }

    #[test]
    fn schema_keeps_single_properties_and_adds_bounded_group_modes() {
        let mut schema = args(
            r#"{"type":"object","properties":{"task":{"type":"string"},"agent":{"type":"string"},"background":{"type":"boolean"}},"required":["task"]}"#,
        );
        extend_schema(&mut schema);

        assert_eq!(
            schema["properties"]["task"]["type"].as_str(),
            Some("string")
        );
        assert_eq!(
            schema["properties"]["agent"]["type"].as_str(),
            Some("string")
        );
        assert_eq!(
            schema["properties"]["background"]["type"].as_str(),
            Some("boolean")
        );
        assert!(schema["properties"]["tasks"]["minItems"].as_u32() == Some(1));
        assert!(schema["properties"]["tasks"]["maxItems"].as_u32() == Some(8));
        assert_eq!(
            schema["properties"]["tasks"]["items"]["properties"]["agent"]["enum"][0].as_str(),
            Some("scout")
        );
        assert!(schema["properties"]["chain"]["minItems"].as_u32() == Some(1));
        assert!(schema["properties"]["chain"]["maxItems"].as_u32() == Some(8));
        assert_eq!(
            schema["properties"]["workflow"]["properties"]["goal"]["type"].as_str(),
            Some("string")
        );
        assert!(
            !schema["required"]
                .members()
                .any(|value| value.as_str() == Some("task"))
        );
        assert!(schema["oneOf"].is_null());
        assert!(schema["anyOf"].is_null());
    }
}
