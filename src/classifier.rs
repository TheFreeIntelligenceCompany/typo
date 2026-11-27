//! Pi System One classifier wire formats for TypeSafe and Cloudflare Workers AI.
pub(crate) mod llama;
use crate::Error;
use json::{JsonValue as Value, object};

fn cloudflare(model: &Value) -> bool {
    model["api"] == "cloudflare-workers-ai-system-one"
}

pub fn payload(model: &Value, context: &Value) -> Result<Value, Error> {
    if !context["state"].is_object() {
        return Err("models.classify() context.state must be an object".into());
    }
    let mut questions = context["questions"].clone();
    if !questions.is_object() || questions.is_empty() {
        return Err(
            "models.classify() context.questions must map question IDs to questions".into(),
        );
    }
    for (id, question) in questions.entries_mut() {
        let at = format!("models.classify() context.questions.{id}");
        if !question["instructions"].is_string() {
            return Err(format!("{at}.instructions must be a string").into());
        }
        let criteria = &question["criteria"];
        match question["type"].as_str() {
            Some("choice")
                if criteria.is_object()
                    && !criteria.is_empty()
                    && criteria.entries().all(|(_, v)| v.is_string()) => {}
            Some("score")
                if criteria.is_array()
                    && !criteria.is_empty()
                    && criteria.members().all(Value::is_string) => {}
            Some("bool")
                if criteria.is_object()
                    && criteria["true"].is_string()
                    && criteria["false"].is_string() =>
            {
                if model["api"] != "llama-cpp-classify" {
                    question["type"] = "noul".into();
                }
            }
            Some(kind @ ("choice" | "score" | "bool")) => {
                return Err(format!("{at} has invalid criteria for a {kind} question").into());
            }
            _ => {
                return Err(format!("{at}.type must be \"choice\", \"score\", or \"bool\"").into());
            }
        }
    }
    let mut request = object! {state:context["state"].clone(),questions:questions};
    if cloudflare(model) {
        request = object! {input:request};
    }
    request["model"] = model["id"].clone();
    Ok(request)
}

pub fn unpack(
    result: &mut Value,
    model: &Value,
    request: &Value,
    body: &Value,
) -> Result<(), Error> {
    let (label, request, body) = if cloudflare(model) {
        if body["success"] == false {
            let errors: Vec<_> = body["errors"]
                .members()
                .filter_map(|e| e["message"].as_str())
                .collect();
            if errors.is_empty() {
                return Err("Cloudflare Workers AI request failed".into());
            }
            return Err(format!("Cloudflare Workers AI error: {}", errors.join("; ")).into());
        }
        let run = &body["result"];
        if run["state"] != "Completed" {
            return Err(format!(
                "Cloudflare Workers AI run did not complete (state: {})",
                run["state"]
            )
            .into());
        }
        ("Cloudflare Workers AI", &request["input"], &run["result"])
    } else {
        ("System One API", request, body)
    };
    let usage = &body["usage"];
    if usage.has_key("input_tokens") || usage.has_key("output_tokens") {
        let count = |key: &str| usage[key].as_f64().unwrap_or(0.).max(0.);
        let input = count("input_tokens");
        let output = count("output_tokens");
        let rate = |key: &str| model["cost"][key].as_f64().unwrap_or(0.) / 1_000_000.;
        let i = input * rate("input");
        let o = output * rate("output");
        result["usage"] = object! {input:input,output:output,cacheRead:0,cacheWrite:0,totalTokens:input+output,cost:{input:i,output:o,cacheRead:0,cacheWrite:0,total:i+o}};
    }
    if !body["answers"].is_object() {
        return Err(format!("{label} returned an unexpected response").into());
    }
    let mut answers = Value::new_object();
    for (id, q) in request["questions"].entries() {
        let a = &body["answers"][id];
        if !a.is_object() {
            return Err(format!("{label} did not return an answer for {id}").into());
        }
        let number = |key: &str, field: &str| {
            a[key]
                .as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| format!("{label} returned an invalid {field} for {id}"))
        };
        let kind = q["type"].as_str().unwrap_or("");
        let public = if kind == "noul" { "bool" } else { kind };
        if a["type"] != kind || (kind == "choice" && !a["choice"].is_string()) {
            return Err(format!("{label} did not return a {public} answer for {id}").into());
        }
        answers[id] = match kind {
            "noul" => object! {"type":"bool",probability:number("noul","probability")?},
            "score" => {
                object! {"type":"score",score:number("score","score")?,confidence:number("confidence","confidence")?}
            }
            _ => {
                let p = &a["probabilities"];
                if !p.is_object() {
                    return Err(format!("{label} returned invalid probabilities for {id}").into());
                }
                for (key, v) in p.entries() {
                    if !v.as_f64().is_some_and(f64::is_finite) {
                        return Err(format!(
                            "{label} returned an invalid probability for {id}.{key}"
                        )
                        .into());
                    }
                }
                object! {"type":"choice",choice:a["choice"].clone(),probabilities:p.clone(),confidence:number("confidence","confidence")?}
            }
        };
    }
    result["answers"] = answers;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloudflare_unwraps_completed_runs_and_surfaces_service_errors() {
        let model =
            object! {id:"typesafe/jev",api:"cloudflare-workers-ai-system-one",cost:{input:2}};
        let request = payload(&model, &object! {state:{text:"Hello"},questions:{q:{"type":"bool",instructions:"Is this a greeting?",criteria:{"true":"yes","false":"no"}}}}).unwrap();
        assert_eq!(request["model"], "typesafe/jev");
        assert_eq!(request["input"]["questions"]["q"]["type"], "noul");
        let mut result = object! {};
        unpack(&mut result,&model,&request,&object!{success:true,result:{state:"Completed",result:{answers:{q:{"type":"noul",noul:1}},usage:{input_tokens:5}}}}).unwrap();
        assert_eq!(
            result["answers"]["q"],
            object! {"type":"bool",probability:1}
        );
        assert!((result["usage"]["cost"]["total"].as_f64().unwrap() - 0.00001).abs() < 1e-12);
        for (body, expected) in [
            (
                object! {success:false,errors:[{message:"Invalid input"},{message:"Unknown model"}]},
                "Invalid input; Unknown model",
            ),
            (
                object! {success:true,result:{state:"Queued"}},
                "state: Queued",
            ),
        ] {
            assert!(
                unpack(&mut result, &model, &request, &body)
                    .unwrap_err()
                    .to_string()
                    .contains(expected)
            );
        }
    }
}
