//! Pi's models.json accepts line comments and trailing commas outside strings.
use crate::Error;
use json::JsonValue as Value;
use std::{
    cell::Cell,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

thread_local! {
    static KEPT: Cell<Option<PathBuf>> = const { Cell::new(None) };
}

/// Typo writes plain UTF-8 JSON, so a file that holds comments, or bytes that are not UTF-8,
/// is copied aside before it is rewritten.
pub(crate) fn keep_comments(path: &Path, announce: bool) -> std::io::Result<()> {
    let old = match crate::resources::read_regular(path) {
        Ok(old) => old,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let text = String::from_utf8_lossy(&old);
    // Stripping shortens the text only when there is a comment to remove.
    if std::str::from_utf8(&old).is_ok() && strip_comments(&text).len() == text.len() {
        return Ok(());
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut number = 1u32;
    loop {
        let backup = path.with_file_name(match number {
            1 => format!("{name}.bak"),
            _ => format!("{name}.bak.{number}"),
        });
        match options.open(&backup) {
            Ok(mut file) => {
                file.write_all(&old)?;
                file.set_permissions(fs::metadata(path)?.permissions())?;
                file.sync_all()?;
                if announce {
                    KEPT.set(Some(backup));
                }
                return Ok(());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => number += 1,
            Err(e) => return Err(e),
        }
    }
}

/// What to add to the message after a save that made such a copy; empty otherwise.
pub(crate) fn kept_note() -> String {
    KEPT.take()
        .map(|path| format!(" The old file, as you wrote it, is kept in {}.", path.display()))
        .unwrap_or_default()
}

pub(crate) fn load(path: &Path) -> Result<Value, Error> {
    match crate::resources::read_regular(path) {
        Ok(bytes) => parse(&String::from_utf8_lossy(&bytes), path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Value::new_object()),
        Err(e) => Err(format!(
            "Failed to load models.json: {e}\n\nFile: {}",
            path.display()
        )
        .into()),
    }
}

pub(crate) fn parse(input: &str, path: &Path) -> Result<Value, Error> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let config = json::parse(input)
        .or_else(|_| json::parse(&strip_comments(input)))
        .map_err(|e| {
            format!(
                "Failed to parse models.json: {e}\n\nFile: {}",
                path.display()
            )
        })?;
    static SCHEMA: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| {
        json::parse(include_str!("../data/model-config-schema.json"))
            .expect("bundled model configuration schema")
    });
    let mut errors = Vec::new();
    validate(&config, &SCHEMA, &SCHEMA["$defs"], "", &mut errors);
    if !errors.is_empty() {
        return Err(format!(
            "Invalid models.json schema:\n{}\n\nFile: {}",
            errors.join("\n"),
            path.display()
        )
        .into());
    }
    let mut config = config;
    whole_limits(&mut config);
    Ok(config)
}

/// A token count, also when written as `200000.0` or `1e6`.
pub(crate) fn whole(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| {
        let n = value.as_f64()?;
        (n >= 0.0 && n.fract() == 0.0 && n < 9e15).then_some(n as u64)
    })
}

/// Readers of the limits take integers only, and would treat `1e6` as not set.
fn whole_limits(config: &mut Value) {
    let normalize = |model: &mut Value| {
        for key in ["contextWindow", "maxTokens"] {
            if let Some(n) = whole(&model[key]) {
                model[key] = n.into();
            }
        }
    };
    let ids: Vec<String> = config["providers"].entries().map(|(id, _)| id.to_owned()).collect();
    for id in ids {
        let provider = &mut config["providers"][id.as_str()];
        if provider["models"].is_array() {
            for index in 0..provider["models"].len() {
                normalize(&mut provider["models"][index]);
            }
        }
        let overridden: Vec<String> = provider["modelOverrides"].entries().map(|(id, _)| id.to_owned()).collect();
        for model in overridden {
            normalize(&mut provider["modelOverrides"][model.as_str()]);
        }
    }
}

fn child_path(parent: &str, key: &str) -> String {
    if parent.is_empty() {
        key.to_owned()
    } else {
        format!("{parent}.{key}")
    }
}

// The pinned schema uses these JSON Schema keywords. Additional properties are
// accepted unless the schema gives them a type (provider IDs and header names).
fn validate(
    value: &Value,
    schema: &Value,
    definitions: &Value,
    path: &str,
    errors: &mut Vec<String>,
) {
    if let Some(reference) = schema["$ref"].as_str() {
        let key = reference
            .strip_prefix("#/$defs/")
            .expect("local schema reference");
        return validate(value, &definitions[key], definitions, path, errors);
    }
    let location = if path.is_empty() { "root" } else { path };
    if schema["anyOf"].is_array() {
        let mut issues = Vec::new();
        if !schema["anyOf"].members().any(|branch| {
            issues.clear();
            validate(value, branch, definitions, path, &mut issues);
            issues.is_empty()
        }) {
            errors.push(format!("  - {location}: must match an allowed schema"));
        }
        return;
    }
    if schema.has_key("const") && *value != schema["const"] {
        errors.push(format!(
            "  - {location}: expected {}",
            schema["const"].dump()
        ));
        return;
    }
    let Some(kind) = schema["type"].as_str() else {
        return;
    };
    let valid = match kind {
        "object" if value.is_object() => {
            for required in schema["required"].members().filter_map(Value::as_str) {
                if !value.has_key(required) {
                    errors.push(format!(
                        "  - {}: required property missing",
                        child_path(path, required)
                    ));
                }
            }
            for (key, item) in value.entries() {
                let field = &schema["properties"][key];
                let field = if field.is_null() {
                    &schema["additionalProperties"]
                } else {
                    field
                };
                if field.is_object() {
                    validate(item, field, definitions, &child_path(path, key), errors);
                }
            }
            true
        }
        "array" if value.is_array() => {
            for (index, item) in value.members().enumerate() {
                validate(
                    item,
                    &schema["items"],
                    definitions,
                    &child_path(path, &index.to_string()),
                    errors,
                );
            }
            if let Some(max) = schema["maxItems"].as_usize()
                && value.len() > max
            {
                errors.push(format!("  - {location}: must have at most {max} items"));
            }
            true
        }
        "string" if value.is_string() => {
            if let Some(min) = schema["minLength"].as_usize()
                && value.as_str().unwrap().chars().count() < min
            {
                errors.push(format!(
                    "  - {location}: must have at least {min} characters"
                ));
            }
            true
        }
        "number" | "integer" if value.is_number() => {
            let n = value.as_f64().unwrap();
            if let Some(min) = schema["minimum"].as_f64()
                && n < min
            {
                errors.push(format!("  - {location}: must be at least {min}"));
            }
            if let Some(max) = schema["maximum"].as_f64()
                && n > max
            {
                errors.push(format!("  - {location}: must be at most {max}"));
            }
            if let Some(min) = schema["exclusiveMinimum"].as_f64()
                && n <= min
            {
                errors.push(format!("  - {location}: must be greater than {min}"));
            }
            kind != "integer" || n.fract() == 0.0
        }
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        _ => false,
    };
    if !valid {
        errors.push(format!("  - {location}: expected {kind}"));
    }
}

fn strip_comments(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut quoted = false;
    let mut escaped = false;
    let mut comma = None;
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        i += 1;
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
        } else if byte == b'/' && bytes.get(i) == Some(&b'/') {
            i += bytes[i..]
                .iter()
                .position(|&b| b == b'\n')
                .unwrap_or(bytes.len() - i);
            continue;
        } else if !byte.is_ascii_whitespace() {
            if matches!(byte, b']' | b'}')
                && let Some(index) = comma
            {
                output[index] = b' ';
            }
            comma = (byte == b',').then_some(output.len());
            quoted = byte == b'"';
        }
        output.push(byte);
    }
    String::from_utf8(output).expect("removing ASCII comments preserves UTF-8")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_a_file_that_is_not_utf8_keeps_the_original_bytes() {
        let dir = std::env::temp_dir().join(format!("typo-latin1-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for (name, old) in [
            ("models.json", &b"{\"providers\":{\"a\":{\"name\":\"Jos\xe9\"}}}"[..]),
            ("settings.json", &b"{\"shellPath\":\"/opt/caf\xe9/bash\"}"[..]),
        ] {
            fs::write(dir.join(name), old).unwrap();
            crate::resources::update_json(&dir, name, |config| {
                config["theme"] = "dark".into();
                Ok(())
            })
            .unwrap();
            assert_eq!(fs::read(dir.join(format!("{name}.bak"))).unwrap(), old, "{name}");
        }
        fs::remove_dir_all(dir).unwrap();
        KEPT.take();
    }

    #[test]
    fn limits_written_as_floats_or_with_an_exponent_still_count() {
        let config = parse(
            r#"{"providers":{"a":{"models":[{"id":"m","contextWindow":1e6,"maxTokens":3.2e4}],"modelOverrides":{"o":{"contextWindow":200000.0}}}}}"#,
            Path::new("models.json"),
        )
        .unwrap();
        let model = &config["providers"]["a"]["models"][0];
        assert_eq!((model["contextWindow"].as_u64(), model["maxTokens"].as_u64()), (Some(1_000_000), Some(32_000)));
        assert_eq!(config["providers"]["a"]["modelOverrides"]["o"]["contextWindow"].as_u64(), Some(200_000));
        assert_eq!((whole(&1.5.into()), whole(&(-1).into())), (None, None));
    }

    #[test]
    fn validates_nested_overrides_without_coercing_provider_data() {
        let config = json::object! {providers: {team: {
            headers:{"x-account":"team"},
            models:[{id:"trial", input:["text","image"], promptCache:{short:5}}],
            modelOverrides:{trial:{inputLimits:{images:{resize:{jpegQuality:90}}}}},
            extraExtensionOption:true
        }}};
        let path = Path::new("models.json");
        assert!(parse(&config.dump(), path).is_ok());
        let mut invalid = config;
        invalid["providers"]["team"]["headers"]["x-account"] = true.into();
        invalid["providers"]["team"]["models"][0]["id"] = "".into();
        invalid["providers"]["team"]["models"][0]["promptCache"]["short"] = "5".into();
        invalid["providers"]["team"]["modelOverrides"]["trial"]["inputLimits"]["images"]["resize"]
            ["jpegQuality"] = 101.into();
        let report = parse(&invalid.dump(), path).unwrap_err().to_string();
        for field in [
            "headers.x-account",
            "models.0.id",
            "models.0.promptCache.short",
            "modelOverrides.trial.inputLimits.images.resize.jpegQuality",
        ] {
            assert!(
                report.contains(&format!("providers.team.{field}:")),
                "{report}"
            );
        }
    }

    #[test]
    fn rewriting_a_commented_file_keeps_the_old_text_in_a_free_name() {
        let dir = std::env::temp_dir().join(format!("typo-models-bak-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let text = "{\n  // my work servers\n  \"providers\": {}\n}\n";
        std::fs::write(dir.join("models.json"), text).unwrap();
        std::fs::write(dir.join("models.json.bak"), "earlier").unwrap();
        let save = || {
            crate::resources::update_json(&dir, "models.json", |doc| {
                doc["providers"]["team"] = json::object! {};
                Ok(())
            })
            .unwrap();
        };
        save();
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        assert_eq!(read("models.json.bak"), "earlier");
        assert_eq!(read("models.json.bak.2"), text);
        assert!(kept_note().contains("models.json.bak.2"));
        // The rewritten file has no comments, so there is nothing more to keep.
        save();
        assert!(!dir.join("models.json.bak.3").exists());
        assert_eq!(kept_note(), "");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn comments_and_trailing_commas_preserve_escaped_strings() {
        let text = r#"{"providers":{"test":{"baseUrl":"https://example.invalid/a,]",
                "name":"quote \"// still text", // comment before closing
                "models":[{"id":"模型"},],},},} // last comment"#;
        let model = parse(text, Path::new("models.json")).unwrap();
        assert_eq!(model["providers"]["test"]["name"], "quote \"// still text");
        assert_eq!(model["providers"]["test"]["models"][0]["id"], "模型");
        assert_eq!(
            model["providers"]["test"]["baseUrl"],
            "https://example.invalid/a,]"
        );
        assert!(
            parse(
                r#"{"providers":{/* block comments */}}"#,
                Path::new("models.json")
            )
            .is_err()
        );
    }
}
