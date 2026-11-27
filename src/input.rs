use crate::{Error, image};
use json::{JsonValue, object};
use std::{fmt::Write, fs};

/// Assemble the initial turn in the order used by Pi's buildInitialMessage.
pub fn prompts(stdin: &str, file_text: &str, arguments: Vec<String>) -> Vec<String> {
    let mut args = arguments.into_iter();
    let initial = [stdin, file_text, &args.next().unwrap_or_default()].concat();
    let mut turns = Vec::new();
    if !initial.is_empty() {
        turns.push(initial);
    }
    turns.extend(args);
    turns
}

pub fn attachments(files: &[String]) -> Result<(String, Vec<JsonValue>), Error> {
    let mut images = Vec::new();
    let mut text = String::new();
    for name in files {
        let path = crate::tools::read_path(std::path::Path::new("."), name)?;
        let bytes = fs::read(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                format!("Error: File not found: {}", path.display())
            } else {
                format!("Error: Could not read file {}: {e}", path.display())
            }
        })?;
        if bytes.is_empty() {
            continue;
        }
        if let Some(mime) = image::mime(&bytes) {
            // Convert formats at ingestion. Apply the selected model's size limits
            // once the prompt and its attachments reach the agent.
            let image = image::process(&bytes, mime, &JsonValue::Null, false);
            if let Some(encoded) = image.encoded {
                let url = format!("data:{};base64,{encoded}", image.mime);
                images.push(object! {"type":"image_url",image_url:object!{url:url}});
            }
            writeln!(
                text,
                "<file name=\"{}\">{}</file>",
                path.display(),
                image.hints.join("\n")
            )?;
            continue;
        }
        let content =
            String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes));
        writeln!(
            text,
            "<file name=\"{}\">\n{content}\n</file>",
            path.display()
        )?;
    }
    Ok((text, images))
}

pub fn prompt_parts(
    text: &JsonValue,
    blocks: &JsonValue,
) -> Result<(String, Vec<JsonValue>), Error> {
    let text = text.as_str().ok_or("Expected message text")?.to_owned();
    let mut images = Vec::new();
    for image in blocks.members() {
        let mime = image["mimeType"]
            .as_str()
            .ok_or("Missing image MIME type")?;
        let data = image["data"].as_str().ok_or("Missing image data")?;
        images.push(object!{"type":"image_url",image_url:object!{url:format!("data:{mime};base64,{data}")}});
    }
    Ok((text, images))
}

pub(crate) fn extension_prompt(content: &JsonValue) -> Result<crate::rpc::Prompt, Error> {
    if let Some(text) = content.as_str() {
        return Ok((text.to_owned(), Vec::new()));
    }
    if !content.is_array() {
        return Err("Expected user message text or content blocks".into());
    }
    let mut text = Vec::new();
    let mut images = JsonValue::new_array();
    for part in content.members() {
        match part["type"].as_str() {
            Some("text") => text.push(part["text"].as_str().ok_or("Expected message text")?),
            Some("image") => images.push(part.clone())?,
            _ => return Err("Unsupported user message content block".into()),
        }
    }
    prompt_parts(&text.join("\n").into(), &images)
}

pub(crate) fn normalize_prompt_images(
    prompt: &mut String,
    images: &mut Vec<JsonValue>,
    limits: &JsonValue,
    resize: bool,
) {
    let mut hints = Vec::new();
    images.retain_mut(|block| {
        let Some((mime, data)) = block["image_url"]["url"]
            .as_str()
            .and_then(|url| url.strip_prefix("data:"))
            .and_then(|url| url.split_once(";base64,"))
        else {
            return true;
        };
        let bytes = image::decode_image_data(data);
        let processed = image::process(&bytes, mime, limits, resize);
        hints.extend(processed.hints);
        let Some(encoded) = processed.encoded else {
            return false;
        };
        block["image_url"]["url"] = format!("data:{};base64,{encoded}", processed.mime).into();
        true
    });
    if !hints.is_empty() {
        prompt.push_str("\n\n");
        prompt.push_str(&hints.join("\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::prompts;
    #[test]
    fn initial_message_cases_from_pi() {
        assert_eq!(
            prompts(
                "README contents\n",
                "",
                vec!["Summarize the text given".into()]
            ),
            ["README contents\nSummarize the text given"]
        );
        assert_eq!(prompts("README contents", "", vec![]), ["README contents"]);
        assert_eq!(
            prompts(
                "stdin\n",
                "file\n",
                vec!["Explain it".into(), "Second message".into()]
            ),
            ["stdin\nfile\nExplain it", "Second message"]
        );
    }
}
