use crate::Error;
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use json::{JsonValue as Value, object};
use std::{fs::OpenOptions, io::Write, path::PathBuf};

fn save(bytes: &[u8], ext: &str) -> Result<PathBuf, Error> {
    let mut nonce = [0; 8];
    getrandom::getrandom(&mut nonce).map_err(|e| e.to_string())?;
    let path =
        std::env::temp_dir().join(format!("pi-mcp-{:016x}.{ext}", u64::from_be_bytes(nonce)));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path)?;
    if let Err(e) = file.write_all(bytes) {
        drop(file);
        let _ = std::fs::remove_file(&path);
        return Err(e.into());
    }
    Ok(path)
}

fn size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes}B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1}KB", bytes as f64 / 1024.)
    } else {
        format!("{:.1}MB", bytes as f64 / 1048576.)
    }
}

fn text(s: impl Into<String>) -> Value {
    object! {"type":"text",text:s.into()}
}

/// Servers wrap lines, leave out padding or use the URL alphabet; all say the same bytes.
fn decode_blob(blob: &str) -> Option<Vec<u8>> {
    let text: String = blob
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != '=')
        .map(|c| match c { '-' => '+', '_' => '/', other => other })
        .collect();
    STANDARD_NO_PAD.decode(text).ok()
}

/// An image a provider takes, with padded base64 data. A wrong one would be refused on every
/// later turn, because the result stays in the session: SVG is read as text, anything else is named.
fn image(data: &Value, mime: &Value, server: &str, what: &str) -> Value {
    let mime = mime.as_str().unwrap_or("unknown type");
    let ty = mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let ty = if ty == "image/jpg" { "image/jpeg" } else { &ty };
    let reason = match data.as_str().and_then(decode_blob).filter(|bytes| !bytes.is_empty()) {
        Some(bytes) if ty == "image/svg+xml" => return text(String::from_utf8_lossy(&bytes)),
        Some(bytes) if matches!(ty, "image/png" | "image/jpeg" | "image/gif" | "image/webp") => {
            return object! {"type":"image",data:STANDARD.encode(bytes),mimeType:ty};
        }
        // Named by another type, such as a BMP screenshot: converted when the bytes are an image.
        Some(bytes) => {
            if let Some(ty) = crate::image::mime(&bytes) {
                let converted = crate::image::process(&bytes, ty, &Value::Null, false);
                if let Some(data) = converted.encoded {
                    return object! {"type":"image",data:data,mimeType:converted.mime};
                }
            }
            "the type is not PNG, JPEG, GIF or WebP"
        }
        None => "it has no valid base64 data",
    };
    text(format!("[{what} ({mime}) from MCP server {server} omitted: {reason}]"))
}

fn block_content(block: &Value, server: &str, readable: bool) -> Result<Value, Error> {
    let resource = &block["resource"];
    match block["type"].as_str() {
        Some("text") => Ok(text(block["text"].as_str().unwrap_or(""))),
        Some("audio") => Ok(text(format!(
            "[audio {} omitted]",
            block["mimeType"].as_str().unwrap_or("undefined")
        ))),
        Some("image") => Ok(image(&block["data"], &block["mimeType"], server, "image")),
        Some("resource") if resource["text"].is_string() => {
            Ok(text(resource["text"].as_str().unwrap_or("")))
        }
        Some("resource") if resource["blob"].is_string() => {
            let mime = resource["mimeType"].as_str().unwrap_or("unknown type");
            let blob = resource["blob"].as_str().unwrap_or("");
            if mime.to_ascii_lowercase().starts_with("image/") {
                let what = format!("resource {}", resource["uri"].as_str().unwrap_or("undefined"));
                return Ok(image(&resource["blob"], &resource["mimeType"], server, &what));
            }
            let Some(data) = decode_blob(blob) else {
                // One bad block must not take the rest of the result with it.
                let uri = resource["uri"].as_str().unwrap_or("undefined");
                return Ok(text(format!("[resource {uri} ({mime}) from MCP server {server} omitted: it is not valid base64]")));
            };
            let ty = mime.split(';').next().unwrap_or("").trim().to_lowercase();
            if ty.starts_with("text/")
                || ty == "application/json"
                || ty.ends_with("+json")
                || ty.ends_with("+xml")
            {
                return Ok(text(String::from_utf8_lossy(&data)));
            }
            let uri = resource["uri"].as_str().unwrap_or("");
            let ext = uri
                .split(['?', '#'])
                .next()
                .and_then(|s| s.rsplit_once('.'))
                .map(|(_, ext)| ext)
                .filter(|s| {
                    !s.is_empty() && s.len() <= 8 && s.bytes().all(|b| b.is_ascii_alphanumeric())
                })
                .unwrap_or("bin");
            let status = match save(&data, ext) {
                Ok(p) => format!("saved to {}", p.display()),
                Err(e) => format!("could not be saved: {e}"),
            };
            Ok(text(format!(
                "[Binary resource {uri} ({mime}, {}) {status}]",
                size(data.len())
            )))
        }
        Some("resource_link") => {
            let mut details = Vec::new();
            if let Some(mime) = block["mimeType"].as_str() {
                details.push(mime.to_owned());
            }
            if let Some(bytes) = block["size"].as_usize() {
                details.push(size(bytes));
            }
            let details = if details.is_empty() {
                String::new()
            } else {
                format!(" ({})", details.join(", "))
            };
            let description = block["description"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(|s| format!(": {s}"))
                .unwrap_or_default();
            let read = if readable {
                format!(". Read it with read_mcp_resource (server \"{server}\")")
            } else {
                String::new()
            };
            Ok(text(format!(
                "[Resource {} \"{}\"{details}{description}{read}]",
                block["uri"].as_str().unwrap_or(""),
                block["title"]
                    .as_str()
                    .or(block["name"].as_str())
                    .unwrap_or("")
            )))
        }
        _ => Ok(text(format!(
            "[unsupported MCP content {}]",
            block["type"].as_str().unwrap_or("undefined")
        ))),
    }
}

pub(super) fn truncate_middle(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    let mut head = limit / 2;
    while !text.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = text.len() - (limit - limit / 2);
    while !text.is_char_boundary(tail) {
        tail += 1;
    }
    format!(
        "{}…{} chars truncated…{}",
        &text[..head],
        text[head..tail].chars().count(),
        &text[tail..]
    )
}

pub(super) fn convert(
    server: &str,
    tool: &str,
    mut result: Value,
    readable: bool,
) -> Result<Value, Error> {
    result.remove("_meta");
    let mut content = result["content"]
        .members()
        .map(|block| block_content(block, server, readable))
        .collect::<Result<Vec<_>, _>>()?;
    if content.is_empty() && result.has_key("structuredContent") {
        content.push(text(result["structuredContent"].pretty(2)));
    }
    let failed = result["isError"] == true;
    let mut combined = content
        .iter()
        .filter_map(|v| v["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    if combined.is_empty() && failed {
        combined = format!("MCP tool {server}/{tool} returned an error");
        content.push(text(&combined));
    }
    let mut details = object! {server:server,tool:tool};
    const LIMIT: usize = 20 * 1024;
    if combined.len() > LIMIT {
        let location = match save(combined.as_bytes(), "txt") {
            Ok(path) => {
                details["fullOutputPath"] = path.to_string_lossy().as_ref().into();
                format!(
                    "[Full output: {} (read it with offset/limit)]",
                    path.display()
                )
            }
            Err(e) => format!("[Could not save the full output: {e}]"),
        };
        let summary = format!(
            "Warning: truncated output (original token count: {})\nTotal output lines: {}\n\n{}\n\n{location}",
            combined.len().div_ceil(4),
            combined.lines().count(),
            truncate_middle(&combined, LIMIT)
        );
        content.retain(|v| v["type"] == "image");
        content.insert(0, text(summary));
    }
    let mut payload = object! {content:content,details:details,structuredContent:result};
    if failed {
        payload["isError"] = true.into();
    }
    Ok(payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_receives_placeholders_while_scripts_keep_original_blocks() {
        let blocks = json::array![
            object! {"type":"audio",mimeType:"audio/wav",data:"AAAA"},
            object! {"type":"experimental",data:"opaque"},
            object! {"type":"image",mimeType:"image/png",data:"AA==",_meta:{serverOnly:true}}
        ];
        let payload = convert("peer", "media", object! {content:blocks.clone()}, false).unwrap();
        assert_eq!(
            payload["content"],
            json::array![
                text("[audio audio/wav omitted]"),
                text("[unsupported MCP content experimental]"),
                object! {"type":"image",mimeType:"image/png",data:"AA=="}
            ]
        );
        assert_eq!(payload["structuredContent"]["content"], blocks);
        let structured = convert(
            "peer",
            "object",
            object! {structuredContent:{count:3}},
            false,
        )
        .unwrap();
        assert_eq!(structured["content"][0]["text"], "{\n  \"count\": 3\n}");
    }
    #[test]
    fn a_wrapped_or_broken_blob_does_not_discard_the_result() {
        for blob in ["aGVsbG8=\n", "aGVs\nbG8=", "aGVsbG8", "not base64!"] {
            let blocks = vec![text("kept"), object! {type:"resource",resource:{uri:"file:///a.txt",mimeType:"text/plain",blob:blob}}];
            let payload = convert("peer", "read", object! {content:blocks}, false).unwrap();
            assert_eq!(payload["content"][0]["text"], "kept");
            let second = payload["content"][1]["text"].as_str().unwrap();
            assert!(second == "hello" || blob == "not base64!" && second.contains("not valid base64"), "{blob:?}: {second}");
        }
        assert_eq!(decode_blob("PDw_Pz4-"), Some(b"<<??>>".to_vec()));
    }
    #[test]
    fn only_images_a_provider_takes_reach_the_history() {
        let blocks = json::array![
            object! {type:"resource",resource:{uri:"file:///x.svg",mimeType:"image/svg+xml",blob:"PHN2Zy8+"}},
            object! {type:"image"},
            object! {type:"image",mimeType:"image/png",data:123},
            object! {type:"image",mimeType:"image/bmp",data:"AAAA"},
            object! {type:"resource",resource:{uri:"file:///a.png",mimeType:"image/png",blob:"aGVs\nbG8"}}
        ];
        let content = convert("peer", "draw", object! {content:blocks}, false).unwrap()["content"].clone();
        assert_eq!(content[0], text("<svg/>"));
        for at in 1..4 {
            let said = content[at]["text"].as_str().unwrap();
            assert!(said.contains("from MCP server peer omitted"), "{said}");
        }
        assert_eq!(content[4], object! {"type":"image",data:"aGVsbG8=",mimeType:"image/png"});
    }
    #[test]
    fn a_bmp_from_a_server_is_converted_not_dropped() {
        // One white pixel, 24 bits.
        let mut bmp = b"BM\x3a\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x01\0\0\0\x01\0\0\0\x01\0\x18\0".to_vec();
        bmp.resize(54, 0);
        bmp.extend([0xff, 0xff, 0xff, 0]);
        let blocks = json::array![object! {type:"image",mimeType:"image/bmp",data:STANDARD.encode(&bmp)}];
        let content = convert("peer", "shot", object! {content:blocks}, false).unwrap()["content"].clone();
        assert_eq!(content[0]["mimeType"], "image/png", "{content}");
    }
    #[test]
    fn truncation_keeps_images_and_saves_complete_multibyte_output() {
        let original = "🧪".repeat(6001);
        let result = object! {content:vec![text(&original),object!{"type":"image",data:"AA==",mimeType:"image/png"}],_meta:{internal:true},structuredContent:{value:42}};
        let payload = convert("example", "long", result, false).unwrap();
        let saved = payload["details"]["fullOutputPath"].as_str().unwrap();
        let full = std::fs::read_to_string(saved).unwrap();
        std::fs::remove_file(saved).unwrap();
        assert_eq!(full, original);
        assert!(
            payload["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("…881 chars truncated…")
        );
        assert_eq!(payload["content"][1]["type"], "image");
        assert_eq!(payload["structuredContent"]["content"][0]["text"], original);
        assert!(!payload["structuredContent"].has_key("_meta"));
    }
}
