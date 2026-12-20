//! Generated assets stay on disk. Attach image blocks only for native vision.
use super::{
    api,
    tools::{Context, active_jwt, tool_def},
};
use crate::{Error, image, image_render, media_file};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use json::{JsonValue as Value, object};
use std::path::Path;

const MAX_GENERATED: usize = 8 * 1024 * 1024;
const MAX_VISION: u64 = 5 * 1024 * 1024;

pub(super) fn definitions() -> Vec<Value> {
    vec![
        tool_def(
            "generate_image",
            "Generate one image, save it in images/, and show it in the terminal. Use generate_image only when the user asks for an image, mockup, icon, illustration, or other visual asset. Each call uses part of the user's daily allowance. Do not regenerate unless the user asks. Use code or SVG for diagrams. Make one call per requested asset. Use look_at_image if you need to inspect the saved file.",
            object! {type:"object",properties:{
                prompt:{type:"string", minLength:1,maxLength:1000,description:"Subject, composition, style and exact text to draw"},
                aspect_ratio:{type:"string",enum:["1:1","16:9","9:16","4:3","3:2"]},
                name:{type:"string",maxLength:60,description:"Filename hint"},
                open:{type:"boolean",description:"Open the saved image in the local viewer"}
            }, required:["prompt"]},
        ),
        tool_def(
            "look_at_image",
            "Ask one question about a project PNG, JPEG or WebP (up to 5 MiB). Uses the model's own vision when supported.",
            object! {type:"object",properties:{
                path:{type:"string",minLength:1},question:{type:"string",minLength:1,maxLength:2000}
            },required:["path","question"]},
        ),
    ]
}

fn extension(mime: &str) -> Result<&'static str, Error> {
    match mime {
        "image/png" => Ok("png"),
        "image/jpeg" => Ok("jpg"),
        "image/webp" => Ok("webp"),
        _ => Err("Use a PNG, JPEG or WebP image.".into()),
    }
}

fn save(cwd: &Path, hint: &str, response: &Value) -> Result<Value, Error> {
    let mime = response["media_type"]
        .as_str()
        .ok_or("Missing image type.")?;
    let ext = extension(mime)?;
    let data = response["image_b64"]
        .as_str()
        .ok_or("Missing image data.")?;
    if data.len() > MAX_GENERATED.div_ceil(3) * 4 {
        return Err("Generated image exceeds 8 MiB.".into());
    }
    let bytes = STANDARD.decode(data)?;
    if bytes.len() > MAX_GENERATED
        || image::mime(&bytes) != Some(mime)
        || image_render::decode_rgba(&bytes).is_none()
    {
        return Err(
            "Invalid image, mismatched format or dimensions above 4096 pixels. Nothing saved."
                .into(),
        );
    }
    let path = media_file::save(cwd, "images", hint, ext, &bytes)?;
    let desc = format!("Saved image to {path} ({ext}, {} bytes).", bytes.len());
    Ok(object! {
        content:[{type:"text",text:desc.as_str()}],
        details:{ok:true,path:path.as_str(),absPath:cwd.join(&path).to_string_lossy().as_ref(),
            cost_usd:response["cost_usd"].clone(),model:response["model"].clone()}
    })
}

fn required<'a>(args: &'a Value, key: &str, max: usize) -> Result<&'a str, Error> {
    args[key]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.chars().count() <= max)
        .ok_or_else(|| format!("Provide {key} (1 to {max} characters).").into())
}

pub(super) fn execute(
    name: &str,
    args: &Value,
    base: &str,
    ctx: &Context<'_>,
) -> Result<Value, Error> {
    if name == "generate_image" {
        let prompt = required(args, "prompt", 1000)?;
        let ratio = args["aspect_ratio"].as_str();
        if !matches!(ratio, None | Some("1:1" | "16:9" | "9:16" | "4:3" | "3:2")) {
            return Err("Unsupported aspect ratio.".into());
        }
        let response = api::tool_generate_image(base, &active_jwt()?, prompt, ratio)?;
        return save(ctx.cwd, args["name"].as_str().unwrap_or(prompt), &response);
    }
    let question = required(args, "question", 2000)?;
    let path = required(args, "path", 4096)?;
    let (_, bytes, mime) = media_file::open_image(ctx.cwd, path, MAX_VISION)?;
    extension(mime)?;
    if image_render::decode_rgba(&bytes).is_none() {
        return Err("Image could not be decoded within the 4096 pixel limit.".into());
    }
    if ctx.model["input"].members().any(|kind| kind == "image") {
        let mut content = image::read_blocks(&bytes, mime, ctx.model, ctx.resize);
        if !content.members().any(|part| part["type"] == "image") {
            return Err("Image exceeds the selected model's input limit.".into());
        }
        let description = content[0]["text"].as_str().unwrap_or("");
        content[0]["text"] =
            format!("{description}\nLoaded {path} for native vision. Question: {question}").into();
        return Ok(object! {content:content,details:{ok:true,path:path,native:true}});
    }
    let response = api::tool_vision(
        base,
        &active_jwt()?,
        &STANDARD.encode(&bytes),
        mime,
        question,
    )?;
    let answer = response["answer"]
        .as_str()
        .or_else(|| response["text"].as_str())
        .filter(|s| !s.trim().is_empty())
        .ok_or("FreePi Vision returned no answer.")?;
    Ok(object! {content:[{type:"text",text:answer}],details:{ok:true,path:path,native:false}})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_vision_uses_project_image_without_account_or_upload() {
        let ctx = Context {
            call_id: None,
            session_id: None,
            cwd: Path::new(env!("CARGO_MANIFEST_DIR")),
            model: &object! {input:["text","image"]},
            cancel: &Default::default(),
            resize: true,
            interactive: false,
        };
        let response = execute(
            "look_at_image",
            &object! {path:"docs/brand/icon-512.png",question:"What color is the icon?"},
            "",
            &ctx,
        )
        .unwrap();
        assert_eq!(response["details"]["native"], true);
        assert_eq!(response["content"][1]["type"], "image");
        assert!(
            response["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("color")
        );
    }

    #[test]
    fn real_png_round_trips_to_a_unique_file_and_rejects_wrong_mime() {
        let root = std::env::temp_dir().join(crate::freepi::new_uuid());
        std::fs::create_dir(&root).unwrap();
        let bytes = include_bytes!("../../docs/brand/icon-512.png");
        let mut data = object! {media_type:"image/png",image_b64:STANDARD.encode(bytes)};
        let first = save(&root, "../Icon", &data).unwrap();
        let second = save(&root, "../Icon", &data).unwrap();
        let rel = first["details"]["path"].as_str().unwrap();
        assert!(rel.starts_with("images/icon-"));
        assert_ne!(second["details"]["path"], rel);
        assert!(std::fs::read(root.join(rel)).unwrap() == bytes);
        assert!(!first.dump().contains("iVBORw0K"));
        data["media_type"] = "image/jpeg".into();
        assert!(save(&root, "cat", &data).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
