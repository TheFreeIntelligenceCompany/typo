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
    Workflow { goal: String, read_only: bool },
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Task {
    pub agent: String,
    /// Short title shown to the person, e.g. "Web page".
    pub title: Option<String>,
    pub task: String,
    /// The caller limited this child to reading.
    pub read_only: bool,
}

/// Top-level keys a grouped request applies to every child.
pub(super) const LIMIT_KEYS: [&str; 2] = ["timeout_secs", "max_turns"];

const ROLES: [&str; 4] = ["scout", "planner", "worker", "reviewer"];

fn invalid(message: impl Into<String>) -> Error {
    std::io::Error::other(message.into()).into()
}

const EXAMPLE: &str = r#"{"tasks":[{"agent":"scout","task":"..."}]}"#;

fn blank(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Array(items) => items.is_empty(),
        Value::Object(_) => value.entries().all(|(_, value)| blank(value)),
        _ => value.as_str() == Some(""),
    }
}

/// Cheap models fill unused parameters with null, "" or []. Drop those before
/// anything reads the arguments. `tools: []` stays: it is an empty allowlist.
pub(crate) fn tidy(args: &Value) -> Value {
    let mut tidy = args.clone();
    for (key, value) in args.entries() {
        if blank(value) && (key != "tools" || value.is_null()) {
            tidy.remove(key);
        }
    }
    // An `agent` beside a list is meant for each entry that names none.
    for list in ["tasks", "chain"] {
        if tidy["agent"].is_string() && tidy[list].is_array() && tidy[list].members().all(Value::is_object) {
            let agent = tidy.remove("agent");
            for task in tidy[list].members_mut().filter(|task| blank(&task["agent"])) {
                task["agent"] = agent.clone();
            }
        }
    }
    // The same single task sent in every form at once is that one task.
    // A form that limits the agent is kept, and so refused: dropping it would drop the limit.
    if tidy["tasks"].len() == 1 {
        let only = tidy["tasks"][0].clone();
        let task = only["task"].clone();
        let same = |form: &Value| *form == only || !(restricted(form) || form["tools"].is_array());
        if tidy["chain"].len() == 1 && tidy["chain"][0]["task"] == task && same(&tidy["chain"][0]) {
            tidy.remove("chain");
        }
        if task.is_string() && tidy["workflow"]["goal"] == task && same(&tidy["workflow"]) {
            tidy.remove("workflow");
        }
        if task.is_string() && tidy["task"] == task {
            tidy.remove("task");
        }
    }
    tidy
}

#[test]
fn an_agent_beside_a_list_is_for_the_entries_without_one() {
    let sent = json::object! {agent:"worker",background:true,tasks:[{task:"a"},{agent:"scout",task:"b"}]};
    let wanted = json::object! {background:true,tasks:[{task:"a",agent:"worker"},{agent:"scout",task:"b"}]};
    assert_eq!(tidy(&sent), wanted);
    assert!(parse(&sent).is_ok());
    let one = json::object! {tasks:[{agent:"worker",task:"a"}]};
    let mut all = one.clone();
    all["chain"] = one["tasks"].clone();
    all["workflow"] = json::object! {goal:"a"};
    assert_eq!(tidy(&all), one);
    all["workflow"] = json::object! {goal:"a",read_only:true};
    assert!(parse(&all).is_err());
    all["workflow"] = json::object! {goal:"b"};
    assert!(parse(&all).is_err());
    let mut limited = one.clone();
    limited["chain"] = json::array![{agent:"scout",task:"a",read_only:true}];
    assert!(parse(&limited).is_err());
}

/// Whether the caller limits a child to reading. Without this, a child has the
/// same rights as its parent.
fn restricted(args: &Value) -> bool {
    args["read_only"] == true || args["mode"] == "read_only"
}

/// Extra keys that a group accepts: they cannot widen what a subagent may do.
fn harmless(key: &str, value: &Value) -> bool {
    match key {
        "handle" | "role" | "label" | "name" | "description" | "background" => true,
        "persistent" => *value == false,
        "read_only" => value.is_boolean(),
        "mode" => *value == "coding" || *value == "read_only",
        _ => blank(value) && key != "tools",
    }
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

/// Independent tasks in one call. Steps of a chain and tasks of a plan stay few.
const MAX_TASKS: usize = 100;

fn parse_tasks(value: &Value, most: usize, read_only: bool) -> Result<Vec<Task>, Error> {
    if !value.is_array() || value.is_empty() || value.len() > most {
        return Err(invalid(format!("Subagent task list must contain 1 to {most} tasks.")));
    }

    value
        .members()
        .map(|item| {
            let extra = item.entries().find(|(key, value)| !matches!(*key, "agent" | "task") && !harmless(key, value));
            if extra.is_some() || !item.is_object() || !item.has_key("agent") || !item.has_key("task") {
                let remove = extra.map(|(key, _)| if LIMIT_KEYS.contains(&key) {
                    format!(" Put `{key}` next to `tasks`, not inside a task.")
                } else {
                    format!(" Remove `{key}`.")
                });
                return Err(invalid(format!(
                    "Each subagent task takes agent, task and optional read_only.{} Send {EXAMPLE}.",
                    remove.unwrap_or_default()
                )));
            }
            let Some(agent) = item["agent"].as_str() else {
                return Err(invalid("Subagent task agent must be a string."));
            };
            if !ROLES.contains(&agent) {
                return Err(invalid(format!("Unknown subagent role `{agent}`. Use scout, planner, worker or reviewer.")));
            }
            Ok(Task {
                agent: agent.to_owned(),
                title: item["role"].as_str().map(str::trim).filter(|t| !t.is_empty()).map(|t| t.chars().take(60).collect()),
                task: bounded_text(&item["task"], "Subagent task must be nonempty text.")?,
                read_only: read_only || restricted(item),
            })
        })
        .collect()
}

/// Said when a chain or workflow was asked to run in the background: its steps wait for
/// each other, so it cannot.
pub(super) const FOREGROUND: &str = "This ran in the foreground: `background` applies to `tasks` and to a single agent, not to `chain` or `workflow`.";

/// `background: true` on the call, or on every task of a parallel group.
pub(crate) fn wants_background(args: &Value) -> bool {
    args["background"] == true
        || (!args["tasks"].is_empty() && args["tasks"].members().all(|t| t["background"] == true))
}

/// Validate exactly one FreePi subagent request mode before any work starts.
pub(super) fn parse(args: &Value) -> Result<Request, Error> {
    if !args.is_object() {
        return Err(invalid("Subagent arguments must be an object."));
    }

    let args = &tidy(args);
    let modes = ["tasks", "chain", "workflow"]
        .into_iter()
        .filter(|key| args.has_key(key))
        .collect::<Vec<_>>();

    if !modes.is_empty() {
        let extra = args
            .entries()
            .filter(|(key, value)| {
                *key != modes[0] && !LIMIT_KEYS.contains(key) && !harmless(key, value)
            })
            .map(|(key, _)| format!("`{key}`"))
            .collect::<Vec<_>>()
            .join(", ");
        if !extra.is_empty() {
            return Err(invalid(format!(
                "A grouped request takes one of `tasks`, `chain` or `workflow`, plus optional `read_only`, `timeout_secs` and `max_turns`. Remove {extra} and send {EXAMPLE}, or drop `{}` and send {{\"task\":\"...\"}} for one agent.",
                modes[0]
            )));
        }
        return match modes[0] {
            "tasks" => Ok(Request::Parallel(parse_tasks(&args["tasks"], MAX_TASKS, restricted(args))?)),
            "chain" => Ok(Request::Chain(parse_tasks(&args["chain"], MAX_PLAN_TASKS, restricted(args))?)),
            "workflow" => {
                let workflow = &args["workflow"];
                if !workflow.is_object()
                    || !workflow.has_key("goal")
                    || workflow
                        .entries()
                        .any(|(key, value)| key != "goal" && !harmless(key, value))
                {
                    return Err(invalid(r#"Send {"workflow":{"goal":"..."}} with nothing else."#));
                }
                Ok(Request::Workflow {
                    goal: bounded_text(&workflow["goal"], "Workflow goal must be nonempty text.")?,
                    read_only: restricted(args) || restricted(workflow),
                })
            }
            _ => unreachable!("mode key came from the fixed mode list"),
        };
    }

    let Some(task) = args["task"].as_str() else {
        return Err(invalid(format!(
            r#"Send {{"task":"..."}} for one agent, or {EXAMPLE} for several."#
        )));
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
    props["tasks"] = task_list_schema("Parallel mode: independent tasks run concurrently.", MAX_TASKS);
    props["chain"] = task_list_schema(
        "Chain mode: each task receives the previous step's final text as {previous}.",
        MAX_PLAN_TASKS,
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

fn task_list_schema(description: &str, most: usize) -> Value {
    object! {
        "type": "array",
        "description": description,
        "minItems": 1,
        "maxItems": most,
        "items": {
            "type": "object",
            "properties": {
                "agent": {
                    "type": "string",
                    "enum": ["scout", "planner", "worker", "reviewer"],
                    "description": "scout | planner | worker | reviewer",
                },
                "role": {
                    "type": "string",
                    "description": "Short 2-4 word title the user sees for this agent, different for each one (e.g. 'Web page', 'API tests').",
                },
                "task": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": TEXT_LIMIT,
                    "description": "The task for this agent.",
                },
                "read_only": {
                    "type": "boolean",
                    "description": "Limit this agent to reading: it has no shell, so it cannot run commands or tests. Leave it out to give it your own rights.",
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
    fn a_refused_task_names_the_wrong_key() {
        let refused = |text: &str| parse(&json::parse(text).unwrap()).err().unwrap().to_string();
        assert!(refused(r#"{"tasks":[{"agent":"scout","task":"x","max_turns":3}]}"#).contains("Put `max_turns` next to `tasks`"));
        assert!(refused(r#"{"tasks":[{"agent":"scout","task":"x","colour":"red"}]}"#).contains("Remove `colour`"));
    }

    #[test]
    fn grouped_requests_ignore_what_is_unambiguous_and_keep_scope_strict() {
        let tasks = r#""tasks":[{"agent":"scout","task":"map","role":"Mapper"}]"#;
        for extra in [
            r#""task":null"#,
            r#""task":"","chain":[],"workflow":{"goal":""},"cwd":"","model":null"#,
            r#""background":true,"description":"x","handle":"h","read_only":false,"mode":"coding""#,
            r#""read_only":true"#,
            r#""agent":"scout""#,
        ] {
            let parsed = parse(&args(&format!("{{{tasks},{extra}}}")));
            assert!(matches!(parsed, Ok(Request::Parallel(_))), "{extra}: {parsed:?}");
        }
        for extra in [
            r#""tools":["read"]"#,
            r#""tools":[]"#,
            r#""cwd":"sub""#,
            r#""task":"also this""#,
        ] {
            let error = parse(&args(&format!("{{{tasks},{extra}}}"))).unwrap_err().to_string();
            assert!(error.contains(r#"{"tasks":[{"agent""#), "{error}");
        }
        assert!(matches!(parse(&args(r#"{"task":"go","tasks":[],"chain":null}"#)), Ok(Request::Single)));
    }

    #[test]
    fn group_children_are_read_only_only_when_the_caller_says_so() {
        let limits = |raw: &str| match parse(&args(raw)).unwrap() {
            Request::Parallel(tasks) | Request::Chain(tasks) => {
                tasks.iter().map(|t| t.read_only).collect::<Vec<_>>()
            }
            Request::Workflow { read_only, .. } => vec![read_only],
            Request::Single => unreachable!(),
        };
        let two = r#"[{"agent":"scout","task":"a","read_only":true},{"agent":"reviewer","task":"b"}]"#;
        assert_eq!(limits(&format!(r#"{{"tasks":{two}}}"#)), [true, false]);
        assert_eq!(limits(&format!(r#"{{"chain":{two},"mode":"read_only"}}"#)), [true, true]);
        assert_eq!(limits(r#"{"workflow":{"goal":"g"}}"#), [false]);
        assert_eq!(limits(r#"{"workflow":{"goal":"g"},"read_only":true}"#), [true]);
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
            Request::Workflow { goal, read_only: false } if goal == "ship the fix"
        ));
    }

    #[test]
    fn rejects_mixed_unknown_and_malformed_modes() {
        for raw in [
            r#"{"task":"single","tasks":[{"agent":"worker","task":"parallel"}]}"#,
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
        let accepts = |mode: &str, count: usize| {
            let tasks = vec![r#"{"agent":"worker","task":"x"}"#; count].join(",");
            parse(&args(&format!("{{\"{mode}\":[{tasks}]}}"))).is_ok()
        };
        assert!(accepts("tasks", 100) && !accepts("tasks", 101));
        assert!(accepts("chain", 8) && !accepts("chain", 9));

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
        assert!(schema["properties"]["tasks"]["maxItems"].as_u32() == Some(100));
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
