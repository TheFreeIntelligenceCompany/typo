//! Coordinate FreePi-style groups through the ordinary native child runner.
//! Each child keeps its own budget, permissions, task record and cancellation.
use super::{
    Cancellation, InheritedProvider, SubagentManager,
    group_result::{bounded, finish, row},
    workflow::{Request, TEXT_LIMIT, Task},
};
use crate::{
    Error,
    freepi::choice::{self, PlanTask, SUBMIT_PLAN_TOOL},
};
use json::{JsonValue as Value, object};
use std::{
    sync::{Arc, Condvar, Mutex, atomic::Ordering},
    time::{Duration, Instant},
};

impl super::SubagentConfig {
    // submit_plan is a local result channel. The parent adds it to the
    // explicit tool list only for its internal read-only workflow planner.
    pub(crate) fn is_workflow_planner(&self, args: &crate::Args) -> bool {
        self.is_child()
            && self.read_only
            && args.tool_allowlist
            && !args.no_tools
            && !args.no_builtin_tools
            && args.tools.iter().any(|t| t == SUBMIT_PLAN_TOOL)
            && !args.exclude_tools.iter().any(|t| t == SUBMIT_PLAN_TOOL)
    }

    pub(crate) fn apply_child_tools(
        &self,
        args: &crate::Args,
        tools: &mut Value,
    ) -> Result<(), Error> {
        // Native launchers provide a complete list, including any permitted
        // messaging. Do not let --subagents or SDK setup re-add missing tools.
        if self.is_child()
            && args.tool_allowlist
            && let Value::Array(definitions) = tools
        {
            definitions.retain(|def| {
                let name = def["function"]["name"].as_str().unwrap_or_default();
                !super::is_subagent_tool(name) || args.tools.iter().any(|t| t == name)
            });
        }
        if !self.is_workflow_planner(args) {
            return Ok(());
        }
        // The local result channel has a stricter schema than the hosted
        // FreePi tool, which is removed from requests to personal providers.
        let mut local = choice::plan_definition(
            "Send the coordinator 1 to 8 independent tasks. Give each a title and complete worker instructions. Call submit_plan once, then finish.",
        );
        let schema = &mut local["function"]["parameters"];
        schema["additionalProperties"] = false.into();
        schema["properties"]["tasks"]["items"]["additionalProperties"] = false.into();
        if let Value::Array(definitions) = tools {
            for existing in definitions.iter_mut() {
                if existing["function"]["name"] != SUBMIT_PLAN_TOOL {
                    continue;
                }
                if *existing != local && !crate::freepi::tools::hosted(existing) {
                    return Err(
                        "An extension already defines submit_plan. The workflow cannot start."
                            .into(),
                    );
                }
                *existing = local;
                return Ok(());
            }
        }
        tools.push(local)?;
        Ok(())
    }
}

/// Passed only to the planner. Never infer a plan from a child's prose.
pub(super) type PlanCapture = Arc<Mutex<Option<Result<Vec<PlanTask>, String>>>>;

pub(super) fn observe_plan(plan: &Option<PlanCapture>, event: &Value) {
    let Some(plan) = plan else { return };
    if event["toolName"] != SUBMIT_PLAN_TOOL
        || event["isError"] != false
        || event["result"]["isError"] == true
    {
        return;
    }
    let mut submitted = plan.lock().unwrap();
    *submitted = Some(if submitted.is_some() {
        Err("The planner submitted more than one plan.".into())
    } else {
        choice::parse_plan(&event["result"]["details"])
            .map_err(|e| e.to_string())
            .and_then(|tasks| {
                if tasks
                    .iter()
                    .any(|t| t.title.len() + t.task.len() > TEXT_LIMIT)
                {
                    Err("Each planned task, including its title, must fit in 16 KiB.".into())
                } else {
                    Ok(tasks)
                }
            })
    });
}

pub(super) fn single_arguments(args: &Value) -> Result<Value, Error> {
    let mut next = args.clone();
    // A loaded custom mode is resolved by the parent before reaching here.
    if let Some(role @ ("planner" | "scout" | "reviewer" | "worker")) = args["agent"].as_str() {
        if args["role"].is_null() {
            next["role"] = role.into();
        }
        if role != "worker" {
            if args["mode"] == "coding" {
                return Err("Use the worker role for coding tasks.".into());
            }
            next["read_only"] = true.into();
        }
    }
    Ok(next)
}

type Update = Arc<dyn Fn(Value) + Send + Sync>;

// One parent may receive several grouped tool calls in the same turn.
// The native tree budget still applies independently on every launch.
const MAX_PARALLEL: usize = 4;

#[derive(Default)]
pub(super) struct Slots {
    busy: Mutex<usize>,
    released: Condvar,
}

struct Permit<'a>(&'a Slots);

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        *self.0.busy.lock().unwrap() -= 1;
        self.0.released.notify_one();
    }
}

struct Group<'a> {
    manager: &'a Arc<SubagentManager>,
    parent_tools: &'a [String],
    provider: &'a InheritedProvider,
    cancel: &'a Cancellation,
    update: Update,
    mode: &'static str,
}

pub(super) fn execute(
    manager: &Arc<SubagentManager>,
    request: Request,
    parent_tools: &[String],
    provider: &InheritedProvider,
    cancel: &Cancellation,
    update: Update,
) -> Result<Value, Error> {
    let start = Instant::now();
    let group = |mode| Group {
        manager,
        parent_tools,
        provider,
        cancel,
        update,
        mode,
    };
    let (mode, goal, rows) = match request {
        Request::Single => unreachable!("the parent dispatches single requests"),
        Request::Parallel(tasks) => {
            let group = group("parallel");
            (group.mode, None, group.parallel(&tasks)?)
        }
        Request::Chain(tasks) => {
            let group = group("chain");
            (group.mode, None, group.chain(tasks)?)
        }
        Request::Workflow(goal) => {
            let group = group("workflow");
            let runs = group.workflow(&goal)?;
            (group.mode, Some(goal), runs)
        }
    };
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    Ok(finish(
        mode,
        goal.as_deref(),
        rows,
        start.elapsed().as_millis() as u64,
    ))
}

impl Group<'_> {
    fn width(&self) -> usize {
        self.manager.config.max_concurrent.clamp(1, MAX_PARALLEL)
    }

    fn acquire(&self) -> Result<Permit<'_>, Error> {
        let slots = &self.manager.group_slots;
        let mut count = slots.busy.lock().unwrap();
        loop {
            self.check_cancel()?;
            if *count < self.width() {
                *count += 1;
                return Ok(Permit(slots));
            }
            // A cancellation has no reason to signal a slot release.
            count = slots
                .released
                .wait_timeout(count, Duration::from_millis(25))
                .unwrap()
                .0;
        }
    }

    fn run(&self, role: &str, task: &str, plan: Option<PlanCapture>) -> Value {
        let _permit = match self.acquire() {
            Ok(permit) => permit,
            Err(error) => return row(role, Err(error)),
        };
        let args = object! {
            role: role, task: task, read_only: role != "worker",
        };
        let update = self.update.clone();
        let mode = self.mode;
        let outcome = self.manager.execute_one(
            &args,
            self.parent_tools,
            self.provider,
            self.cancel,
            if self.mode == "workflow" {
                super::LaunchKind::Workflow(plan)
            } else {
                super::LaunchKind::Member
            },
            move |mut details| {
                details["groupMode"] = mode.into();
                update(details);
            },
        );
        row(role, outcome)
    }

    fn check_cancel(&self) -> Result<(), Error> {
        if self.cancel.aborted() || self.manager.shutdown_flag.load(Ordering::Relaxed) {
            return Err("Operation aborted".into());
        }
        Ok(())
    }

    fn parallel(&self, tasks: &[Task]) -> Result<Vec<Value>, Error> {
        // The hosted parent allows four concurrent children. Smaller native
        // limits take precedence, and each launch still reserves a tree slot.
        let width = self.width();
        let mut rows = Vec::with_capacity(tasks.len());
        for wave in tasks.chunks(width) {
            self.check_cancel()?;
            std::thread::scope(|scope| -> Result<(), Error> {
                let mut jobs = Vec::new();
                for task in wave {
                    self.check_cancel()?;
                    jobs.push(std::thread::Builder::new().spawn_scoped(scope, move || {
                        if self.cancel.aborted() {
                            return Err("Operation aborted");
                        }
                        Ok(self.run(&task.agent, &task.task, None))
                    })?);
                }
                for job in jobs {
                    rows.push(
                        job.join()
                            .map_err(|_| "Subagent worker stopped unexpectedly")??,
                    );
                }
                Ok(())
            })?;
        }
        Ok(rows)
    }

    fn chain(&self, tasks: Vec<Task>) -> Result<Vec<Value>, Error> {
        let mut rows = Vec::with_capacity(tasks.len());
        let mut previous = String::new();
        for task in tasks {
            self.check_cancel()?;
            // Bound the expanded prompt before allocating it: one short task
            // can include the same placeholder thousands of times.
            let text = match expand_previous(&task.task, &previous) {
                Ok(text) => text,
                Err(error) => {
                    rows.push(row(&task.agent, Err(error)));
                    break;
                }
            };
            let result = self.run(&task.agent, &text, None);
            let completed = result["status"] == "completed";
            previous = result["preview"].as_str().unwrap_or_default().to_owned();
            rows.push(result);
            if !completed {
                break;
            }
        }
        Ok(rows)
    }

    fn workflow(&self, goal: &str) -> Result<Vec<Value>, Error> {
        let capture = PlanCapture::default();
        let mut planner = self.run("planner", &format!(
            "Goal: {goal}\n\nPlan only. Call submit_plan once with independent worker tasks, each with a short title and self-contained instructions. Then stop."
        ), Some(capture.clone()));
        self.check_cancel()?;
        if planner["status"] != "completed" {
            return Ok(vec![planner]);
        }
        let submitted = capture.lock().unwrap().take();
        let tasks = match submitted
            .unwrap_or_else(|| Err("The planner did not call submit_plan.".into()))
        {
            Ok(tasks) => tasks,
            Err(message) => {
                planner["status"] = "failed".into();
                planner["error"] = message.into();
                planner.remove("preview");
                return Ok(vec![planner]);
            }
        };
        let plan = bounded(
            &tasks
                .iter()
                .enumerate()
                .map(|(i, t)| format!("{}. {}: {}", i + 1, t.title, t.task))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        planner["preview"] = plan.as_str().into();
        let work: Vec<_> = tasks
            .iter()
            .map(|item| Task {
                agent: "worker".into(),
                task: format!(
                    "Context for this task (the coordinator already planned the work): {goal}\n\nYour assignment ({}):\n{}\n\nReturn your result directly.",
                    item.title, item.task
                ),
            })
            .collect();
        let workers = self.parallel(&work)?;
        self.check_cancel()?;
        let report = tasks
            .iter()
            .zip(&workers)
            .map(|(task, run)| {
                let output = run["preview"]
                    .as_str()
                    .or_else(|| run["error"].as_str())
                    .unwrap_or_default();
                bounded(&format!("{} ({}):\n{}", task.title, run["status"], output))
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        let review = self.run("reviewer", &format!(
            "Check the work against this goal and report the results and any problems.\n\nGoal: {goal}\n\nPlan:\n{plan}\n\nWorker results:\n{report}\n\nReport the final answer and any discrepancies directly."
        ), None);
        let mut runs = vec![planner];
        runs.extend(workers);
        runs.push(review);
        Ok(runs)
    }
}

fn expand_previous(task: &str, previous: &str) -> Result<String, Error> {
    const KEY: &str = "{previous}";
    let holes = task.matches(KEY).count();
    let size = task.len() - holes * KEY.len() + holes * previous.len();
    if size > 2 * TEXT_LIMIT {
        return Err(
            "The expanded chain task exceeds 32 KiB. Use fewer {previous} placeholders.".into(),
        );
    }
    Ok(task.replace(KEY, previous))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_substitutes_literal_output_and_limits_expansion() {
        assert_eq!(
            expand_previous("{previous}/{previous}", "$1").unwrap(),
            "$1/$1"
        );
        assert_eq!(expand_previous("{previous} begin", "").unwrap(), " begin");
        assert!(expand_previous(&"{previous}".repeat(6), &"x".repeat(TEXT_LIMIT)).is_err());
    }

    #[test]
    fn only_workers_may_request_coding_access() {
        for name in ["scout", "planner", "reviewer"] {
            let args = object! {agent: name, task: "inspect"};
            assert_eq!(single_arguments(&args).unwrap()["read_only"], true);
            assert!(single_arguments(&object! {agent:name, mode:"coding"}).is_err());
        }
        let worker = object! {agent:"worker", task:"review", read_only:true};
        let assigned = single_arguments(&worker).unwrap();
        assert_eq!(assigned["read_only"], true);
        assert_eq!(assigned["role"], "worker");
        let custom = object! {agent:"personal", task:"review", read_only:true};
        assert_eq!(single_arguments(&custom).unwrap(), custom);
    }

    #[test]
    fn the_plan_channel_requires_a_read_only_child_and_explicit_tool_scope() {
        let mut args = crate::Args::default();
        let mut cfg = super::super::SubagentConfig::default();
        let mut tools = Value::new_array();
        cfg.depth = 1;
        cfg.read_only = true;
        cfg.apply_child_tools(&args, &mut tools).unwrap();
        assert!(tools.is_empty());
        args.tool_allowlist = true;
        args.tools.push(SUBMIT_PLAN_TOOL.into());
        for def in super::super::tool_definitions(false, true) {
            tools.push(def).unwrap();
        }
        cfg.apply_child_tools(&args, &mut tools).unwrap();
        cfg.apply_child_tools(&args, &mut tools).unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["function"]["name"], SUBMIT_PLAN_TOOL);
        // Private provider requests filter out every hosted FreePi definition.
        assert!(!crate::freepi::tools::hosted(&tools[0]));
        crate::freepi::tools::set_active(&mut tools, &args, false);
        assert_eq!(tools.len(), 1, "local planner works on a personal provider");
        cfg.read_only = false;
        assert!(!cfg.is_workflow_planner(&args));
        cfg.read_only = true;
        cfg.depth = 0;
        assert!(!cfg.is_workflow_planner(&args));
        cfg.depth = 1;
        args.exclude_tools.push(SUBMIT_PLAN_TOOL.into());
        assert!(!cfg.is_workflow_planner(&args));
    }
}
