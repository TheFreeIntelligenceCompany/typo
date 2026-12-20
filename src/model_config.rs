//! Pi's models.json accepts line comments and trailing commas outside strings.
use crate::Error;
use json::JsonValue as Value;
use std::path::Path;

pub(crate) fn load(path: &Path) -> Result<Value, Error> {
    match std::fs::read(path) {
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
    Ok(config)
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
