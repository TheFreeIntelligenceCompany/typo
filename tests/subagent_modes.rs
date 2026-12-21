use std::process::Command;
use typo::{
    sdk::AgentBuilder,
    subagent::{Cancellation, InheritedProvider, SubagentTransportKind},
};

const LOCAL_MODEL_URL: &str = "http://127.0.0.1:40479/v1";
const LOCAL_MODEL_ID: &str = "local-planner";

fn local_subagent_session(
    transport: SubagentTransportKind,
) -> (typo::sdk::AgentSession, InheritedProvider) {
    let api_key = std::env::var("TYPO_WORKFLOW_TEST_KEY")
        .expect("set TYPO_WORKFLOW_TEST_KEY for the Studio llama-server smoke");
    let cwd = std::env::current_dir().expect("read test working directory");
    let session = AgentBuilder::new()
        .working_dir(cwd)
        .no_context_files()
        .custom_provider(
            "loopback",
            LOCAL_MODEL_URL,
            "openai-completions",
            api_key.clone(),
            LOCAL_MODEL_ID,
        )
        .with_subagents(transport)
        .max_subagent_depth(2)
        .offline()
        .build()
        .expect("build a parent with the local provider");
    let inherited = InheritedProvider {
        provider: "loopback".to_owned(),
        model: LOCAL_MODEL_ID.to_owned(),
        thinking: Some("off".to_owned()),
        service_tier: None,
        api_key: Some(api_key),
        custom_base_url: Some(LOCAL_MODEL_URL.to_owned()),
        custom_api: Some("openai-completions".to_owned()),
        known_providers: Vec::new(),
        custom_providers: vec!["loopback".to_owned()],
    };
    (session, inherited)
}

#[test]
#[ignore = "requires Studio's offline Qwen3 llama-server on 127.0.0.1:40479"]
fn real_local_subagent_parallel_and_chain_modes_generate_in_order() {
    let (session, inherited) = local_subagent_session(SubagentTransportKind::InProcess);
    let manager = session.subagents();
    let cancel = Cancellation::default();

    let parallel = manager
        .execute_subagent(
            &json::object! {
                tasks: [
                    { agent: "scout", task: "Reply with one short fact about addition." },
                    { agent: "worker", task: "Reply with one short fact about multiplication." }
                ]
            },
            &[],
            &inherited,
            &cancel,
            |_| {},
        )
        .expect("run real parallel subagents");
    assert_eq!(parallel["isError"], false, "parallel generation failed");
    assert_eq!(parallel["details"]["mode"], "parallel");
    assert_eq!(parallel["details"]["role"], "2/2 completed");
    let parallel_runs = parallel["details"]["runs"].members().collect::<Vec<_>>();
    assert_eq!(parallel_runs.len(), 2, "parallel mode returns both tasks");
    for (run, agent) in parallel_runs.iter().zip(["scout", "worker"]) {
        assert_eq!(run["agent"], agent, "parallel results retain input order");
        assert_eq!(run["status"], "completed", "a real child did not complete");
        assert!(
            run["preview"]
                .as_str()
                .is_some_and(|text| !text.trim().is_empty()),
            "a completed child must return generated text"
        );
    }

    let chain = manager
        .execute_subagent(
            &json::object! {
                chain: [
                    { agent: "planner", task: "Reply with one short result for 17 + 26." },
                    { agent: "reviewer", task: "Review this prior result and state whether it is plausible: {previous}" }
                ]
            },
            &[],
            &inherited,
            &cancel,
            |_| {},
        )
        .expect("run real chain subagents");
    assert_eq!(chain["isError"], false, "chain generation failed");
    assert_eq!(chain["details"]["mode"], "chain");
    let chain_runs = chain["details"]["runs"].members().collect::<Vec<_>>();
    assert_eq!(chain_runs.len(), 2, "chain mode returns both tasks");
    assert_eq!(chain_runs[0]["agent"], "planner");
    assert_eq!(chain_runs[1]["agent"], "reviewer");
    for run in &chain_runs {
        assert_eq!(run["status"], "completed", "a real child did not complete");
        assert!(
            run["preview"]
                .as_str()
                .is_some_and(|text| !text.trim().is_empty()),
            "a completed child must return generated text"
        );
    }
    let records = manager.snapshot().records;
    assert_eq!(records.len(), 4);
    assert!(records.iter().all(|r| r.depth == 1 && r.max_depth == 1));
    let first_output = records
        .iter()
        .find(|record| record.role == "planner")
        .and_then(|record| record.final_output.as_deref())
        .expect("planner record contains its real output");
    let reviewer = records
        .iter()
        .find(|record| record.role == "reviewer")
        .expect("reviewer record exists");
    assert!(
        reviewer.task.contains(first_output),
        "the chain substitutes the previous child output into the next task"
    );
}

#[test]
#[ignore = "requires Studio's offline Qwen3 llama-server on 127.0.0.1:40479"]
fn real_local_workflow_plans_then_checks_addition_with_workers_and_reviewer() {
    verify_planned_workflow(SubagentTransportKind::InProcess);
}

#[cfg(unix)]
#[test]
#[ignore = "requires an offline Qwen3 llama-server on 127.0.0.1:40479"]
fn real_local_rpc_workflow_delegates_to_native_children() {
    verify_planned_workflow(SubagentTransportKind::LocalRpcProcess);
}

fn verify_planned_workflow(transport: SubagentTransportKind) {
    let (session, inherited) = local_subagent_session(transport);
    session
        .subagents()
        .set_typo_exe_override(env!("CARGO_BIN_EXE_typo").into());
    let cancel = Cancellation::default();
    let stop = cancel.clone();
    let result = session
        .subagents()
        .execute_subagent(
            &json::object! {
                workflow: {
                    goal: "Calculate 17 + 26. Use submit_plan to assign two independent workers: one computes the sum and one verifies it independently. Have a reviewer check that their results agree, then return the sum."
                }
            },
            &[],
            &inherited,
            &cancel,
            move |update| {
                // This calculation has no file tools and needs one plan.
                // Stop a model stuck trying the same action repeatedly.
                if update["toolCalls"].len() >= 4 {
                    stop.abort();
                }
            },
        );
    if cancel.aborted() {
        for record in session.subagents().snapshot().records {
            for call in &record.tool_calls {
                let action = match call.name.as_str() {
                    "submit_plan" | "list_peers" | "send_message" => call.name.as_str(),
                    _ => "other",
                };
                eprintln!(
                    "workflow generation repeated {} {action} {}",
                    record.role, call.status
                );
            }
        }
    }
    let result = result.expect("run a real planned workflow");
    if result["isError"] == true {
        let records = session.subagents().snapshot().records;
        let calls: Vec<_> = records
            .iter()
            .flat_map(|r| &r.tool_calls)
            .map(|call| {
                let tool = match call.name.as_str() {
                    "submit_plan" | "subagent" | "list_peers" | "send_message" => &call.name,
                    _ => "other",
                };
                (tool, call.status.as_str())
            })
            .collect();
        let reason = match result["details"]["runs"][0]["error"].as_str() {
            Some("The planner did not call submit_plan.") => "no submitted plan",
            Some("The planner submitted more than one plan.") => "multiple plans",
            Some(msg) if msg.contains("permission") || msg.contains("denied") => {
                "permission denied"
            }
            _ => "planner failed",
        };
        panic!("workflow generation failed ({reason}); tool calls {calls:?}");
    }
    assert_eq!(result["isError"], false, "workflow generation failed");
    assert_eq!(result["details"]["mode"], "workflow");
    assert_eq!(result["details"]["handle"], "Workflow");
    let records = session.subagents().snapshot().records;
    assert!(records.iter().all(|r| r.depth == 1 && r.max_depth == 1));
    assert!(
        records.iter().all(|r| r
            .tool_calls
            .iter()
            .all(|t| !matches!(t.name.as_str(), "list_peers" | "send_message" | "subagent"))),
        "workflow members must return results to their coordinator"
    );
    let planner = records.iter().find(|r| r.role == "planner").unwrap();
    assert_eq!(
        planner.tool_calls.len(),
        1,
        "the planner submits exactly once"
    );
    assert!(
        planner
            .tool_calls
            .iter()
            .all(|call| call.name == "submit_plan")
    );
    assert!(
        planner
            .tool_calls
            .iter()
            .any(|t| t.name == "submit_plan" && t.status == "ok")
    );
    assert!(
        records
            .iter()
            .filter(|r| r.role != "planner")
            .all(|r| !r.allowed_tools.iter().any(|t| t == "submit_plan"))
    );
    let runs = result["details"]["runs"].members().collect::<Vec<_>>();
    assert!(runs.iter().any(|run| run["agent"] == "planner"));
    assert!(runs.iter().any(|run| run["agent"] == "reviewer"));
    assert!(
        runs.iter().filter(|run| run["agent"] == "worker").count() >= 2,
        "the plan should dispatch both independent worker tasks"
    );
    for run in runs {
        assert_eq!(
            run["status"], "completed",
            "a workflow child did not complete"
        );
        assert!(
            run["preview"]
                .as_str()
                .is_some_and(|text| !text.trim().is_empty()),
            "a completed workflow child must return generated text"
        );
    }
}

#[test]
#[ignore = "requires an offline Qwen3 llama-server on 127.0.0.1:40479"]
fn real_local_groups_share_the_parent_concurrency_limit() {
    use std::sync::{
        Arc, Barrier,
        atomic::{AtomicUsize, Ordering},
    };

    let (session, inherited) = local_subagent_session(SubagentTransportKind::InProcess);
    let manager = session.subagents();
    let ready = Barrier::new(2);
    let peak = Arc::new(AtomicUsize::new(0));
    std::thread::scope(|scope| {
        for _ in 0..2 {
            let peer = manager.clone();
            let tally = peak.clone();
            let gate = &ready;
            let provider = &inherited;
            scope.spawn(move || {
                gate.wait();
                let result = peer
                    .execute_subagent(
                        &json::object! {tasks: [
                            {agent: "scout", task: "Return the number 1."},
                            {agent: "scout", task: "Return the number 2."},
                            {agent: "scout", task: "Return the number 3."}
                        ]},
                        &[],
                        provider,
                        &Cancellation::default(),
                        {
                            let watch = peer.clone();
                            move |update| {
                                assert_eq!(update["groupMode"], "parallel");
                                tally.fetch_max(watch.running_count(), Ordering::Relaxed);
                            }
                        },
                    )
                    .expect("run a real group");
                let runs = &result["details"]["runs"];
                assert_eq!(runs.len(), 3);
                assert!(runs.members().all(|r| r["status"] == "completed"));
            });
        }
    });
    assert_eq!(manager.running_count(), 0);
    assert_eq!(manager.snapshot().records.len(), 6);
    assert!(
        (2..=4).contains(&peak.load(Ordering::Relaxed)),
        "concurrent groups must share four slots"
    );
}

#[test]
fn describe_lists_subagent_modes_without_breaking_single_tasks() {
    let output = Command::new(env!("CARGO_BIN_EXE_typo"))
        .arg("--describe")
        .output()
        .expect("run the real Typo CLI description");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let schema =
        json::parse(std::str::from_utf8(&output.stdout).unwrap()).expect("--describe emits JSON");

    let tool = schema["subagentTools"]
        .members()
        .find(|tool| tool["function"]["name"] == "subagent")
        .expect("subagent tool is listed");
    let parameters = &tool["function"]["parameters"];
    let properties = &parameters["properties"];

    assert_eq!(properties["task"]["type"], "string");
    assert_eq!(properties["agent"]["type"], "string");
    assert!(properties["agent"]["enum"].is_null());
    assert_eq!(properties["harness"]["type"], "string");
    assert!(
        !parameters["required"]
            .members()
            .any(|required| required == "task"),
        "task must be optional when a workflow is supplied"
    );

    for field in ["tasks", "chain"] {
        let array = &properties[field];
        assert_eq!(array["type"], "array", "{field} must be an array");
        assert_eq!(array["minItems"].as_usize(), Some(1), "{field} minimum");
        assert_eq!(array["maxItems"].as_usize(), Some(8), "{field} maximum");
        let item = &array["items"];
        let item_properties = &item["properties"];
        let required = item["required"]
            .members()
            .filter_map(json::JsonValue::as_str)
            .collect::<Vec<_>>();
        assert!(required.contains(&"agent"), "{field} item requires agent");
        assert!(required.contains(&"task"), "{field} item requires task");

        let allowed_agents = item_properties["agent"]["enum"]
            .members()
            .filter_map(json::JsonValue::as_str)
            .collect::<Vec<_>>();
        for agent in ["scout", "planner", "worker", "reviewer"] {
            assert!(
                allowed_agents.contains(&agent),
                "missing {field} agent mode {agent}"
            );
        }
        assert_eq!(allowed_agents.len(), 4, "only four {field} modes");
    }

    let required = properties["workflow"]["required"]
        .members()
        .filter_map(json::JsonValue::as_str)
        .collect::<Vec<_>>();
    assert!(required.contains(&"goal"), "workflow.goal is required");
}
