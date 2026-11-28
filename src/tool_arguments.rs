//! Argument preparation and TypeBox-compatible coercion for Pi's built-in tool schemas.
use crate::Error;
use json::{JsonValue as Value, object};

fn bool_value(value: &Value) -> Option<bool> {
    if let Some(v) = value.as_bool() {
        return Some(v);
    }
    match value.as_str() {
        Some(s) if s == "1" || s.eq_ignore_ascii_case("true") => Some(true),
        Some(s) if s == "0" || s.eq_ignore_ascii_case("false") => Some(false),
        _ if *value == 1 => Some(true),
        _ if *value == 0 => Some(false),
        _ => None,
    }
}

fn number_value(value: &Value) -> Option<f64> {
    if let Some(b) = bool_value(value) {
        return Some(u8::from(b) as f64);
    }
    let s = value.as_str()?.trim();
    if s.is_empty() {
        return Some(0.0);
    }
    let radix = match s.get(..2).unwrap_or("").to_ascii_lowercase().as_str() {
        "0x" => 16,
        "0o" => 8,
        "0b" => 2,
        _ => return s.parse().ok().filter(|n: &f64| n.is_finite()),
    };
    if s.len() == 2 {
        return None;
    }
    s[2..]
        .chars()
        .try_fold(0.0, |n, c| {
            Some(n * f64::from(radix) + f64::from(c.to_digit(radix)?))
        })
        .filter(|n| n.is_finite())
}

fn child_path(base: &str, key: &str) -> String {
    if base.is_empty() {
        key.to_owned()
    } else {
        format!("{base}.{key}")
    }
}

fn convert(value: &mut Value, schema: &Value, path: &str, errors: &mut Vec<String>) {
    if let Some(branches) = ["anyOf", "oneOf"]
        .into_iter()
        .find(|key| schema[*key].is_array())
    {
        for branch in schema[branches].members() {
            let mut candidate = value.clone();
            let mut issues = Vec::new();
            convert(&mut candidate, branch, path, &mut issues);
            if issues.is_empty() {
                *value = candidate;
                return;
            }
        }
        errors.push(format!("  - {path}: must match an allowed schema"));
        return;
    }
    if schema["enum"].is_array() && !schema["enum"].members().any(|item| item == value)
        || schema.has_key("const") && schema["const"] != *value
    {
        errors.push(format!("  - {path}: must match an allowed value"));
        return;
    }
    if schema["type"].is_array() {
        for ty in schema["type"].members() {
            let mut branch = schema.clone();
            branch["type"] = ty.clone();
            let mut candidate = value.clone();
            let mut issues = Vec::new();
            convert(&mut candidate, &branch, path, &mut issues);
            if issues.is_empty() {
                *value = candidate;
                return;
            }
        }
        errors.push(format!("  - {path}: must match an allowed type"));
        return;
    }
    let Some(ty) = schema["type"].as_str() else {
        return;
    };
    match ty {
        "object" if value.is_object() => {
            let missing: Vec<_> = schema["required"]
                .members()
                .filter_map(Value::as_str)
                .filter(|key| !value.has_key(key))
                .collect();
            if let Some(first) = missing.first() {
                errors.push(format!(
                    "  - {}: must have required properties {}",
                    child_path(path, first),
                    missing.join(", ")
                ));
            }
            for (key, child) in schema["properties"].entries() {
                if !value.has_key(key) {
                    continue;
                }
                if value[key].is_null() && !schema["required"].members().any(|k| k == key) {
                    value.remove(key);
                } else {
                    convert(&mut value[key], child, &child_path(path, key), errors);
                }
            }
            return;
        }
        "array" => {
            if !value.is_array() {
                *value = vec![std::mem::replace(value, Value::Null)].into();
            }
            for (i, item) in value.members_mut().enumerate() {
                convert(
                    item,
                    &schema["items"],
                    &child_path(path, &i.to_string()),
                    errors,
                );
            }
            return;
        }
        "string" if !value.is_array() && !value.is_object() => {
            if !value.is_string() {
                *value = value.dump().into();
            }
            return;
        }
        "boolean" => {
            if let Some(b) = bool_value(value) {
                *value = b.into();
                return;
            }
        }
        "null" if value.is_null() => return,
        "integer" => {
            if let Some(n) = value
                .as_f64()
                .or_else(|| number_value(value))
                .filter(|n| n.fract() == 0.0)
            {
                if !value.is_number() {
                    *value = n.into();
                }
                return;
            }
        }
        "number" if value.is_number() => return,
        "number" => {
            if let Some(n) = number_value(value) {
                *value = n.into();
                return;
            }
        }
        _ => {}
    }
    errors.push(format!(
        "  - {}: must be {ty}",
        if path.is_empty() { "root" } else { path }
    ));
}

fn single_edit(v: &Value) -> bool {
    v["oldText"].is_string() && v["newText"].is_string()
}

fn prepare_edit(args: &mut Value) {
    prepare_edit_in_place(args);
    if single_edit(args) {
        let old = args.remove("oldText");
        let new = args.remove("newText");
        if !args["edits"].is_array() {
            args["edits"] = Value::new_array();
        }
        args["edits"]
            .push(object! {oldText:old,newText:new})
            .expect("array");
    }
}

/// The part of `prepareEditArguments` that mutates the caller's object. Pi
/// returns a new object for the legacy top-level shape, so only these edits
/// conversions are observable in the live assistant message.
fn prepare_edit_in_place(args: &mut Value) {
    if !args.is_object() {
        return;
    }
    if let Some(parsed) = args["edits"].as_str().and_then(|s| json::parse(s).ok()) {
        if parsed.is_array() {
            args["edits"] = parsed;
        } else if single_edit(&parsed) {
            args["edits"] = vec![parsed].into();
        }
    } else if single_edit(&args["edits"]) {
        args["edits"] = vec![args["edits"].clone()].into();
    }
}

/// Applies a tool's ``prepareArguments`` compatibility shim in place for
/// validation and execution. Pi's edit tool also folds the legacy top-level
/// shape into `edits`.
pub(crate) fn prepare(name: &str, arguments: &mut Value) {
    if name == "edit" {
        prepare_edit(arguments);
    }
}

/// The subset of ``prepareArguments`` that Pi mutates in the caller's object.
/// Only these changes reach the live assistant message and later turns; the
/// legacy top-level rewrite returns a new object and leaves history untouched.
pub(crate) fn prepare_history(name: &str, arguments: &mut Value) {
    if name == "edit" {
        prepare_edit_in_place(arguments);
    }
}

pub fn validate(name: &str, mut arguments: Value, schema: &Value) -> Result<Value, Error> {
    prepare(name, &mut arguments);
    let mut coerced = arguments.clone();
    let mut errors = Vec::new();
    convert(&mut coerced, schema, "", &mut errors);
    if errors.is_empty() {
        Ok(coerced)
    } else {
        Err(format!(
            "Validation failed for tool \"{name}\":\n{}\n\nReceived arguments:\n{}",
            errors.join("\n"),
            arguments.pretty(2)
        )
        .into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_coercion_matches_pi_for_boolean_numeric_and_missing_fields() {
        let args =
            object! {pattern:false,ignoreCase:"TRUE",literal:"0",limit:"0x10",context:Value::Null};
        let normalized = crate::tools::validate("grep", args).unwrap();
        assert_eq!(
            normalized,
            object! {pattern:"false",ignoreCase:true,literal:false,limit:16}
        );
        for (raw, expected) in [
            ("5", 5.0),
            (" 2.5 ", 2.5),
            ("1e2", 100.0),
            ("", 0.0),
            ("False", 0.0),
        ] {
            assert_eq!(
                crate::tools::validate("read", object! {path:"p",limit:raw}).unwrap()["limit"]
                    .as_f64(),
                Some(expected)
            );
        }
        let invalid = object! {edits:vec![object!{oldText:Value::new_array()}]};
        let error = crate::tools::validate("edit", invalid.clone())
            .unwrap_err()
            .to_string();
        assert_eq!(
            error,
            format!(
                "Validation failed for tool \"edit\":\n  - path: must have required properties path\n  - edits.0.newText: must have required properties newText\n  - edits.0.oldText: must be string\n\nReceived arguments:\n{}",
                invalid.pretty(2)
            )
        );
    }

    #[test]
    fn only_in_place_edit_preparation_reaches_live_history() {
        let string_edits = object! {path:"f",edits:"[{\"oldText\":\"a\",\"newText\":\"b\"}]"};
        let mut history = string_edits.clone();
        prepare_history("edit", &mut history);
        assert_eq!(
            history,
            object! {path:"f",edits:[{oldText:"a",newText:"b"}]}
        );
        let mut validation = string_edits;
        prepare("edit", &mut validation);
        assert_eq!(history, validation);

        let legacy = object! {path:"f",oldText:"a",newText:"b"};
        let mut history = legacy.clone();
        prepare_history("edit", &mut history);
        assert_eq!(history, legacy);
        let mut validation = legacy;
        prepare("edit", &mut validation);
        assert_eq!(
            validation,
            object! {path:"f",edits:[{oldText:"a",newText:"b"}]}
        );

        let both = object! {path:"f",edits:"[{\"oldText\":\"a\",\"newText\":\"b\"}]",oldText:"c",newText:"d"};
        let mut history = both.clone();
        prepare_history("edit", &mut history);
        assert_eq!(
            history,
            object! {path:"f",edits:[{oldText:"a",newText:"b"}],oldText:"c",newText:"d"}
        );
        let mut validation = both;
        prepare("edit", &mut validation);
        assert_eq!(
            validation,
            object! {path:"f",edits:[{oldText:"a",newText:"b"},{oldText:"c",newText:"d"}]}
        );
    }
}
