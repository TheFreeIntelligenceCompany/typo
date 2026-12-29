//! The reviewer's local result tool, `submit_review`, and the rules of the review loop.
//! The verdict only ever comes from this tool, never from the reviewer's prose.
use super::workflow::TEXT_LIMIT;
use json::{JsonValue as Value, object};
use std::sync::{Arc, Mutex};

pub(crate) const SUBMIT_REVIEW_TOOL: &str = "submit_review";
pub(super) const MAX_PROBLEMS: usize = 8;
/// How many times the work may go back to its workers.
pub(super) const MAX_SEND_BACKS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Problem {
    /// The number of the worker task, counted from 1.
    pub task: usize,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Verdict {
    Pass,
    SendBack(Vec<Problem>),
}

/// Passed only to the reviewer. `Err` holds why the submission cannot be used.
pub(super) type ReviewCapture = Arc<Mutex<Option<Result<Verdict, String>>>>;

pub(crate) fn definition() -> Value {
    object! {
        type: "function",
        function: {
            name: SUBMIT_REVIEW_TOOL,
            description: "Give your verdict, once. pass: the work is right. send_back: 1 to 8 problems, each with the number of the worker task it belongs to and a clear description. Then finish.",
            parameters: {
                type: "object",
                properties: {
                    verdict: { type: "string", enum: ["pass", "send_back"] },
                    problems: {
                        type: "array",
                        minItems: 1,
                        maxItems: MAX_PROBLEMS,
                        items: {
                            type: "object",
                            properties: {
                                task: { type: "integer", minimum: 1 },
                                problem: { type: "string" },
                            },
                            required: ["task", "problem"],
                            additionalProperties: false,
                        },
                    },
                },
                required: ["verdict"],
                additionalProperties: false,
            },
        },
    }
}

pub(crate) fn parse_review(args: &Value) -> Result<Verdict, String> {
    let problems = &args["problems"];
    match args["verdict"].as_str() {
        Some("pass") => {
            if problems.is_null() || problems.is_empty() {
                Ok(Verdict::Pass)
            } else {
                Err("A pass has no problems. Use send_back to list them.".into())
            }
        }
        Some("send_back") => {
            if !problems.is_array() || problems.is_empty() {
                return Err("send_back needs 1 to 8 problems".into());
            }
            if problems.len() > MAX_PROBLEMS {
                return Err(format!("send_back takes at most {MAX_PROBLEMS} problems; merge some (got {})", problems.len()));
            }
            let mut out = Vec::with_capacity(problems.len());
            for (i, item) in problems.members().enumerate() {
                let task = item["task"].as_u64().filter(|n| *n >= 1);
                let text = item["problem"].as_str().map(str::trim).unwrap_or("");
                let Some(task) = task else {
                    return Err(format!("Problem {} needs the task number, counted from 1", i + 1));
                };
                if text.is_empty() || text.len() > TEXT_LIMIT {
                    return Err(format!("Problem {} needs a description of up to 16 KiB", i + 1));
                }
                out.push(Problem { task: task as usize, text: text.to_owned() });
            }
            Ok(Verdict::SendBack(out))
        }
        _ => Err("verdict must be pass or send_back".into()),
    }
}

/// Run by the reviewer's own tool call. The verdict travels in `details`.
pub(crate) fn execute(args: &Value) -> Result<Value, crate::Error> {
    let verdict = parse_review(args)?;
    let text = match &verdict {
        Verdict::Pass => "Verdict recorded: pass. Finish with a one-line summary.".to_owned(),
        Verdict::SendBack(problems) => format!(
            "Verdict recorded: send_back, {} problem(s). Finish with a one-line summary.",
            problems.len()
        ),
    };
    Ok(object! {
        content: [object! { "type": "text", "text": text.as_str() }],
        details: args.clone(),
    })
}

pub(super) fn observe_review(capture: &Option<ReviewCapture>, event: &Value) {
    let Some(capture) = capture else { return };
    if event["toolName"] != SUBMIT_REVIEW_TOOL
        || event["isError"] != false
        || event["result"]["isError"] == true
    {
        return;
    }
    let mut submitted = capture.lock().unwrap();
    *submitted = Some(if submitted.is_some() {
        Err("The reviewer gave more than one verdict.".into())
    } else {
        parse_review(&event["result"]["details"])
    });
}

/// Settle what was sent back against the next verdict: a problem counts as fixed only when
/// that verdict no longer lists its task (or passes). Returns the fixed ones. The rest are
/// dropped from `sent`, since the verdict lists them again.
pub(super) fn settle(sent: &mut Vec<(usize, String)>, next: Option<&[Problem]>) -> Vec<(usize, String)> {
    let all = std::mem::take(sent);
    all.into_iter()
        .filter(|(task, _)| next.is_none_or(|ps| !ps.iter().any(|p| p.task == *task)))
        .collect()
}

/// Why the loop ended without accepting the work.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Stop {
    Cancelled,
    /// After a send-back the reviewer gave no usable verdict.
    NoVerdict(String),
    /// A problem names a task that does not exist.
    UnknownTask(usize),
    /// Sent back the most times allowed and still not right.
    Exhausted,
    /// An agent could not be continued, or did not finish. The loop says so and stops.
    CannotContinue(String),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// The work is accepted.
    Accept,
    /// Return the reviewer's text as it is: nothing to loop on.
    Report,
    /// Send these problems to the workers, in task order: (task number, problems).
    Fix(Vec<(usize, Vec<String>)>),
    Stop(Stop),
}

/// What to do after a review. `sent_back` is how many times the work already went back.
/// `verdict` is what the reviewer submitted this round, if anything.
pub(super) fn next_step(
    verdict: Option<Result<Verdict, String>>,
    sent_back: usize,
    tasks: usize,
    can_edit: bool,
    cancelled: bool,
) -> Step {
    if cancelled {
        return Step::Stop(Stop::Cancelled);
    }
    if !can_edit {
        return Step::Report;
    }
    let verdict = match verdict {
        Some(Ok(verdict)) => verdict,
        // Without a first verdict this is today's one-shot review.
        None if sent_back == 0 => return Step::Report,
        Some(Err(_)) if sent_back == 0 => return Step::Report,
        None => return Step::Stop(Stop::NoVerdict("it did not call submit_review".into())),
        Some(Err(why)) => return Step::Stop(Stop::NoVerdict(why)),
    };
    let Verdict::SendBack(problems) = verdict else {
        return Step::Accept;
    };
    if let Some(bad) = problems.iter().find(|p| p.task > tasks) {
        return Step::Stop(Stop::UnknownTask(bad.task));
    }
    if sent_back >= MAX_SEND_BACKS {
        return Step::Stop(Stop::Exhausted);
    }
    let mut grouped: Vec<(usize, Vec<String>)> = Vec::new();
    for problem in problems {
        match grouped.iter_mut().find(|(task, _)| *task == problem.task) {
            Some((_, list)) => list.push(problem.text),
            None => grouped.push((problem.task, vec![problem.text])),
        }
    }
    grouped.sort_by_key(|(task, _)| *task);
    Step::Fix(grouped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::array;

    fn send(tasks: &[(usize, &str)]) -> Option<Result<Verdict, String>> {
        Some(Ok(Verdict::SendBack(
            tasks.iter().map(|(task, text)| Problem { task: *task, text: (*text).into() }).collect(),
        )))
    }

    #[test]
    fn a_verdict_is_a_pass_or_one_to_eight_problems() {
        assert_eq!(parse_review(&object! {verdict: "pass"}), Ok(Verdict::Pass));
        assert!(parse_review(&object! {verdict: "pass", problems: [{task: 1, problem: "x"}]}).is_err());
        assert!(parse_review(&object! {verdict: "send_back"}).is_err());
        assert!(parse_review(&object! {verdict: "send_back", problems: []}).is_err());
        assert!(parse_review(&object! {verdict: "maybe"}).is_err());
        assert!(parse_review(&object! {}).is_err());
        let ok = parse_review(&object! {verdict: "send_back", problems: [{task: 2, problem: " wrong "}]});
        assert_eq!(ok, Ok(Verdict::SendBack(vec![Problem { task: 2, text: "wrong".into() }])));
        let nine: Vec<Value> = (1..=9).map(|n| object! {task: n, problem: "p"}).collect();
        assert!(parse_review(&object! {verdict: "send_back", problems: nine.clone()}).is_err());
        assert!(parse_review(&object! {verdict: "send_back", problems: nine[..8].to_vec()}).is_ok());
        assert!(parse_review(&object! {verdict: "send_back", problems: [{task: 0, problem: "p"}]}).is_err());
        assert!(parse_review(&object! {verdict: "send_back", problems: [{task: "1", problem: "p"}]}).is_err());
        assert!(parse_review(&object! {verdict: "send_back", problems: [{task: 1, problem: "  "}]}).is_err());
        assert!(parse_review(&object! {verdict: "send_back", problems: [{task: 1, problem: "x".repeat(TEXT_LIMIT + 1)}]}).is_err());
    }

    #[test]
    fn the_tool_runs_and_the_capture_keeps_only_one_verdict() {
        let args = object! {verdict: "send_back", problems: [{task: 1, problem: "p"}]};
        let result = execute(&args).unwrap();
        assert!(execute(&object! {verdict: "send_back"}).is_err());
        let event = object! {toolName: SUBMIT_REVIEW_TOOL, isError: false, result: result};
        let capture: Option<ReviewCapture> = Some(Default::default());
        observe_review(&capture, &object! {toolName: "read", isError: false});
        assert!(capture.as_ref().unwrap().lock().unwrap().is_none());
        observe_review(&capture, &event);
        assert!(matches!(&*capture.as_ref().unwrap().lock().unwrap(), Some(Ok(Verdict::SendBack(_)))));
        observe_review(&capture, &event);
        assert!(matches!(&*capture.as_ref().unwrap().lock().unwrap(), Some(Err(_))));
        observe_review(&None, &event);
        assert_eq!(definition()["function"]["parameters"]["properties"]["problems"]["maxItems"], 8);
        let _ = array![];
    }

    #[test]
    fn a_problem_is_fixed_only_when_the_next_verdict_no_longer_lists_its_task() {
        let still = [Problem { task: 2, text: "again".into() }];
        let mut sent = vec![(1, "a".to_owned()), (2, "b".to_owned())];
        assert_eq!(settle(&mut sent, Some(&still)), vec![(1, "a".to_owned())]);
        assert!(sent.is_empty(), "what is listed again is not also kept as sent");
        let mut sent = vec![(1, "a".to_owned()), (2, "b".to_owned())];
        assert_eq!(settle(&mut sent, None).len(), 2, "a pass fixes all");
    }

    #[test]
    fn a_pass_accepts() {
        assert_eq!(next_step(Some(Ok(Verdict::Pass)), 0, 2, true, false), Step::Accept);
        assert_eq!(next_step(Some(Ok(Verdict::Pass)), 3, 2, true, false), Step::Accept);
    }

    #[test]
    fn problems_go_to_the_worker_they_name_and_only_to_it() {
        let step = next_step(send(&[(2, "b1"), (1, "a"), (2, "b2")]), 0, 3, true, false);
        assert_eq!(step, Step::Fix(vec![(1, vec!["a".into()]), (2, vec!["b1".into(), "b2".into()])]));
    }

    #[test]
    fn the_work_goes_back_three_times_at_most() {
        for sent in 0..MAX_SEND_BACKS {
            assert!(matches!(next_step(send(&[(1, "x")]), sent, 1, true, false), Step::Fix(_)), "{sent}");
        }
        assert_eq!(next_step(send(&[(1, "x")]), MAX_SEND_BACKS, 1, true, false), Step::Stop(Stop::Exhausted));
    }

    #[test]
    fn an_unknown_worker_number_stops_the_loop() {
        assert_eq!(next_step(send(&[(1, "x"), (4, "y")]), 0, 3, true, false), Step::Stop(Stop::UnknownTask(4)));
    }

    #[test]
    fn no_verdict_keeps_the_one_shot_review_but_stops_a_running_loop() {
        assert_eq!(next_step(None, 0, 2, true, false), Step::Report);
        assert_eq!(next_step(Some(Err("two".into())), 0, 2, true, false), Step::Report);
        assert!(matches!(next_step(None, 1, 2, true, false), Step::Stop(Stop::NoVerdict(_))));
        assert_eq!(next_step(Some(Err("two".into())), 2, 2, true, false), Step::Stop(Stop::NoVerdict("two".into())));
    }

    #[test]
    fn a_read_only_workflow_does_not_loop() {
        assert_eq!(next_step(send(&[(1, "x")]), 0, 1, false, false), Step::Report);
        assert_eq!(next_step(Some(Ok(Verdict::Pass)), 0, 1, false, false), Step::Report);
    }

    #[test]
    fn a_cancel_between_rounds_stops_before_anything_else() {
        assert_eq!(next_step(send(&[(1, "x")]), 1, 1, true, true), Step::Stop(Stop::Cancelled));
        assert_eq!(next_step(Some(Ok(Verdict::Pass)), 1, 1, true, true), Step::Stop(Stop::Cancelled));
    }
}
