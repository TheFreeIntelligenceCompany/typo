//! FreePi choice prompts and structured subagent plans. Answers stay in the tool result.
use crate::{
    Error, freepi,
    session_list::clean,
    session_picker,
    terminal::{Key, Mode, Terminal},
};
use json::{JsonValue as Value, object};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use unicode_width::UnicodeWidthStr;

pub const ASK_USER_TOOL: &str = "ask_user";
pub const SUBMIT_PLAN_TOOL: &str = "submit_plan";
/// What the model sees when the user cannot or does not answer.
pub const CHOICE_NO_ANSWER: &str = "No answer; decide yourself and state your pick in one line.";
pub const CHOICE_LIMIT_TEXT: &str = "Ask limit reached; decide yourself.";
const AGENT_DECIDES: &str = "Let the agent decide";
const SOMETHING_ELSE: &str = "Something else (type it)";
const COMPARE: &str = "Compare pros and cons";
pub const CHOICE_COMPARE_TEXT: &str = "The user asked to compare the options. Explain the pros and cons of each option briefly as visible text, then call ask_user again with the same options.";
const OTHER_MAX_CHARS: usize = 500;
const MAX_PER_SESSION: usize = 10;
const MAX_QUESTIONS_PER_SESSION: usize = 5; // open questions (no options) have their own limit
const ANSWER_MAX_CHARS: usize = 2000;
/// Mirrors `MAX_PARALLEL` in subagents.ts: a plan never exceeds 8 tasks.
pub const MAX_PLAN_TASKS: usize = 8;
/// Appended to the system prompt only while `ask_user` is enabled.
/// Mirrors `CHOICE_RULES` in choice-tool.ts.
pub const CHOICE_RULES: &str = "\
- Before choosing a library, service, language or other tool that the request and
  existing code do not already settle, you must call ask_user. Give the best two
  options (three or four only for a genuinely wider choice) with pros, cons and
  best_for, pass your recommendation, fill `why` with one sentence on why your
  recommendation beats the others, and fill `would_ask`: `ask` if you would have
  asked the user even without this rule, `pick` if you would have just picked your
  recommendation.
- When an answer would change what you do and you cannot find it in the request or the
  code, call ask_user with just a question. Do not ask for permission to continue or to
  confirm what you already know.
- Wait for the answer before continuing. Do not ask about trivia such as names,
  formatting or file layout, or twice on the same topic. If there is no answer, pick
  yourself and say what you picked.";

/// `FREEPI_NO_CHOICE` and the config switch always win; otherwise
/// `FREEPI_CHOICE=1` or the server's treatment arm turns it on.
/// Mirrors `choiceEnabled` in choice-tool.ts.
pub(crate) fn enabled() -> bool {
    if std::env::var("FREEPI_NO_CHOICE")
        .ok()
        .is_some_and(|v| v.trim() == "1")
    {
        return false;
    }
    if !choice_prompts_config_on() {
        return false;
    }
    std::env::var("FREEPI_CHOICE")
        .ok()
        .is_some_and(|v| v.trim() == "1")
        || choice_arm().as_deref() == Some("treatment")
}

/// The server-assigned choice-prompts arm, or None when /me did not send one
/// (absent = control, same as the FreePi CLI).
fn choice_arm() -> Option<String> {
    let st = freepi::state().lock().ok()?;
    st.latest_me.as_ref()?.raw["choice_prompts_arm"]
        .as_str()
        .map(str::to_owned)
}

/// Off-switch parity with `readChoicePrompts` (`~/.free-pi/config.json`):
/// only an owner-set `{"choicePrompts":false}` turns it off; the reader fails
/// open so a broken file can never silently disable prompts.
fn choice_prompts_config_on() -> bool {
    let Some(path) = freepi::credentials::legacy_freepi_agent_dir()
        .and_then(|dir| dir.parent().map(|p| p.join("config.json")))
    else {
        return true;
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return true;
    };
    let Ok(parsed) = json::parse(&text) else {
        return true;
    };
    parsed["choicePrompts"].as_bool() != Some(false)
}

/// OpenAI function-calling tool definitions for `ask_user` and `submit_plan`.
pub(crate) fn definitions() -> Vec<Value> {
    vec![
        object! {
            type: "function",
            function: {
                name: ASK_USER_TOOL,
                description: "Ask the user something. With options: pick between them when the request and existing code do not already settle a choice of library, service, language or tool; prefer the best two options with pros, cons and best_for for each (shown side by side), and 3 or 4 only for a wider choice. With no options: ask an open question when the answer would change what you do and you cannot find it in the request or code. For a choice, also pass why (one sentence: why your recommendation beats the others) and would_ask (ask or pick: whether you would have asked unprompted); the user never sees them. Returns the user's answer or choice, or says to decide yourself.",
                parameters: {
                    type: "object",
                    properties: {
                        question: { type: "string", minLength: 1, maxLength: 200 },
                        options: {
                            type: "array",
                            maxItems: 4,
                            items: {
                                type: "object",
                                properties: {
                                    id: { type: "string", minLength: 1, maxLength: 40 },
                                    label: { type: "string", minLength: 1, maxLength: 40 },
                                    note: { type: "string", maxLength: 120 },
                                    pros: { type: "array", maxItems: 4, items: { type: "string", minLength: 1, maxLength: 100 } },
                                    cons: { type: "array", maxItems: 4, items: { type: "string", minLength: 1, maxLength: 100 } },
                                    best_for: { type: "string", maxLength: 120 },
                                },
                                required: ["label"],
                            },
                        },
                        context: { type: "string", maxLength: 300 },
                        recommended: { type: "integer", minimum: 0, maximum: 3 },
                        why: { type: "string", maxLength: 200 },
                        would_ask: { type: "string", enum: ["ask", "pick"] },
                    },
                    required: ["question"],
                },
            },
        },
        plan_definition("Submit the plan as 1 to 8 independent tasks for parallel workers. Call once, when done."),
    ]
}

/// The hosted tool and the coordinator's local result channel take the same plan.
pub(crate) fn plan_definition(description: &str) -> Value {
    object! {
        type: "function",
        function: {
            name: SUBMIT_PLAN_TOOL,
            description: description,
            parameters: {
                type: "object",
                properties: {
                    tasks: {
                        type: "array",
                        minItems: 1,
                        maxItems: MAX_PLAN_TASKS,
                        items: {
                            type: "object",
                            properties: {
                                title: { type: "string" },
                                task: { type: "string" },
                            },
                            required: ["title", "task"],
                        },
                    },
                },
                required: ["tasks"],
            },
        },
    }
}

/// Execute a FreePi choice/plan tool. `interactive` is true only when an
/// interactive terminal prompt is available; headless calls never prompt and
/// never approve implicitly.
pub(crate) fn execute(name: &str, args: &Value, interactive: bool) -> Result<Value, Error> {
    match name {
        ASK_USER_TOOL => ask_user(args, interactive),
        SUBMIT_PLAN_TOOL => submit_plan(args),
        _ => Err(format!("Unknown FreePi tool: {name}").into()),
    }
}

fn text(t: &str, details: Value) -> Value {
    object! {
        content: [object! { "type": "text", text: t }],
        details: details,
    }
}

// ---------------------------------------------------------------------------
// Per-session caps and telemetry counters (ported from choice-tool.ts)
// ---------------------------------------------------------------------------

/// Per-session ask caps. Freepi persists these into the session file
/// (`free-pi-choice-caps` entries); Typo keeps them in memory keyed by the
/// FreePi logical session id, so a resumed process starts fresh.
#[derive(Default)]
struct Caps {
    shown: u64,
    sets: HashSet<String>,
    asked: u64,
    questions: HashSet<String>,
}

static CAPS: LazyLock<Mutex<HashMap<String, Caps>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn caps_key() -> String {
    freepi::state()
        .lock()
        .map(|s| s.session_id.clone())
        .unwrap_or_default()
}

/// Claim a prompt slot before any UI is shown, so parallel asks in one turn
/// are capped too. Returns the suppression reason when the call is refused.
fn claim_caps(set_key: &str, open: bool) -> Option<&'static str> {
    let mut all = CAPS.lock().ok()?;
    let caps = all.entry(caps_key()).or_default();
    let (count, limit, seen) = if open {
        (
            &mut caps.asked,
            MAX_QUESTIONS_PER_SESSION as u64,
            &mut caps.questions,
        )
    } else {
        (&mut caps.shown, MAX_PER_SESSION as u64, &mut caps.sets)
    };
    if seen.contains(set_key) {
        return Some("repeat");
    }
    if *count >= limit {
        return Some("capped_session");
    }
    *count += 1;
    seen.insert(set_key.to_owned());
    None
}

/// A "compare" outcome frees the slot so the re-ask is not a repeat and the
/// pair counts as one ask.
fn release_caps(set_key: &str, open: bool) {
    if let Ok(mut all) = CAPS.lock()
        && let Some(caps) = all.get_mut(&caps_key())
    {
        if open {
            caps.asked = caps.asked.saturating_sub(1);
            caps.questions.remove(set_key);
        } else {
            caps.shown = caps.shown.saturating_sub(1);
            caps.sets.remove(set_key);
        }
    }
}

fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

struct OptionSpec {
    id: String,
    label: String,
    note: Option<String>,
    pros: Vec<String>,
    cons: Vec<String>,
    best_for: Option<String>,
}

fn string_list(v: &Value, max_items: usize, max_chars: usize) -> Vec<String> {
    v.members()
        .filter_map(|s| s.as_str())
        .take(max_items)
        .map(|s| clean(s).trim().chars().take(max_chars).collect())
        .filter(|s: &String| !s.is_empty())
        .collect()
}

/// Validate and sanitize `args["options"]` (ported from choice-tool.ts). An
/// absent or empty array means an open question. Labels are control-cleaned
/// and trimmed for display; duplicates and the reserved rows are rejected
/// case-insensitively, ids must be distinct.
fn parse_options(args: &Value) -> Result<Vec<OptionSpec>, Error> {
    let raw = &args["options"];
    if !raw.is_array() {
        return Ok(Vec::new());
    }
    let count = raw.len();
    if count == 1 {
        return Err("ask_user takes either no options (an open question) or 2 to 4 options. Add a second option, or omit options to ask a free-text question.".into());
    }
    if count > 4 {
        return Err(format!("ask_user takes at most 4 options (got {count}).").into());
    }
    let mut options = Vec::with_capacity(count);
    for (i, o) in raw.members().enumerate() {
        let label: String = clean(o["label"].as_str().unwrap_or(""))
            .trim()
            .chars()
            .take(40)
            .collect();
        if label.is_empty() {
            return Err("ask_user options need non-empty labels.".into());
        }
        let id = o["id"]
            .as_str()
            .map(|s| clean(s).trim().chars().take(40).collect::<String>())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("opt{}", i + 1));
        let note = o["note"]
            .as_str()
            .map(|s| clean(s).trim().chars().take(120).collect::<String>())
            .filter(|s| !s.is_empty());
        let best_for = o["best_for"]
            .as_str()
            .map(|s| clean(s).trim().chars().take(120).collect::<String>())
            .filter(|s| !s.is_empty());
        options.push(OptionSpec {
            id,
            label,
            note,
            pros: string_list(&o["pros"], 4, 100),
            cons: string_list(&o["cons"], 4, 100),
            best_for,
        });
    }
    let labels: HashSet<String> = options.iter().map(|o| norm(&o.label)).collect();
    if labels.len() != options.len()
        || [AGENT_DECIDES, SOMETHING_ELSE, COMPARE]
            .iter()
            .any(|r| labels.contains(&norm(r)))
    {
        return Err(format!(
            "ask_user options must have distinct labels (case-insensitive) and none may be \"{AGENT_DECIDES}\", \"{SOMETHING_ELSE}\" or \"{COMPARE}\". Fix the labels and call again."
        ).into());
    }
    let ids: HashSet<&str> = options.iter().map(|o| o.id.as_str()).collect();
    if ids.len() != options.len() {
        return Err("ask_user option ids must be distinct. Fix them or omit the ids.".into());
    }
    Ok(options)
}

/// Fisher-Yates over canonical indexes; display_order[i] = canonical index
/// shown at position i. `getrandom` backs the shuffle (no rand dependency).
fn shuffled_order(len: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..len).collect();
    for i in (1..order.len()).rev() {
        let mut buf = [0u8; 8];
        let j = if getrandom::getrandom(&mut buf).is_ok() {
            (u64::from_le_bytes(buf) % (i as u64 + 1)) as usize
        } else {
            i
        };
        order.swap(i, j);
    }
    order
}

/// One dialog at a time: parallel asks in a single response would open
/// competing dialogs, the second replacing the first.
static DIALOG: Mutex<()> = Mutex::new(());

/// The selector with the shuffled options followed by the escape rows.
/// `cut_default` keeps the safe row (the agent decides) selected whenever the
/// message gets cut on a short terminal — an unseen question is never
/// implicitly approved.
fn select_option(
    question: &str,
    context: &str,
    options: &[OptionSpec],
    display_order: &[usize],
) -> Result<Option<String>, Error> {
    let mut message = clean(context).trim().to_owned();
    let mut lines = Vec::new();
    for &i in display_order {
        let o = &options[i];
        let mut line = format!("  {}", o.label);
        if let Some(ref note) = o.note {
            line.push_str(&format!(": {note}"));
        }
        lines.push(line);
        for pro in &o.pros {
            lines.push(format!("    + {pro}"));
        }
        for con in &o.cons {
            lines.push(format!("    - {con}"));
        }
        if let Some(ref best_for) = o.best_for {
            lines.push(format!("    best for: {best_for}"));
        }
    }
    if !lines.is_empty() {
        if !message.is_empty() {
            message.push_str("\n\n");
        }
        message.push_str(&lines.join("\n"));
    }
    let mut rows: Vec<String> = display_order
        .iter()
        .map(|&i| options[i].label.clone())
        .collect();
    for extra in [SOMETHING_ELSE, COMPARE, AGENT_DECIDES] {
        rows.push(extra.to_owned());
    }
    let decide_index = rows.len() - 1;
    let refs: Vec<&str> = rows.iter().map(String::as_str).collect();
    session_picker::select_dialog_with_message(
        question,
        if message.is_empty() {
            None
        } else {
            Some(message.as_str())
        },
        &refs,
        Some(decide_index),
        false,
    )
}

/// A one-line answer under the question, mirroring the selector's look.
/// Returns the trimmed value or `None` on Esc.
fn ask_free_text(question: &str, context: &str) -> Result<Option<String>, Error> {
    let mut term = Terminal::open(Mode::Selector)?;
    let w = term.width.max(20).saturating_sub(1);
    let mut head: Vec<session_picker::HeadRow> = vec![
        (
            crate::canvas::bold_accent,
            format!(" {}", session_picker::clipped_ellipsis(question, w)),
        ),
        (session_picker::plain, String::new()),
    ];
    if !context.is_empty() {
        head.insert(
            1,
            (
                crate::canvas::muted,
                format!(" {}", session_picker::clipped_ellipsis(context, w)),
            ),
        );
    }
    let enter = term.key_label(Key::Enter, "Enter").to_owned();
    let esc = term.key_label(Key::Cancel, "Esc").to_owned();
    let mut hint = format!(" {enter} to send · {esc} to skip");
    if hint.width() > w {
        hint = format!(" {enter} send · {esc} skip");
    }
    let hint = crate::canvas::muted(&session_picker::clipped_ellipsis(&hint, w));
    session_picker::line_input(&mut term, &head, "> ", &hint, "", true)
}

fn ask_user(args: &Value, interactive: bool) -> Result<Value, Error> {
    let question_raw = args["question"]
        .as_str()
        .ok_or("ask_user requires a string `question`")?;
    if question_raw.trim().is_empty() {
        return Err("ask_user requires a non-empty `question`".into());
    }
    let question = clean(question_raw)
        .trim()
        .chars()
        .take(200)
        .collect::<String>();
    let context = args["context"]
        .as_str()
        .map(|s| clean(s).trim().chars().take(300).collect::<String>())
        .unwrap_or_default();
    let options = parse_options(args)?;
    let open = options.is_empty();

    if !interactive {
        return Ok(text(CHOICE_NO_ANSWER, object! { suppressed: "headless" }));
    }

    let set_key = if open {
        norm(&question)
    } else {
        let mut keys: Vec<String> = options.iter().map(|o| norm(&o.label)).collect();
        keys.sort();
        keys.join("\u{0}")
    };
    if let Some(reason) = claim_caps(&set_key, open) {
        return Ok(text(CHOICE_LIMIT_TEXT, object! { suppressed: reason }));
    }

    let display_order = shuffled_order(options.len());

    let mut picked: Option<String> = None;
    let mut typed: Option<String> = None;
    let mut threw = false;
    {
        // Serialize dialogs so parallel asks in one turn cannot compete.
        let _dialog = DIALOG.lock().ok();
        // No timeout: the agent waits for the user. Esc ends the prompt.
        if open {
            match ask_free_text(&question, &context) {
                Ok(v) => typed = v,
                Err(_) => threw = true,
            }
        } else {
            match select_option(&question, &context, &options, &display_order) {
                Ok(v) => picked = v,
                Err(_) => threw = true,
            }
            if picked.as_deref() == Some(SOMETHING_ELSE) {
                match ask_free_text(&question, "") {
                    Ok(v) => typed = v,
                    Err(_) => threw = true,
                }
            }
        }
    }

    let typed = typed
        .map(|t| {
            t.trim()
                .chars()
                .take(if open {
                    ANSWER_MAX_CHARS
                } else {
                    OTHER_MAX_CHARS
                })
                .collect::<String>()
        })
        .filter(|t| !t.is_empty());

    let (outcome, chosen_index): (&str, Option<usize>) = if threw {
        ("cancel_ambiguous", None)
    } else if open {
        if typed.is_some() {
            ("answered", None)
        } else {
            ("aborted", None)
        }
    } else {
        match picked.as_deref() {
            Some(AGENT_DECIDES) => ("delegated", None),
            Some(COMPARE) => ("compare", None),
            Some(SOMETHING_ELSE) => {
                if typed.is_some() {
                    ("other", None)
                } else {
                    ("aborted", None)
                }
            }
            Some(label) => match options.iter().position(|o| o.label == label) {
                Some(i) => ("chosen", Some(i)),
                None => ("cancel_ambiguous", None),
            },
            None => ("aborted", None),
        }
    };
    if outcome == "compare" {
        release_caps(&set_key, open);
    }

    let mut event = object! {outcome:outcome};
    if let Some(index) = chosen_index {
        event["id"] = options[index].id.as_str().into();
        event["chosen_index"] = index.into();
    }
    Ok(text(
        &reply_text(
            outcome,
            chosen_index.map(|i| options[i].label.as_str()),
            typed.as_deref(),
        ),
        event,
    ))
}

/// What the model sees for each outcome (ported from choice-tool.ts).
fn reply_text(outcome: &str, chosen_label: Option<&str>, typed: Option<&str>) -> String {
    if outcome == "compare" {
        CHOICE_COMPARE_TEXT.to_owned()
    } else if outcome == "other" || outcome == "answered" {
        format!("User replied: {}", typed.unwrap_or_default())
    } else if let Some(label) = chosen_label {
        format!("User chose: {label}")
    } else {
        CHOICE_NO_ANSWER.to_owned()
    }
}

// ---------------------------------------------------------------------------
// submit_plan
// ---------------------------------------------------------------------------

/// One planner task: a short title plus the self-contained instruction.
pub(crate) struct PlanTask {
    pub title: String,
    pub task: String,
}

/// Ported `parsePlan`: 1 to `MAX_PLAN_TASKS` entries, each with a non-empty
/// title and task (trimmed).
pub(crate) fn parse_plan(args: &Value) -> Result<Vec<PlanTask>, Error> {
    let tasks = &args["tasks"];
    if !tasks.is_array() || tasks.is_empty() {
        return Err("submit_plan needs a non-empty tasks array".into());
    }
    if tasks.len() > MAX_PLAN_TASKS {
        return Err(format!(
            "A plan has at most {MAX_PLAN_TASKS} tasks; merge some (got {})",
            tasks.len()
        )
        .into());
    }
    let mut out = Vec::with_capacity(tasks.len());
    for (i, t) in tasks.members().enumerate() {
        let title = t["title"].as_str().map(str::trim).unwrap_or("");
        let task = t["task"].as_str().map(str::trim).unwrap_or("");
        if title.is_empty() || task.is_empty() {
            return Err(format!("Task {} needs a non-empty title and task", i + 1).into());
        }
        out.push(PlanTask {
            title: title.to_owned(),
            task: task.to_owned(),
        });
    }
    Ok(out)
}

fn submit_plan(args: &Value) -> Result<Value, Error> {
    let tasks = parse_plan(args)?;
    let items: Vec<Value> = tasks
        .iter()
        .map(|t| object! { title: t.title.as_str(), task: t.task.as_str() })
        .collect();
    Ok(text(
        &format!(
            "Plan recorded ({} tasks). Finish with a one-line summary.",
            tasks.len()
        ),
        object! { tasks: items },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &str) -> Value {
        json::parse(v).unwrap()
    }

    #[test]
    fn definitions_use_the_real_tool_names() {
        let defs = definitions();
        let names: Vec<&str> = defs
            .iter()
            .filter_map(|d| d["function"]["name"].as_str())
            .collect();
        assert_eq!(names, vec!["ask_user", "submit_plan"]);
        let ask = &defs[0]["function"]["parameters"];
        assert!(ask["required"].members().any(|r| r == "question"));
        assert_eq!(ask["properties"]["options"]["maxItems"], 4);
        let plan = &defs[1]["function"]["parameters"];
        assert_eq!(plan["properties"]["tasks"]["maxItems"], MAX_PLAN_TASKS);
        assert!(plan["required"].members().any(|r| r == "tasks"));
    }

    #[test]
    fn headless_never_prompts_and_suppresses() {
        for v in [
            r#"{"question":"Pick one?","options":[{"label":"A"},{"label":"B"}]}"#,
            r#"{"question":"What name?"}"#,
        ] {
            let out = execute(ASK_USER_TOOL, &args(v), false).unwrap();
            assert_eq!(out["content"][0]["type"], "text");
            assert_eq!(out["content"][0]["text"], CHOICE_NO_ANSWER);
            assert_eq!(out["details"]["suppressed"], "headless");
        }
    }

    #[test]
    fn option_errors_match_freepi() {
        let one = execute(
            ASK_USER_TOOL,
            &args(r#"{"question":"Q","options":[{"label":"Only"}]}"#),
            false,
        );
        assert!(one.unwrap_err().to_string().contains("2 to 4 options"));

        let dup = execute(
            ASK_USER_TOOL,
            &args(r#"{"question":"Q","options":[{"label":" A  B"},{"label":"a b"}]}"#),
            false,
        );
        assert!(dup.unwrap_err().to_string().contains("distinct labels"));

        for reserved in [AGENT_DECIDES, SOMETHING_ELSE, COMPARE] {
            let v = format!(
                r#"{{"question":"Q","options":[{{"label":{reserved:?}}},{{"label":"Other"}}]}}"#
            );
            assert!(
                execute(ASK_USER_TOOL, &json::parse(&v).unwrap(), false)
                    .unwrap_err()
                    .to_string()
                    .contains("distinct labels")
            );
        }

        let ids = execute(
            ASK_USER_TOOL,
            &args(r#"{"question":"Q","options":[{"id":"x","label":"A"},{"id":"x","label":"B"}]}"#),
            false,
        );
        assert!(ids.unwrap_err().to_string().contains("distinct"));
    }

    #[test]
    fn options_are_sanitized_for_the_terminal() {
        let opts = parse_options(
            &args(r#"{"options":[{"label":" A\u0007B "},{"label":"C","note":"n","pros":["+x","  "]},{"label":"D","best_for":"fast"}]}"#),
        )
        .unwrap();
        assert_eq!(opts.len(), 3);
        assert_eq!(opts[0].label, "A B"); // control char became a space, trimmed
        assert_eq!(opts[0].id, "opt1");
        assert_eq!(opts[1].pros, vec!["+x".to_owned()]);
        assert!(opts[2].note.is_none());
        assert_eq!(opts[2].best_for.as_deref(), Some("fast"));
    }

    #[test]
    fn repeated_and_capped_prompts_are_suppressed() {
        for i in 0..MAX_PER_SESSION {
            assert_eq!(claim_caps(&format!("set-{i}"), false), None);
        }
        assert_eq!(claim_caps("set-new", false), Some("capped_session"));
        assert_eq!(claim_caps("set-0", false), Some("repeat"));
        // "compare" frees the slot: the re-ask is not a repeat.
        release_caps("set-0", false);
        assert_eq!(claim_caps("set-0", false), None);
        for i in 0..MAX_QUESTIONS_PER_SESSION {
            assert_eq!(claim_caps(&format!("q-{i}"), true), None);
        }
        assert_eq!(claim_caps("q-new", true), Some("capped_session"));
        assert_eq!(claim_caps("q-0", true), Some("repeat"));
    }

    #[test]
    fn deciding_returns_the_no_answer_text() {
        // "Let the agent decide", Esc and a cancelled prompt all land on the
        // no-answer text; the model is told to pick itself, never that the user
        // approved anything.
        assert_eq!(reply_text("delegated", None, None), CHOICE_NO_ANSWER);
        assert_eq!(reply_text("aborted", None, None), CHOICE_NO_ANSWER);
        assert_eq!(reply_text("cancel_ambiguous", None, None), CHOICE_NO_ANSWER);
        assert_eq!(reply_text("chosen", Some("B"), None), "User chose: B");
        assert_eq!(reply_text("answered", None, Some("hi")), "User replied: hi");
        assert_eq!(reply_text("compare", None, None), CHOICE_COMPARE_TEXT);

        let out = execute(
            SUBMIT_PLAN_TOOL,
            &args(
                r#"{"tasks":[{"title":"  T1  ","task":" do it "},{"title":"T2","task":"that"}]}"#,
            ),
            true,
        )
        .unwrap();
        assert_eq!(
            out["content"][0]["text"],
            "Plan recorded (2 tasks). Finish with a one-line summary."
        );
        assert_eq!(out["details"]["tasks"][0]["title"], "T1");
        assert_eq!(out["details"]["tasks"][0]["task"], "do it");
        assert_eq!(out["details"]["tasks"][1]["title"], "T2");
    }

    #[test]
    fn submit_plan_validates_like_freepi() {
        for (v, msg) in [
            (r#"{}"#, "non-empty tasks array"),
            (r#"{"tasks":[]}"#, "non-empty tasks array"),
            (r#"{"tasks":[{"title":"t"}]}"#, "non-empty title and task"),
            (
                r#"{"tasks":[{"title":"","task":"x"}]}"#,
                "non-empty title and task",
            ),
        ] {
            let err = execute(SUBMIT_PLAN_TOOL, &args(v), false)
                .unwrap_err()
                .to_string();
            assert!(err.contains(msg), "{v}: {err}");
        }
        let many = format!(
            r#"{{"tasks":[{}]}}"#,
            (0..=MAX_PLAN_TASKS)
                .map(|i| format!(r#"{{"title":"t{i}","task":"x"}}"#))
                .collect::<Vec<_>>()
                .join(",")
        );
        assert!(
            execute(SUBMIT_PLAN_TOOL, &json::parse(&many).unwrap(), false)
                .unwrap_err()
                .to_string()
                .contains("at most")
        );
    }

    #[test]
    fn unknown_tool_errors() {
        assert!(execute("not_a_tool", &args("{}"), false).is_err());
    }
}
