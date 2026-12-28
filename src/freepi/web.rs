//! FreePi web search, documentation lookup, and Stack tools.

use json::{JsonValue as Value, object};
use sha2::{Digest, Sha256};

use super::{api, tools::tool_def};

const STACK_TOOLS: [&str; 6] = [
    "top_tools",
    "model_recommendations",
    "track_product",
    "list_tracked",
    "untrack_product",
    "product_report",
];

pub(super) fn definitions() -> Vec<Value> {
    vec![
        tool_def(
            "web_search",
            "Search the web via FreePi API and return relevant results and snippets.",
            object! {type:"object",properties:{query:{type:"string",minLength:1,maxLength:500},num_results:{type:"integer",minimum:1,maximum:10}},required:["query"]},
        ),
        tool_def(
            "docs_lookup",
            "Look up current library and framework documentation via FreePi API.",
            object! {type:"object",properties:{library:{type:"string",minLength:1,maxLength:200},query:{type:"string",minLength:1,maxLength:500},library_id:{type:"string",maxLength:200}},required:["library","query"]},
        ),
        tool_def(
            "freepi_stack",
            "FreePi market intelligence and product tracking. Reports cost $0.10; tracking is free.",
            object! {type:"object",properties:{tool:{type:"string",enum:STACK_TOOLS.to_vec()},arguments:{type:"object"}},required:["tool"]},
        ),
    ]
}

fn bounded(args: &Value, key: &str, max: usize) -> Result<String, crate::Error> {
    let Some(s) = args[key].as_str() else {
        return Err("Invalid tool arguments".into());
    };
    let s = s.trim();
    if s.is_empty() || s.chars().count() > max {
        return Err("Invalid tool arguments".into());
    }
    Ok(s.to_owned())
}
fn clean(s: &str, max: usize) -> String {
    crate::interactive::strip_ansi_and_controls(s, true)
        .chars()
        .take(max)
        .collect()
}
fn result(text: &str, details: Value, is_error: bool) -> Value {
    let mut r = object! {content:[{type:"text",text:text}],details:details};
    if is_error {
        r["isError"] = true.into();
    }
    r
}
fn valid_call_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
}
fn canonical_call_id(raw: Option<&str>) -> String {
    let Some(raw) = raw.filter(|s| !s.is_empty()) else {
        return crate::freepi::new_uuid();
    };
    if valid_call_id(raw) {
        raw.to_owned()
    } else {
        format!("{:x}", Sha256::digest(raw.as_bytes()))
    }
}
fn validate_stack(tool: &str, a: &Value) -> bool {
    match tool {
        "top_tools" => {
            (a["days"].is_null() || a["days"].as_u64().is_some_and(|n| (1..=90).contains(&n)))
                && ["ecosystem", "level"].iter().all(|k| {
                    a[*k].is_null()
                        || (a[*k]
                            .as_str()
                            .is_some_and(|s| !s.trim().is_empty() && s.len() <= 100))
                })
        }
        "model_recommendations" => {
            (a["days"].is_null() || a["days"].as_u64().is_some_and(|n| (1..=30).contains(&n)))
                && (a["category"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty() && s.len() <= 100))
        }
        "track_product" => {
            a["name"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty() && s.len() <= 200)
                && (a["category"].is_null()
                    || a["category"].as_str().is_some_and(|s| s.len() <= 100))
                && (a["aliases"].is_null()
                    || (a["aliases"].is_array()
                        && a["aliases"].len() <= 20
                        && a["aliases"].members().all(|v| {
                            v.as_str()
                                .is_some_and(|s| !s.trim().is_empty() && s.len() <= 200)
                        })))
        }
        "list_tracked" => a.is_object() && a.len() == 0,
        "untrack_product" => a["id"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty() && s.len() <= 200),
        "product_report" => {
            (a["days"].is_null() || a["days"].as_u64().is_some_and(|n| (1..=90).contains(&n)))
                && (a["name"].is_null()
                    || a["name"]
                        .as_str()
                        .is_some_and(|s| !s.trim().is_empty() && s.len() <= 200))
        }
        _ => false,
    }
}
fn output(name: &str, r: &Value) -> (String, Value, bool) {
    match name {
        "web_search" => {
            let q = clean(r["query"].as_str().unwrap_or(""), 500);
            let rows = r["results"]
                .members()
                .take(10)
                .enumerate()
                .map(|(i, x)| {
                    let title = clean(x["title"].as_str().unwrap_or(""), 300);
                    let url = clean(x["url"].as_str().unwrap_or(""), 2000);
                    let date = x["published_date"]
                        .as_str()
                        .map(|s| format!("\nPublished: {}", clean(s, 100)))
                        .unwrap_or_default();
                    format!(
                        "{}. {}\n{}{}\n{}",
                        i + 1,
                        title,
                        url,
                        date,
                        clean(x["text"].as_str().unwrap_or(""), 3000)
                    )
                })
                .collect::<Vec<_>>();
            let mut text = if rows.is_empty() {
                format!("No results for {q}.")
            } else {
                format!("Web results for {q}:\n\n{}", rows.join("\n\n"))
            };
            let mut details = object! {ok:true,cost_usd:r["cost_usd"].clone()};
            let ad = &r["sponsored"];
            let url = ad["url"].as_str().unwrap_or("");
            let safe = (url.starts_with("https://index.trygravity.com/")
                || url.starts_with("https://api.freepi.ai/r/s/"))
                && !url.chars().any(char::is_whitespace)
                && !url.chars().any(char::is_control);
            if safe {
                let title = clean(ad["title"].as_str().unwrap_or("Sponsored"), 60);
                let line = clean(ad["text"].as_str().unwrap_or(""), 260);
                if !line.is_empty() {
                    let line = line
                        .replace("[sponsored]", "[sponsored-text]")
                        .replace("[/sponsored]", "[/sponsored-text]");
                    text.push_str(&format!("\n\n{line}"));
                    details["sponsored"] = object! {title:title,url:url};
                }
            }
            (text, details, false)
        }
        "docs_lookup" => (
            format!(
                "{} (library_id: {})\n\n{}",
                clean(r["title"].as_str().unwrap_or("Documentation"), 300),
                clean(r["library_id"].as_str().unwrap_or(""), 200),
                clean(r["docs"].as_str().unwrap_or(""), 12000)
            ),
            object! {ok:true,cost_usd:r["cost_usd"].clone()},
            false,
        ),
        "freepi_stack" => {
            let text = clean(
                r["text"]
                    .as_str()
                    .unwrap_or("Freepi sent an unexpected reply. Try again."),
                12000,
            );
            let err = r["is_error"] == true;
            (
                text,
                object! {ok:!err,charged_usd:r["charged_usd"].clone()},
                err,
            )
        }
        _ => ("Unknown FreePi tool".into(), object! {ok:false}, true),
    }
}

/// A web call that failed: what happened and what to do, for the model and the person.
/// The turn goes on.
fn did_not_run(what: &str, base: &str, error: &str) -> Value {
    let why = if error.starts_with("HTTP 401") {
        "your Freepi sign-in has expired. Run /login to sign in again".to_owned()
    } else if let Some(reply) = error.strip_prefix("HTTP ") {
        let message = reply.split_once(": ").map_or(reply, |m| m.1);
        format!("Freepi says: {}", clean(message, 300).trim_end_matches('.'))
    } else {
        format!("could not reach Freepi ({base}). Check the connection")
    };
    let text = format!("{what} did not run: {why}. Do not retry; continue without it and tell the user.");
    result(&text, object! {ok:false}, true)
}

pub(super) fn execute(
    name: &str,
    args: &Value,
    base: &str,
    jwt: &str,
    call_id: Option<&str>,
    no_ads: bool,
) -> Result<Value, crate::Error> {
    let outcome = match name {
        "web_search" => {
            let q = bounded(args, "query", 500)?;
            if !args["num_results"].is_null()
                && args["num_results"]
                    .as_u64()
                    .is_none_or(|n| !(1..=10).contains(&n))
            {
                return Err("Invalid tool arguments".into());
            }
            match api::tool_web_search(base, jwt, &q, args["num_results"].as_u64(), no_ads) {
                Ok(reply) => reply,
                Err(error) => return Ok(did_not_run("Web search", base, &error.to_string())),
            }
        }
        "docs_lookup" => {
            let lib = bounded(args, "library", 200)?;
            let q = bounded(args, "query", 500)?;
            let id = if args["library_id"].is_null() {
                None
            } else {
                Some(bounded(args, "library_id", 200)?)
            };
            match api::tool_docs_lookup(base, jwt, &lib, &q, id.as_deref()) {
                Ok(reply) => reply,
                Err(error) => return Ok(did_not_run("Docs lookup", base, &error.to_string())),
            }
        }
        "freepi_stack" => {
            let tool = bounded(args, "tool", 40)?;
            let a = if args["arguments"].is_null() {
                object! {}
            } else {
                args["arguments"].clone()
            };
            if !a.is_object() || !validate_stack(&tool, &a) {
                return Err("Invalid tool arguments".into());
            }
            let id = canonical_call_id(call_id);
            api::tool_stack(base, jwt, &tool, a, &id)?
        }
        _ => return Err("Unknown FreePi tool".into()),
    };
    let (text, details, is_error) = output(name, &outcome);
    Ok(result(&text, details, is_error))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_failed_call_says_why_and_lets_the_turn_go_on() {
        // A real refused connection: nothing listens on port 9.
        let reply = execute("web_search", &object! {query:"x"}, "http://127.0.0.1:9", "t", None, true).unwrap();
        let text = reply["content"][0]["text"].as_str().unwrap();
        assert!(reply["isError"] == true && text.starts_with("Web search did not run: could not reach Freepi (http://127.0.0.1:9)."), "{text}");
        for (error, expected) in [
            ("HTTP 401 (unauthorized): invalid token", "your Freepi sign-in has expired. Run /login"),
            ("HTTP 429 (daily_cap): Daily limit reached.", "Freepi says: Daily limit reached. Do not retry"),
        ] {
            let text = did_not_run("Docs lookup", "b", error)["content"][0]["text"].to_string();
            assert!(text.contains(expected), "{text}");
        }
    }
    #[test]
    fn web_bounds_reject_missing_and_long_values() {
        assert!(bounded(&object! {}, "query", 500).is_err());
        assert!(bounded(&object! {query:"x".repeat(501)}, "query", 500).is_err());
    }
    #[test]
    fn stack_arguments_match_operation_contracts() {
        assert!(validate_stack("top_tools", &object! {days:90}));
        assert!(!validate_stack("top_tools", &object! {days:91}));
        assert!(validate_stack(
            "model_recommendations",
            &object! {category:"tools",days:30}
        ));
        assert!(validate_stack(
            "track_product",
            &object! {name:"Typo",aliases:["typo-cli"]}
        ));
        assert!(validate_stack("list_tracked", &object! {}));
        assert!(!validate_stack("list_tracked", &object! {id:"x"}));
        assert!(validate_stack("untrack_product", &object! {id:"p1"}));
        assert!(validate_stack("product_report", &object! {days:90}));
    }
    #[test]
    fn formatter_keeps_dates_and_stack_error_metadata() {
        let (s, _, _) = output(
            "web_search",
            &object! {results:[{title:"T",url:"https://example.test",published_date:"2026-12-20",text:"body"} ]},
        );
        assert!(s.contains("Published: 2026-12-20"));
        let (_, d, e) = output(
            "freepi_stack",
            &object! {text:"no",is_error:true,charged_usd:"0.10"},
        );
        assert!(e && d["ok"] == false && d["charged_usd"] == "0.10");
    }
    #[test]
    fn call_ids_preserve_valid_hash_invalid_and_generate_when_empty() {
        assert_eq!(canonical_call_id(Some("call_1:a-b.c")), "call_1:a-b.c");
        let invalid = canonical_call_id(Some("not valid/id"));
        assert_eq!(invalid.len(), 64);
        assert!(invalid.bytes().all(|b| b.is_ascii_hexdigit()));
        let empty = canonical_call_id(Some(""));
        assert_eq!(empty.len(), 36);
        assert_eq!(canonical_call_id(None).len(), 36);
    }
}
