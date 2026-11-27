//! Validation and coercion of ordinary JSON Schemas advertised by MCP servers.
use crate::Error;
use jsonschema::{Validator, error::ValidationErrorKind};
use serde_json::Value;
use std::collections::HashMap;

pub(super) struct Schema {
    source: Value,
    validator: Validator,
}

// Pi accepts both positional draft-07 items and 2020-12 prefixItems. Translate
// the old spelling for schemas without a declared dialect, including local defs.
fn modernize(schema: &mut Value) {
    let Some(obj) = schema.as_object_mut() else {
        return;
    };
    if obj.get("items").is_some_and(Value::is_array) {
        let tuple = obj.remove("items").unwrap();
        obj.entry("prefixItems").or_insert(tuple);
        if let Some(additional) = obj.remove("additionalItems") {
            obj.insert("items".into(), additional);
        }
    }
    // Draft-07 dependencies splits into two different keywords in 2020-12.
    if let Some(Value::Object(dependencies)) = obj.remove("dependencies") {
        let mut clauses = Vec::new();
        for (key, dependency) in dependencies {
            let keyword = if dependency.is_array() {
                "dependentRequired"
            } else {
                "dependentSchemas"
            };
            clauses.push(serde_json::json!({ (keyword): { (key): dependency } }));
        }
        if let Some(all) = obj
            .entry("allOf")
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
        {
            all.extend(clauses);
        }
    }
    for key in [
        "properties",
        "patternProperties",
        "$defs",
        "definitions",
        "dependentSchemas",
    ] {
        if let Some(children) = obj.get_mut(key).and_then(Value::as_object_mut) {
            children.values_mut().for_each(modernize);
        }
    }
    for key in ["prefixItems", "anyOf", "oneOf", "allOf"] {
        if let Some(children) = obj.get_mut(key).and_then(Value::as_array_mut) {
            children.iter_mut().for_each(modernize);
        }
    }
    for key in [
        "items",
        "contains",
        "additionalProperties",
        "unevaluatedItems",
        "unevaluatedProperties",
        "propertyNames",
        "if",
        "then",
        "else",
        "not",
    ] {
        if let Some(child) = obj.get_mut(key) {
            modernize(child);
        }
    }
}

fn compile(source: &Value) -> Result<Validator, String> {
    let mut schema = source.clone();
    if schema.get("$schema").is_none() {
        modernize(&mut schema);
    }
    jsonschema::options()
        .should_validate_formats(true)
        .build(&schema)
        .map_err(|e| e.to_string())
}

impl Schema {
    pub fn new(schema: &json::JsonValue) -> Result<Self, String> {
        let source = serde_json::from_str(&schema.dump()).map_err(|e| e.to_string())?;
        let validator = compile(&source)?;
        Ok(Self { source, validator })
    }

    pub fn validate(&self, name: &str, args: json::JsonValue) -> Result<json::JsonValue, Error> {
        let mut value = serde_json::from_str(&args.dump())?;
        let mut branches = Branches::default();
        normalize(&mut value, &self.source, &mut branches);
        coerce(&mut value, &self.source, &mut branches);
        let mut errors = Vec::new();
        for error in self.validator.iter_errors(&value) {
            let mut path = error
                .instance_path()
                .to_string()
                .trim_start_matches('/')
                .replace('/', ".");
            let message = match error.kind() {
                ValidationErrorKind::Required { property } => {
                    if !path.is_empty() {
                        path.push('.');
                    }
                    let key = property.as_str().unwrap_or_default();
                    path.push_str(key);
                    format!("must have required properties {key}")
                }
                ValidationErrorKind::Type {
                    kind: jsonschema::error::TypeKind::Single(ty),
                } => format!("must be {ty}"),
                ValidationErrorKind::Type {
                    kind: jsonschema::error::TypeKind::Multiple(types),
                } => {
                    format!(
                        "must be either {}",
                        types
                            .iter()
                            .map(|t| t.to_string())
                            .collect::<Vec<_>>()
                            .join(" or ")
                    )
                }
                ValidationErrorKind::AnyOf { .. } => "must match a schema in anyOf".into(),
                ValidationErrorKind::OneOfMultipleValid { .. }
                | ValidationErrorKind::OneOfNotValid { .. } => {
                    "must match exactly one schema in oneOf".into()
                }
                ValidationErrorKind::Not { .. } => "must not be valid".into(),
                ValidationErrorKind::Enum { .. } => {
                    "must be equal to one of the allowed values".into()
                }
                ValidationErrorKind::Constant { .. } => "must be equal to constant".into(),
                ValidationErrorKind::FalseSchema => "schema is false".into(),
                ValidationErrorKind::MultipleOf { multiple_of } => {
                    format!("must be multiple of {multiple_of}")
                }
                ValidationErrorKind::MinItems { limit } => {
                    format!("must not have fewer than {limit} items")
                }
                ValidationErrorKind::MaxItems { limit } => {
                    format!("must not have more than {limit} items")
                }
                ValidationErrorKind::Minimum { limit } => format!("must be >= {limit}"),
                ValidationErrorKind::Maximum { limit } => format!("must be <= {limit}"),
                ValidationErrorKind::ExclusiveMinimum { limit } => format!("must be > {limit}"),
                ValidationErrorKind::ExclusiveMaximum { limit } => format!("must be < {limit}"),
                ValidationErrorKind::MinLength { limit } => {
                    format!("must not have fewer than {limit} characters")
                }
                ValidationErrorKind::MaxLength { limit } => {
                    format!("must not have more than {limit} characters")
                }
                ValidationErrorKind::Pattern { pattern } => {
                    format!("must match pattern \"{pattern}\"")
                }
                ValidationErrorKind::Format { format } => format!("must match format \"{format}\""),
                ValidationErrorKind::AdditionalProperties { .. } => {
                    "must not have additional properties".into()
                }
                ValidationErrorKind::UniqueItems => "must not have duplicate items".into(),
                _ => error.to_string(),
            };
            errors.push(format!(
                "  - {}: {message}",
                if path.is_empty() { "root" } else { &path }
            ));
        }
        if errors.is_empty() {
            Ok(json::parse(&value.to_string())?)
        } else {
            Err(format!(
                "Validation failed for tool \"{name}\":\n{}\n\nReceived arguments:\n{}",
                errors.join("\n"),
                args.pretty(2)
            )
            .into())
        }
    }
}

#[derive(Default)]
struct Branches<'a>(HashMap<&'a Value, Option<Validator>>);
impl<'a> Branches<'a> {
    fn accepts(&mut self, schema: &'a Value, value: &Value) -> Option<bool> {
        self.0
            .entry(schema)
            .or_insert_with(|| compile(schema).ok())
            .as_ref()
            .map(|v| v.is_valid(value))
    }
}

fn item(schema: &Value, index: usize) -> Option<&Value> {
    let items = schema.get("items")?;
    if items.is_array() {
        items.get(index)
    } else {
        Some(items)
    }
}

fn normalize<'a>(value: &mut Value, schema: &'a Value, branches: &mut Branches<'a>) {
    if let Some(items) = value.as_array_mut() {
        for (index, child) in items.iter_mut().enumerate() {
            if let Some(s) = item(schema, index) {
                normalize(child, s, branches);
            }
        }
    } else if let (Some(obj), Some(props)) =
        (value.as_object_mut(), schema["properties"].as_object())
    {
        for (key, s) in props {
            let Some(child) = obj.get_mut(key) else {
                continue;
            };
            let required = schema["required"]
                .as_array()
                .is_some_and(|a| a.iter().any(|p| p.as_str() == Some(key)));
            if child.is_null()
                && !required
                && !s["$ref"].is_string()
                && branches.accepts(s, child) == Some(false)
            {
                obj.remove(key);
            } else {
                normalize(child, s, branches);
            }
        }
    }
}

fn matches_type(value: &Value, ty: &str) -> bool {
    match ty {
        "integer" => value.as_f64().is_some_and(|n| n.fract() == 0.0),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        "string" => value.is_string(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        "null" => value.is_null(),
        _ => false,
    }
}
fn number(raw: &str) -> Option<f64> {
    let text = raw.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let radix = match text.get(..2).unwrap_or("").to_ascii_lowercase().as_str() {
        "0x" => 16,
        "0o" => 8,
        "0b" => 2,
        _ => return text.parse().ok(),
    };
    if text.len() == 2 {
        return None;
    }
    text[2..].chars().try_fold(0.0, |n, c| {
        Some(n * f64::from(radix) + f64::from(c.to_digit(radix)?))
    })
}

fn primitive(value: &Value, ty: &str) -> Option<Value> {
    match ty {
        "number" | "integer" => {
            let n = match value {
                Value::Null => 0.0,
                Value::Bool(b) => f64::from(*b as u8),
                Value::String(s) => number(s)?,
                _ => return None,
            };
            if !n.is_finite() || (ty == "integer" && n.fract() != 0.0) {
                return None;
            }
            if n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0 {
                Some((n as i64).into())
            } else {
                Some(n.into())
            }
        }
        "boolean" => match value {
            Value::Null => Some(false.into()),
            Value::String(s) if s == "true" => Some(true.into()),
            Value::String(s) if s == "false" => Some(false.into()),
            n if n.as_f64() == Some(0.0) => Some(false.into()),
            n if n.as_f64() == Some(1.0) => Some(true.into()),
            _ => None,
        },
        "string" if value.is_null() => Some("".into()),
        "string" if value.is_boolean() => Some(value.to_string().into()),
        "string" if value.is_number() => {
            let n = value.as_f64()?;
            let text = if n == 0.0 {
                "0".to_owned()
            } else if (1e-6..1e21).contains(&n.abs()) {
                n.to_string()
            } else {
                let exp = format!("{n:e}");
                if n.abs() >= 1e21 {
                    exp.replace('e', "e+")
                } else {
                    exp
                }
            };
            Some(text.into())
        }
        "null"
            if value.as_str() == Some("")
                || value.as_f64() == Some(0.0)
                || value.as_bool() == Some(false) =>
        {
            Some(Value::Null)
        }
        _ => None,
    }
}

fn coerce<'a>(value: &mut Value, schema: &'a Value, branches: &mut Branches<'a>) {
    if let Some(all) = schema["allOf"].as_array() {
        for branch in all {
            coerce(value, branch, branches);
        }
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(choices) = schema[key].as_array()
            && !choices
                .iter()
                .any(|s| branches.accepts(s, value) == Some(true))
        {
            for branch in choices {
                let mut candidate = value.clone();
                coerce(&mut candidate, branch, branches);
                if branches.accepts(branch, &candidate) == Some(true) {
                    *value = candidate;
                    break;
                }
            }
        }
    }
    let types = &schema["type"];
    let types = types
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(std::slice::from_ref(types));
    if !types
        .iter()
        .filter_map(Value::as_str)
        .any(|t| matches_type(value, t))
        && let Some(candidate) = types
            .iter()
            .filter_map(Value::as_str)
            .find_map(|t| primitive(value, t))
    {
        *value = candidate;
    }
    if let Some(obj) = value.as_object_mut()
        && types.iter().any(|t| t == "object")
    {
        for (key, child) in obj {
            let child_schema = schema["properties"]
                .get(key)
                .or_else(|| schema.get("additionalProperties").filter(|v| v.is_object()));
            if let Some(s) = child_schema {
                coerce(child, s, branches);
            }
        }
    } else if let Some(items) = value.as_array_mut()
        && types.iter().any(|t| t == "array")
    {
        for (i, child) in items.iter_mut().enumerate() {
            if let Some(s) = item(schema, i) {
                coerce(child, s, branches);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema(text: &str) -> Schema {
        Schema::new(&json::parse(text).unwrap()).unwrap()
    }

    #[test]
    fn optional_nulls_unions_and_nested_coercion_match_plain_pi_schemas() {
        let validator = schema(
            r##"{
            "type":"object","properties":{
                "absent":{"type":"string"},"nullable":{"type":["integer","null"]},
                "ref":{"$ref":"#/$defs/nullable"},"union":{"anyOf":[{"type":"integer"},{"type":"string"}]},
                "branch":{"oneOf":[{"type":"integer","minimum":20},{"type":"boolean"}]},
                "tuple":{"type":"array","items":[{"type":"integer"},{"type":"string"}]},
                "map":{"type":"object","additionalProperties":{"type":"boolean"}},
                "all":{"allOf":[{"type":"integer"},{"minimum":3}]}
            },"$defs":{"nullable":{"type":["string","null"]}}
        }"##,
        );
        let source = json::parse(r#"{"absent":null,"nullable":null,"ref":null,"union":"7","branch":"false","tuple":["0x10",null],"map":{"b":1},"all":"3"}"#).unwrap();
        let result = validator.validate("fixture", source).unwrap();
        assert_eq!(result,json::parse(r#"{"nullable":null,"ref":null,"union":"7","branch":false,"tuple":[16,""],"map":{"b":true},"all":3}"#).unwrap());
    }

    #[test]
    fn constraints_local_references_and_exclusive_unions_reject_invalid_inputs() {
        let validator = schema(
            r##"{
            "type":"object","required":["tags","code","n","choice"],"additionalProperties":false,
            "properties":{"tags":{"type":"array","uniqueItems":true,"minItems":1,"items":{"type":"string"}},
                "code":{"$ref":"#/$defs/code"},"n":{"type":"integer","minimum":2,"maximum":9},
                "choice":{"oneOf":[{"type":"integer"},{"type":"number"}]}},
            "$defs":{"code":{"type":"string","pattern":"^[A-Z]{2}$"}}
        }"##,
        );
        let args =
            json::parse(r#"{"extra":0,"tags":["a","a"],"code":"no","n":"1","choice":4}"#).unwrap();
        let error = validator
            .validate("fixture", args.clone())
            .unwrap_err()
            .to_string();
        for detail in [
            "additional properties",
            "duplicate items",
            "code:",
            "n: must be >= 2",
            "choice:",
        ] {
            assert!(error.contains(detail), "{error}");
        }
        assert!(error.ends_with(&args.pretty(2)));
    }

    #[test]
    fn plain_schema_does_not_apply_typebox_scalar_or_case_conversions() {
        for (ty, raw) in [
            ("array", "1"),
            ("boolean", r#""TRUE""#),
            ("integer", r#""""#),
        ] {
            let schema = schema(&format!(
                r#"{{"type":"object","properties":{{"p":{{"type":"{ty}"}}}}}}"#
            ));
            let value = json::parse(&format!(r#"{{"p":{raw}}}"#)).unwrap();
            assert!(schema.validate("fixture", value).is_err());
        }
    }
}
