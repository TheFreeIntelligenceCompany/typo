//! OpenRouter image generation wire format.
use crate::Error;
use json::{JsonValue as Value, object};

pub fn payload(model: &Value, context: &Value) -> Result<Value, Error> {
    let id = &model["id"];
    let input = &context["input"];
    if !input.is_array() || input.is_empty() {
        return Err(
            "models.generateImages() context.input must be a non-empty array of blocks".into(),
        );
    }
    let mut content = Vec::new();
    for (index, block) in input.members().enumerate() {
        let part = match block["type"].as_str() {
            Some("text") if block["text"].is_string() => {
                object! {"type":"text",text:block["text"].clone()}
            }
            Some("image") if block["data"].is_string() && block["mimeType"].is_string() => {
                object! {"type":"image_url",image_url:{url:format!("data:{};base64,{}",block["mimeType"],block["data"])}}
            }
            _ => {
                return Err(format!(
                    "models.generateImages() context.input[{index}] must be a text or image block"
                )
                .into());
            }
        };
        content.push(part);
    }
    let mut modalities = vec!["image"];
    if model["output"].members().any(|v| v == "text") {
        modalities.push("text");
    }
    let body = object! {model:id.clone(),messages:vec![object!{role:"user",content:content}],stream:false,modalities:modalities};
    Ok(body)
}

pub fn unpack(result: &mut Value, model: &Value, response: &Value) -> Result<(), Error> {
    if !response["choices"].is_array() {
        return Err("Image provider response is missing choices".into());
    }
    if response["id"].is_string() {
        result["responseId"] = response["id"].clone();
    }
    if response["usage"].is_object() {
        result["usage"] = usage(&response["usage"], &model["cost"]);
    }
    let message = &response["choices"][0]["message"];
    let mut output = Vec::new();
    if let Some(text) = message["content"].as_str().filter(|s| !s.is_empty()) {
        output.push(object! {"type":"text",text:text});
    }
    for image in message["images"].members() {
        let url = &image["image_url"];
        if let Some((mime, data)) = url
            .as_str()
            .or_else(|| url["url"].as_str())
            .and_then(|s| s.strip_prefix("data:"))
            .and_then(|s| s.split_once(";base64,"))
            && !mime.is_empty()
            && !mime.contains(';')
            && !data.is_empty()
            && !data.contains(['\n', '\r'])
        {
            output.push(object! {"type":"image",mimeType:mime,data:data});
        }
    }
    result["output"] = output.into();
    Ok(())
}

fn usage(raw: &Value, rates: &Value) -> Value {
    let details = &raw["prompt_tokens_details"];
    let written = details["cache_write_tokens"].as_u64().unwrap_or(0);
    let read = details["cached_tokens"]
        .as_u64()
        .unwrap_or(0)
        .saturating_sub(written);
    let input = raw["prompt_tokens"]
        .as_u64()
        .unwrap_or(0)
        .saturating_sub(read)
        .saturating_sub(written);
    let output = raw["completion_tokens"].as_u64().unwrap_or(0);
    let total = input
        .saturating_add(output)
        .saturating_add(read)
        .saturating_add(written);
    let mut usage =
        object! {input:input,output:output,cacheRead:read,cacheWrite:written,totalTokens:total};
    let mut cost = 0.;
    for key in ["input", "output", "cacheRead", "cacheWrite"] {
        let amount =
            rates[key].as_f64().unwrap_or(0.) / 1_000_000. * usage[key].as_f64().unwrap_or(0.);
        usage["cost"][key] = amount.into();
        cost += amount;
    }
    usage["cost"]["total"] = cost.into();
    usage
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_cost_counts_cache_writes_once_and_prices_each_category() {
        let rates = object! {input:2,output:10,cacheRead:1,cacheWrite:3};
        let result = usage(
            &object! {prompt_tokens:20,completion_tokens:2,prompt_tokens_details:{cached_tokens:8,cache_write_tokens:3}},
            &rates,
        );
        let total = result["cost"]["total"].as_f64().unwrap();
        assert!((total - 0.000058).abs() < 1e-12);
        let sparse = usage(
            &object! {prompt_tokens:1,prompt_tokens_details:{cache_write_tokens:3}},
            &rates,
        );
        assert_eq!(sparse["input"], 0);
        assert_eq!(sparse["cacheRead"], 0);
        assert_eq!(sparse["totalTokens"], 3);
    }
}
