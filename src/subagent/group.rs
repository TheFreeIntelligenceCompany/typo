//! Coordinate FreePi-style groups through the ordinary native child runner.
//! Each child keeps its own budget, permissions, task record and cancellation.
use super::review::{self, MAX_SEND_BACKS, ReviewCapture, SUBMIT_REVIEW_TOOL, Step, Stop, Verdict, next_step};
use super::workflow;
use super::{
    Cancellation, InheritedProvider, SubagentManager,
    group_result::{ABORTED, bounded, bounded_to, finish, row},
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

    // submit_review is the same kind of channel, for a workflow's reviewer.
    pub(crate) fn is_workflow_reviewer(&self, args: &crate::Args) -> bool {
        self.is_child()
            && args.tool_allowlist
            && !args.no_tools
            && !args.no_builtin_tools
            && args.tools.iter().any(|t| t == SUBMIT_REVIEW_TOOL)
            && !args.exclude_tools.iter().any(|t| t == SUBMIT_REVIEW_TOOL)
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
        // Not a Pi built-in: only a child whose launcher listed it gets it.
        if self.is_child()
            && args.tool_allowlist
            && !args.no_tools
            && args.tools.iter().any(|t| t == super::git_inspect::NAME)
            && !args.exclude_tools.iter().any(|t| t == super::git_inspect::NAME)
            && let Value::Array(definitions) = tools
        {
            definitions.push(super::git_inspect::definition());
        }
        if self.is_workflow_reviewer(args)
            && let Value::Array(definitions) = tools
        {
            let local = review::definition();
            match definitions.iter().find(|d| d["function"]["name"] == SUBMIT_REVIEW_TOOL) {
                Some(existing) if *existing != local => {
                    return Err("An extension already defines submit_review. The workflow cannot start.".into());
                }
                Some(_) => {}
                None => definitions.push(local),
            }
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
    // A loaded custom mode is resolved by the parent before reaching here,
    // which removes its name. Any remaining name must be a built-in role.
    if let Some(agent) = args["agent"].as_str() {
        let requested = agent.trim();
        let role = ["planner", "scout", "reviewer", "worker"]
            .into_iter()
            .find(|role| requested.eq_ignore_ascii_case(role))
            .ok_or_else(|| {
                Error::from(format!(
                    "Unknown subagent role `{requested}`. Use scout, planner, worker or reviewer, or leave `agent` out."
                ))
            })?;
        next["agent"] = role.into();
        if args["role"].is_null() {
            next["role"] = role.into();
        }
    }
    Ok(next)
}

/// Validate a captured planner submission before the native child is finalized.
/// Ordinary members have no capture and keep their result unchanged.
pub(super) fn validate_planner_result(
    capture: &Option<PlanCapture>,
    outcome: Result<String, Error>,
) -> Result<String, Error> {
    let output = outcome?;
    let Some(capture) = capture else {
        return Ok(output);
    };
    let captured = capture.lock().unwrap();
    let Some(submission) = captured.as_ref() else {
        return Err("The planner did not call submit_plan.".into());
    };
    let tasks = submission
        .as_ref()
        .map_err(|message| std::io::Error::other(message.clone()))?;
    if tasks.is_empty()
        || tasks.len() > choice::MAX_PLAN_TASKS
        || tasks.iter().any(|task| {
            task.title.trim().is_empty()
                || task.task.trim().is_empty()
                || task.title.len() + task.task.len() > TEXT_LIMIT
        })
    {
        return Err("The planner submitted an invalid plan.".into());
    }
    Ok(output)
}

fn render_plan(tasks: &[PlanTask]) -> String {
    tasks
        .iter()
        .enumerate()
        .map(|(i, task)| format!("{}. {}: {}", i + 1, task.title, task.task))
        .collect::<Vec<_>>()
        .join("\n")
}

type Update = Arc<dyn Fn(Value) + Send + Sync>;

// One parent may receive several grouped tool calls in the same turn.
// The native tree budget still applies independently on every launch.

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
    generation: u64,
    parent_tools: &'a [String],
    provider: &'a InheritedProvider,
    cancel: &'a Cancellation,
    update: Update,
    mode: &'static str,
    /// The grouped call's `timeout_secs` and `max_turns`, applied to every child.
    limits: &'a Value,
}

pub(super) fn execute(
    manager: &Arc<SubagentManager>,
    request: Request,
    parent_tools: &[String],
    provider: &InheritedProvider,
    cancel: &Cancellation,
    update: Update,
    limits: &Value,
) -> Result<Value, Error> {
    let start = Instant::now();
    let generation = manager.abort_generation.load(Ordering::Acquire);
    let group = |mode| Group {
        manager,
        generation,
        parent_tools,
        provider,
        cancel,
        update,
        mode,
        limits,
    };
    let mut planned = 0;
    let mut review_summary = None;
    let (mode, goal, rows) = match request {
        Request::Single => unreachable!("the parent dispatches single requests"),
        Request::Parallel(tasks) => {
            let group = group("parallel");
            (group.mode, None, group.parallel(&tasks)?)
        }
        Request::Chain(tasks) => {
            let group = group("chain");
            planned = tasks.len();
            (group.mode, None, group.chain(tasks)?)
        }
        Request::Workflow { goal, read_only } => {
            let group = group("workflow");
            let (runs, summary) = group.workflow(&goal, read_only)?;
            review_summary = summary;
            (group.mode, Some(goal), runs)
        }
    };
    let stopped = cancel.aborted() || manager.abort_generation.load(Ordering::Acquire) != generation;
    if manager.shutdown_flag.load(Ordering::Acquire)
        || stopped && !rows.iter().any(|row| row["status"] == "completed")
    {
        return Err(ABORTED.into());
    }
    let mut result = finish(mode, goal.as_deref(), rows, planned, start.elapsed().as_millis() as u64);
    if let Some(summary) = review_summary {
        // Right after the title, so that it is read first.
        let mut content: Vec<Value> = result["content"].members().cloned().collect();
        content.insert(1.min(content.len()), object! {"type": "text", "text": summary.as_str()});
        result["content"] = content.into();
        result["details"]["review"] = summary.into();
    }
    if stopped {
        // The reports of those that had finished are not lost.
        result["isError"] = true.into();
        let title = result["content"][0]["text"].as_str().unwrap_or_default().to_owned();
        result["content"][0]["text"] = format!("{title}. The user stopped the group before it was done.").into();
    }
    Ok(result)
}

/// What one member of a group is started with: its role's limits and the group's.
fn member_args(
    manager: &SubagentManager,
    parent_tools: &[String],
    limits: &Value,
    role: &str,
    title: Option<&str>,
    task: &str,
    read_only: bool,
) -> Value {
    let mut args = object! {
        role: title.unwrap_or(role), task: task, read_only: read_only,
    };
    if let Some((limited, tools)) = manager.role_limits.lock().unwrap().get(role) {
        let read_only = read_only || *limited;
        args["read_only"] = read_only.into();
        if let Some(tools) = tools {
            // Drop what the parent or a read-only child may not use anyway.
            args["tools"] = tools
                .iter()
                .filter(|t| {
                    parent_tools.contains(*t)
                        && (!read_only
                            || super::is_subagent_tool(t)
                            || super::READ_ONLY_BUILTINS.contains(&t.as_str()))
                })
                .map(|t| Value::from(t.as_str()))
                .collect::<Vec<_>>()
                .into();
        }
    }
    for key in workflow::LIMIT_KEYS {
        if limits.has_key(key) {
            args[key] = limits[key].clone();
        }
    }
    args
}

/// A parallel group with `background`: each task becomes an ordinary background agent with
/// its own handle. Those over the limits are named as not started, and nothing waits.
pub(super) fn start_background(
    manager: &Arc<SubagentManager>,
    tasks: &[Task],
    parent_tools: &[String],
    provider: &InheritedProvider,
    cancel: &Cancellation,
    update: Update,
    limits: &Value,
) -> Value {
    let mut started = Value::new_array();
    let mut said = Vec::new();
    let mut running = 0;
    for task in tasks {
        let name = task.title.as_deref().unwrap_or(&task.agent);
        let mut args = member_args(manager, parent_tools, limits, &task.agent, task.title.as_deref(), &task.task, task.read_only);
        args["background"] = true.into();
        let update = update.clone();
        let outcome = manager.execute_one(&args, parent_tools, provider, cancel, super::LaunchKind::Single, move |d| update(d));
        let row = match outcome {
            Ok(result) => {
                running += 1;
                let handle = result["details"]["handle"].as_str().unwrap_or(name);
                let id = result["details"]["subagentId"].as_str().unwrap_or("");
                said.push(format!("Started '{name}' (handle={handle}, id={id})."));
                object! {handle: handle, role: name, subagentId: id}
            }
            Err(error) => {
                said.push(format!("Not started: '{name}'. {error}"));
                object! {handle: name, error: error.to_string()}
            }
        };
        let _ = started.push(row);
    }
    if running > 0 {
        said.push("They run in the background. wait_subagent returns as soon as some finish: tell the user briefly what they found, then call it again. send_message reaches one.".into());
        if manager.config.depth > 0 {
            said.push("They are stopped if you answer before they finish: call wait_subagent first.".into());
        }
    }
    object! {
        isError: running == 0,
        content: [{type: "text", text: said.join("\n")}],
        details: {kind: "subagent", background: true, started: started},
    }
}

impl Group<'_> {
    /// Slots for groups: all but those that single agents hold.
    fn width(&self, busy: usize) -> usize {
        let single = self.manager.active_count.load(Ordering::SeqCst).saturating_sub(busy);
        self.manager.config.max_concurrent.saturating_sub(single).max(1)
    }

    fn acquire(&self) -> Result<Permit<'_>, Error> {
        let slots = &self.manager.group_slots;
        let mut count = slots.busy.lock().unwrap();
        loop {
            self.check_cancel()?;
            if *count < self.width(*count) {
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

    fn run(&self, number: Option<u64>, role: &str, title: Option<&str>, task: &str, read_only: bool, plan: Option<PlanCapture>, review: Option<ReviewCapture>) -> Value {
        let _permit = match self.acquire() {
            Ok(permit) => permit,
            Err(error) => return row(role, Err(error)),
        };
        let mut args = member_args(self.manager, self.parent_tools, &self.limits, role, title, task, read_only);
        args["number"] = number.into();
        let update = self.update.clone();
        let mode = self.mode;
        let outcome = self.manager.execute_one(
            &args,
            self.parent_tools,
            self.provider,
            self.cancel,
            if self.mode == "workflow" {
                super::LaunchKind::Workflow(self.generation, plan, review)
            } else {
                super::LaunchKind::Member(self.generation)
            },
            move |mut details| {
                details["groupMode"] = mode.into();
                update(details);
            },
        );
        row(role, outcome)
    }

    fn check_cancel(&self) -> Result<(), Error> {
        if self.cancel.aborted()
            || self.manager.shutdown_flag.load(Ordering::Acquire)
            || self.manager.abort_generation.load(Ordering::Acquire) != self.generation
        {
            return Err(ABORTED.into());
        }
        Ok(())
    }

    fn parallel(&self, tasks: &[Task]) -> Result<Vec<Value>, Error> {
        // `run` waits for a free slot, and each launch still reserves a tree slot.
        self.check_cancel()?;
        let rows = std::thread::scope(|scope| -> Result<Vec<Value>, Error> {
            let mut jobs = Vec::with_capacity(tasks.len());
            let first = self.manager.next_id.fetch_add(tasks.len() as _, Ordering::Relaxed);
            for (task, number) in tasks.iter().zip(first..) {
                jobs.push(std::thread::Builder::new().spawn_scoped(scope, move || {
                    self.run(Some(number as u64), &task.agent, task.title.as_deref(), &task.task, task.read_only, None, None)
                })?);
            }
            jobs.into_iter()
                .map(|job| job.join().map_err(|_| "Subagent worker stopped unexpectedly".into()))
                .collect()
        })?;
        Ok(rows)
    }

    fn chain(&self, tasks: Vec<Task>) -> Result<Vec<Value>, Error> {
        let mut rows = Vec::with_capacity(tasks.len());
        let mut previous = String::new();
        for task in tasks {
            if self.check_cancel().is_err() {
                break;
            }
            // Bound the expanded prompt before allocating it: one short task
            // can include the same placeholder thousands of times.
            let text = match expand_previous(&task.task, &previous) {
                Ok(text) => text,
                Err(error) => {
                    rows.push(row(&task.agent, Err(error)));
                    break;
                }
            };
            let result = self.run(None, &task.agent, task.title.as_deref(), &text, task.read_only, None, None);
            let completed = result["status"] == "completed";
            previous = result["preview"].as_str().unwrap_or_default().to_owned();
            rows.push(result);
            if !completed {
                break;
            }
        }
        Ok(rows)
    }

    fn workflow(&self, goal: &str, read_only: bool) -> Result<(Vec<Value>, Option<String>), Error> {
        let capture = PlanCapture::default();
        let mut planner = self.run(None, "planner", None, &format!(
            "Goal: {goal}\n\nPlan only. Call submit_plan once with independent worker tasks, each with a short title and self-contained instructions. Then stop."
        ), true, Some(capture.clone()), None);
        if planner["status"] != "completed" || self.check_cancel().is_err() {
            return Ok((vec![planner], None));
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
                return Ok((vec![planner], None));
            }
        };
        let full_plan = render_plan(&tasks);
        planner["preview"] = bounded(&full_plan).into();
        let work: Vec<_> = tasks
            .iter()
            .map(|item| Task {
                agent: "worker".into(),
                title: Some(item.title.clone()),
                task: format!(
                    "Context for this task (the coordinator already planned the work): {goal}\n\nYour assignment ({}):\n{}\n\nReturn your result directly.",
                    item.title, item.task
                ),
                read_only,
            })
            .collect();
        let mut workers = self.parallel(&work)?;
        if self.check_cancel().is_err() {
            return Ok((std::iter::once(planner).chain(workers).collect(), None));
        }
        let report = tasks
            .iter()
            .zip(&workers)
            .enumerate()
            .map(|(n, (task, run))| {
                let output = run["preview"]
                    .as_str()
                    .or_else(|| run["error"].as_str())
                    .unwrap_or_default();
                bounded(&format!("Task {} - {} ({}):\n{}", n + 1, task.title, run["status"], output))
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        // A read-only workflow has nothing to fix, so its reviewer only reports.
        let can_edit = !read_only && !self.parent_read_only() && self.manager.review_allowed();
        let capture = can_edit.then(ReviewCapture::default);
        let verdict = if can_edit {
            "\n\nThen give your verdict with submit_review: pass, or send_back with each problem and the number of the worker task it belongs to."
        } else {
            ""
        };
        let mut review = self.run(None, "reviewer", None, &format!(
            "Check the work against this goal and report the results and any problems.\n\nGoal: {goal}\n\nPlan:\n{full_plan}\n\nWorker results:\n{report}\n\nReport the final answer and any discrepancies directly.{verdict}"
        ), read_only, None, capture.clone());
        let summary = match &capture {
            Some(capture) if review["status"] == "completed" => {
                self.review_loop(&tasks, &mut workers, &mut review, capture)
            }
            _ => None,
        };
        let mut runs = vec![planner];
        runs.extend(workers);
        runs.push(review);
        Ok((runs, summary))
    }

    fn parent_read_only(&self) -> bool {
        self.manager.config.read_only
            || self.manager.parent_policy.lock().unwrap().mode == Some(crate::permissions::PermissionMode::ReadOnly)
    }

    /// Continue a finished agent of this workflow, with its own conversation, and wait.
    fn resume(&self, role: &str, id: &str, message: &str, activity: String, review: Option<ReviewCapture>) -> Result<Value, Error> {
        let _permit = self.acquire()?;
        let update = self.update.clone();
        let mode = self.mode;
        let fg = super::Foreground { cancel: self.cancel, generation: self.generation, review, activity };
        let result = self.manager.continue_in_foreground(id, message, fg, move |mut details| {
            details["groupMode"] = mode.into();
            update(details);
        })?;
        Ok(row(role, Ok(result)))
    }

    /// Send what the reviewer found back to the workers who built it, then have the same
    /// reviewer check again, up to `MAX_SEND_BACKS` times. Returns what to tell the
    /// coordinating model, or `None` when the reviewer gave no verdict and its text stands.
    fn review_loop(&self, tasks: &[PlanTask], workers: &mut [Value], review: &mut Value, capture: &ReviewCapture) -> Option<String> {
        let (mut reviews, mut sent_back) = (1, 0);
        let mut open: Vec<(usize, String)> = Vec::new();
        // What went back and has not been checked yet, and what a later review confirmed fixed.
        let mut sent: Vec<(usize, String)> = Vec::new();
        let mut fixed: Vec<String> = Vec::new();
        let reviewer_id = review["subagentId"].as_str().unwrap_or_default().to_owned();
        let stop = loop {
            let verdict = capture.lock().unwrap().take();
            match &verdict {
                Some(Ok(Verdict::SendBack(problems))) => {
                    fixed.extend(review::settle(&mut sent, Some(problems)).into_iter().map(|(t, p)| fixed_line(tasks, t, &p)));
                    open = problems.iter().map(|p| (p.task, p.text.clone())).collect();
                }
                Some(Ok(Verdict::Pass)) => {
                    fixed.extend(review::settle(&mut sent, None).into_iter().map(|(t, p)| fixed_line(tasks, t, &p)));
                    open.clear();
                }
                _ => {}
            }
            let step = next_step(verdict, sent_back, tasks.len(), true, self.check_cancel().is_err());
            let groups = match step {
                Step::Report => return None,
                Step::Accept => {
                    return Some(review_summary(Outcome::Accepted, reviews, tasks, &open, &fixed));
                }
                Step::Stop(reason) => break reason,
                Step::Fix(groups) => groups,
            };
            sent_back += 1;
            sent.clone_from(&open);
            self.manager.note_activity(&reviewer_id, &format!("Sent the work back {sent_back} time(s). Waiting for the fixes."));
            let results: Vec<(usize, Result<Value, String>)> = std::thread::scope(|scope| {
                let jobs: Vec<_> = groups
                    .iter()
                    .map(|(task, problems)| {
                        let numbered = *task;
                        let (task, problems) = (*task, problems.clone());
                        let id = workers[task - 1]["subagentId"].as_str().unwrap_or_default().to_owned();
                        let title = &tasks[task - 1].title;
                        let message = fix_message(&problems);
                        let activity = format!("Fixing the reviewer's problem: {}", bounded_to(problems[0].lines().next().unwrap_or_default(), 100));
                        let ok = workers[task - 1]["status"] == "completed" && !id.is_empty();
                        let handle = scope.spawn(move || {
                            let outcome = if ok {
                                self.resume("worker", &id, &message, activity, None).map_err(|e| e.to_string())
                            } else {
                                Err(format!("Cannot continue the worker for task {task} ({title}): it did not finish its work."))
                            };
                            (task, outcome)
                        });
                        (numbered, handle)
                    })
                    .collect();
                // A worker that panicked is not a fixed worker: it is named and stops the loop.
                jobs.into_iter()
                    .map(|(task, job)| {
                        job.join().unwrap_or_else(|_| (task, Err(format!("the worker for task {task} stopped unexpectedly"))))
                    })
                    .collect()
            });
            let mut cannot = None;
            for (task, outcome) in results {
                match outcome {
                    Ok(row) if row["status"] == "completed" => {
                        workers[task - 1] = row;
                    }
                    Ok(row) => {
                        let why = row["error"].as_str().unwrap_or("it did not finish");
                        cannot.get_or_insert(format!("the worker for task {task} ({}) could not fix it: {why}", tasks[task - 1].title));
                        workers[task - 1] = row;
                    }
                    Err(error) => {
                        cannot.get_or_insert(error);
                    }
                }
            }
            if self.check_cancel().is_err() {
                break Stop::Cancelled;
            }
            if let Some(why) = cannot {
                break Stop::CannotContinue(why);
            }
            let reports: Vec<String> = groups
                .iter()
                .map(|(task, _)| format!("Task {task} - {}:\n{}", tasks[task - 1].title, workers[task - 1]["preview"].as_str().unwrap_or_default()))
                .collect();
            let message = fit_entries(
                &format!("Round {sent_back} of {MAX_SEND_BACKS}. The workers fixed the problems you sent back. Only these tasks changed. New reports:\n\n"),
                &reports,
                "\n\nCheck each fix against your problems, and check that nothing else broke. Then call submit_review again: pass, or send_back with what is still wrong.",
            );
            let activity = format!("Checking the fixes. Sent the work back {sent_back} time(s).");
            match self.resume("reviewer", &reviewer_id, &message, activity, Some(capture.clone())) {
                Ok(row) if row["status"] == "completed" => {
                    reviews += 1;
                    *review = row;
                }
                Ok(row) => {
                    let why = row["error"].as_str().unwrap_or("it did not finish").to_owned();
                    *review = row;
                    break Stop::CannotContinue(format!("the reviewer could not check again: {why}"));
                }
                Err(_) if self.check_cancel().is_err() => break Stop::Cancelled,
                Err(error) => break Stop::CannotContinue(error.to_string()),
            }
        };
        let outcome = match stop {
            Stop::Exhausted => Outcome::Exhausted,
            Stop::Cancelled => Outcome::Other("the user stopped the workflow".into()),
            Stop::UnknownTask(n) => Outcome::Other(format!("the reviewer named task {n}, which does not exist")),
            Stop::NoVerdict(why) => Outcome::Other(format!("the reviewer gave no usable verdict ({why})")),
            Stop::CannotContinue(why) => Outcome::Other(why),
        };
        Some(review_summary(outcome, reviews, tasks, &open, &fixed))
    }
}

enum Outcome {
    Accepted,
    Exhausted,
    Other(String),
}

fn fixed_line(tasks: &[PlanTask], task: usize, problem: &str) -> String {
    format!("task {task} ({}): {}", tasks.get(task - 1).map_or("", |t| t.title.as_str()), bounded_to(problem, 160))
}

/// Fit `head`, the entries and `tail` in `TEXT_LIMIT`. Each entry gets an equal share of the room
/// that is left and is marked when cut, so a long one cannot push out the others or the tail.
fn fit_entries(head: &str, entries: &[String], tail: &str) -> String {
    let room = TEXT_LIMIT.saturating_sub(head.len() + tail.len() + 2 * entries.len() + 8);
    let share = room / entries.len().max(1);
    let body = entries.iter().map(|e| bounded_to(e, share)).collect::<Vec<_>>().join("\n\n");
    format!("{head}{body}{tail}")
}

fn fix_message(problems: &[String]) -> String {
    let list: Vec<String> = problems.iter().enumerate().map(|(n, p)| format!("{}. {p}", n + 1)).collect();
    fit_entries(
        "The reviewer checked your work and sent it back. Fix only these problems, then reply with a short report of what you changed.\n\nProblems:\n",
        &list,
        "",
    )
}

/// What the coordinating model is told. Plain, so it can be passed on to the user in a sentence or two.
fn review_summary(outcome: Outcome, reviews: usize, tasks: &[PlanTask], open: &[(usize, String)], fixed: &[String]) -> String {
    let plural = |n: usize| if n == 1 { "review" } else { "reviews" };
    let list = |items: &[String]| items.iter().map(|i| format!("- {i}")).collect::<Vec<_>>().join("\n");
    let open_list = || {
        let items: Vec<String> = open
            .iter()
            .map(|(task, text)| format!("task {task} ({}): {}", tasks.get(task - 1).map_or("", |t| t.title.as_str()), bounded_to(text, 300)))
            .collect();
        list(&items)
    };
    let mut text = match &outcome {
        Outcome::Accepted => format!("Review: accepted after {reviews} {}.", plural(reviews)),
        Outcome::Exhausted => format!(
            "Review: NOT accepted after {MAX_SEND_BACKS} rounds of sending the work back ({reviews} reviews). Open problems:\n{}",
            open_list()
        ),
        Outcome::Other(why) => format!("Review: stopped after {reviews} {}, not accepted: {why}. Open problems:\n{}", plural(reviews), open_list()),
    };
    if !fixed.is_empty() {
        text.push_str(&format!("\nFixed (a later review no longer lists them):\n{}", list(fixed)));
    }
    text.push_str("\nYou accept the result, not the user. Tell the user in a sentence or two what was built and ");
    text.push_str(if matches!(outcome, Outcome::Accepted) { "that it passed review. Do not ask them to approve it." } else { "what is still open. Do not ask them to approve it." });
    text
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
    fn built_in_roles_keep_the_parents_rights_unless_restricted() {
        for name in ["scout", "planner", "reviewer", "worker"] {
            let open = single_arguments(&object! {agent: name, task: "inspect"}).unwrap();
            assert!(open["read_only"].is_null(), "{name}");
            assert_eq!(open["role"], name);
            assert!(single_arguments(&object! {agent: name, task: "fix", mode: "coding"}).is_ok());
            let limited = object! {agent: name, task: "inspect", read_only: true};
            assert_eq!(single_arguments(&limited).unwrap()["read_only"], true);
        }
        let custom = object! {role:"personal", task:"review", read_only:true};
        assert_eq!(single_arguments(&custom).unwrap(), custom);
        assert!(single_arguments(&object! {agent:"personal", task:"review"}).is_err());
    }

    #[test]
    fn single_roles_normalize_builtins_and_reject_unknown_names() {
        let scout = single_arguments(&object! {agent: " Scout ", task: "inspect"})
            .expect("built-in role should resolve");
        assert_eq!(scout["agent"], "scout");
        assert_eq!(scout["role"], "scout");

        let worker = single_arguments(&object! {agent: " WORKER ", task: "change"})
            .expect("built-in role should resolve");
        assert_eq!(worker["agent"], "worker");
        assert_eq!(worker["role"], "worker");
        assert!(single_arguments(&object! {agent: "reviewr", task: "inspect"}).is_err());

        // Parent custom-mode lookup has already resolved valid custom modes and
        // removed their name before this normalization step.
        let custom = object! {task: "review", read_only: true};
        assert_eq!(single_arguments(&custom).unwrap(), custom);
    }

    #[test]
    fn planner_result_validation_only_applies_to_captured_planners() {
        let ordinary: Option<PlanCapture> = None;
        assert_eq!(
            validate_planner_result(&ordinary, Ok("worker result".into())).unwrap(),
            "worker result"
        );
        let original = "worker failed";
        assert_eq!(
            validate_planner_result(&ordinary, Err(original.into()))
                .unwrap_err()
                .to_string(),
            original
        );

        let missing = Some(PlanCapture::default());
        assert!(validate_planner_result(&missing, Ok("finished".into())).is_err());

        let parsed = choice::parse_plan(&object! {
            tasks: [{title: "Inspect", task: "Read the source files."}]
        })
        .expect("valid plan should parse");
        let valid = Some(Arc::new(Mutex::new(Some(Ok(parsed)))));
        assert_eq!(
            validate_planner_result(&valid, Ok("plan submitted".into())).unwrap(),
            "plan submitted"
        );

        let invalid = Some(Arc::new(Mutex::new(Some(Err("duplicate plan".into())))));
        assert_eq!(
            validate_planner_result(&invalid, Ok("finished".into()))
                .unwrap_err()
                .to_string(),
            "duplicate plan"
        );
    }

    #[test]
    fn reviewer_receives_the_complete_plan_when_it_exceeds_display_limit() {
        let first = format!("{}first-end", "a".repeat(9 * 1024));
        let second = format!("{}second-end", "b".repeat(9 * 1024));
        let tasks = choice::parse_plan(&object! {
            tasks: [
                {title: "First", task: first.as_str()},
                {title: "Second", task: second.as_str()},
            ]
        })
        .expect("both planned task instructions are individually valid");
        let complete = render_plan(&tasks);
        assert!(complete.len() > TEXT_LIMIT);
        assert!(complete.contains("first-end"));
        assert!(complete.contains("second-end"));
        let visible = bounded(&complete);
        assert!(visible.len() <= TEXT_LIMIT);
        assert!(visible.ends_with("\n… [truncated]"));
    }

    #[test]
    fn the_review_channel_needs_an_explicit_tool_scope_and_the_summary_is_plain() {
        let mut args = crate::Args::default();
        let mut cfg = super::super::SubagentConfig::default();
        cfg.depth = 1;
        assert!(!cfg.is_workflow_reviewer(&args));
        args.tool_allowlist = true;
        args.tools.push(SUBMIT_REVIEW_TOOL.into());
        assert!(cfg.is_workflow_reviewer(&args));
        let mut tools = Value::new_array();
        cfg.apply_child_tools(&args, &mut tools).unwrap();
        cfg.apply_child_tools(&args, &mut tools).unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["function"]["name"], SUBMIT_REVIEW_TOOL);
        args.exclude_tools.push(SUBMIT_REVIEW_TOOL.into());
        assert!(!cfg.is_workflow_reviewer(&args));

        let tasks = choice::parse_plan(&object! {tasks: [{title: "Parser", task: "x"}]}).unwrap();
        let open = vec![(1, "the empty input crashes".to_owned())];
        let fixed = vec!["task 1 (Parser): a typo".to_owned()];
        let accepted = review_summary(Outcome::Accepted, 2, &tasks, &[], &fixed);
        assert!(accepted.contains("accepted after 2 reviews") && accepted.contains("a typo") && accepted.contains("Do not ask them to approve"));
        let refused = review_summary(Outcome::Exhausted, 4, &tasks, &open, &[]);
        assert!(refused.contains("NOT accepted after 3 rounds") && refused.contains("task 1 (Parser): the empty input crashes"));
        let stopped = review_summary(Outcome::Other("the worker could not be continued".into()), 1, &tasks, &open, &[]);
        assert!(stopped.contains("stopped after 1 review, not accepted") && stopped.contains("empty input"));
    }

    #[test]
    fn long_problems_and_reports_share_the_room_and_keep_the_instructions() {
        let long = "x".repeat(3 * TEXT_LIMIT);
        let problems = vec![long.clone(), "second problem".to_owned(), "third problem".to_owned()];
        let message = fix_message(&problems);
        assert!(message.len() <= TEXT_LIMIT);
        assert!(message.contains("2. second problem") && message.contains("3. third problem"));
        assert!(message.contains("[truncated]") && message.starts_with("The reviewer checked your work"));
        let reports = vec![long.clone(), "short report".to_owned()];
        let tail = "\n\nCall submit_review again.";
        let message = fit_entries("Head:\n", &reports, tail);
        assert!(message.len() <= TEXT_LIMIT && message.ends_with(tail) && message.contains("short report"));
    }

    #[test]
    fn an_extension_tool_named_submit_review_stops_the_workflow() {
        let mut args = crate::Args::default();
        let mut cfg = super::super::SubagentConfig::default();
        cfg.depth = 1;
        args.tool_allowlist = true;
        args.tools.push(SUBMIT_REVIEW_TOOL.into());
        let mut tools = Value::new_array();
        tools.push(object! {type: "function", function: {name: SUBMIT_REVIEW_TOOL, description: "mine", parameters: {type: "object"}}}).unwrap();
        assert!(cfg.apply_child_tools(&args, &mut tools).is_err());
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
