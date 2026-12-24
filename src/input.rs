use crate::{Error, image};
use json::{JsonValue, object};
use std::{
    fmt::Write,
    fs,
    io::Read as _,
};

/// A device such as `/dev/zero` never ends, so no attachment is read past this.
const ATTACHMENT_LIMIT: u64 = 64 * 1024 * 1024;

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
        // Not `fs::read`: a pipe has no size to check beforehand.
        let mut bytes = Vec::new();
        fs::File::open(&path).and_then(|file| file.take(ATTACHMENT_LIMIT + 1).read_to_end(&mut bytes)).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                format!("Error: File not found: {}", path.display())
            } else {
                format!("Error: Could not read file {}: {e}", path.display())
            }
        })?;
        if bytes.len() as u64 > ATTACHMENT_LIMIT {
            return Err(format!(
                "Error: {} is larger than {} MiB and cannot be attached",
                path.display(),
                ATTACHMENT_LIMIT >> 20
            )
            .into());
        }
        if bytes.is_empty() {
            continue;
        }
        if let Some(mime) = image::mime(&bytes) {
            if !image::readable(&bytes) {
                eprintln!(
                    "Warning: {} could not be read as an image; the file may be damaged or incomplete. It was not attached.",
                    path.display()
                );
                writeln!(text, "<file name=\"{}\">{}</file>", path.display(), image::UNREADABLE)?;
                continue;
            }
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
        // Pi pastes any other file as text. A NUL byte marks one that is not text,
        // and pasting it would fill the model's context with noise.
        if bytes.contains(&0) {
            return Err(format!(
                "Error: {} is a binary file, and only text and PNG, JPEG, GIF, WebP or BMP images can be attached",
                path.display()
            )
            .into());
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
    use super::{attachments, prompts};

    #[test]
    fn a_damaged_image_is_unreadable_and_a_binary_file_is_refused() {
        let dir = std::env::temp_dir().join(format!("typo-attach-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let attach = |name: &str, bytes: &[u8]| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            attachments(&[path.to_string_lossy().into_owned()])
        };
        let (text, images) = attach("cut.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0").unwrap();
        assert!(images.is_empty(), "{images:?}");
        assert!(text.contains("could not be read"), "{text}");
        let error = attach("scan.tiff", b"II*\0\x08\0\0\0").unwrap_err().to_string();
        assert!(error.contains("scan.tiff") && error.contains("binary"), "{error}");
        // A text file in an older encoding is still read, as Pi reads it.
        assert!(attach("latin1.txt", b"caf\xe9").unwrap().0.contains("caf"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn an_attachment_that_never_ends_is_refused() {
        let error = attachments(&["/dev/zero".to_owned()]).unwrap_err().to_string();
        assert!(error.contains("/dev/zero") && error.contains("64 MiB"), "{error}");
    }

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
