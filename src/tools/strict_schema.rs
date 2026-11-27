//! JSON Schema normalization for provider constrained sampling.
use crate::Error;
use json::{JsonValue as Value, object};

fn allows_null(schema: &Value) -> bool {
    schema["type"] == "null"
        || schema["type"].members().any(|kind| kind == "null")
        || (schema.has_key("const") && schema["const"].is_null())
        || schema["enum"].members().any(Value::is_null)
        || schema["anyOf"].members().any(allows_null)
}

type UnsupportedKeyword = fn(&str, &Value) -> bool;

fn make_strict_schema(
    schema: &mut Value,
    unsupported_keyword: Option<UnsupportedKeyword>,
) -> Result<(), String> {
    if !schema.is_object() {
        return Err("boolean schemas are unsupported".into());
    }
    if let Some(keyword) = [
        "$ref",
        "$defs",
        "definitions",
        "allOf",
        "oneOf",
        "patternProperties",
        "dependentSchemas",
        "dependencies",
        "unevaluatedProperties",
        "propertyNames",
        "contains",
        "prefixItems",
        "not",
        "if",
        "then",
        "else",
    ]
    .into_iter()
    .find(|keyword| schema.has_key(keyword))
    {
        return Err(format!("{keyword} schemas are unsupported"));
    }
    if let Some(check) = unsupported_keyword
        && let Some((keyword, value)) = schema.entries().find(|(key, value)| check(key, value))
    {
        return Err(format!("{keyword}: {} is unsupported", value.dump()));
    }
    if schema.has_key("anyOf") {
        if !schema["anyOf"].is_array() || schema["anyOf"].is_empty() {
            return Err("anyOf must contain at least one schema".into());
        }
        for variant in schema["anyOf"].members_mut() {
            let kind = &variant["type"];
            if matches!(kind.as_str(), Some("object" | "array"))
                || kind
                    .members()
                    .any(|kind| matches!(kind.as_str(), Some("object" | "array")))
                || variant.has_key("properties")
                || variant.has_key("items")
            {
                return Err("object and array unions are unsupported".into());
            }
            make_strict_schema(variant, unsupported_keyword)?;
        }
    }
    if schema.has_key("items") {
        if schema["items"].is_array() {
            return Err("tuple schemas are unsupported".into());
        }
        make_strict_schema(&mut schema["items"], unsupported_keyword)?;
    }
    if schema["type"] != "object" {
        return if schema.has_key("properties") {
            Err("properties require type object".into())
        } else {
            Ok(())
        };
    }
    if schema.has_key("additionalProperties") && schema["additionalProperties"] != false {
        return Err("schema-valued or true additionalProperties is unsupported".into());
    }
    if schema.has_key("properties") && !schema["properties"].is_object() {
        return Err("object properties must be a schema map".into());
    }
    let required = schema["required"].clone();
    if schema.has_key("required")
        && (!required.is_array() || required.members().any(|key| !key.is_string()))
    {
        return Err("object required must be a string array".into());
    }
    if required
        .members()
        .filter_map(Value::as_str)
        .any(|key| !schema["properties"].has_key(key))
    {
        return Err("required contains an unknown property".into());
    }
    let mut names = Vec::new();
    if schema.has_key("properties") {
        for (key, property) in schema["properties"].entries_mut() {
            make_strict_schema(property, unsupported_keyword)?;
            if !required.members().any(|name| name == key) && !allows_null(property) {
                *property = object! {anyOf:vec![property.clone(),object!{"type":"null"}]};
            }
            names.push(key.to_owned());
        }
    }
    schema["required"] = names.into();
    schema["additionalProperties"] = false.into();
    Ok(())
}

pub(crate) fn tool_parameters(
    definition: &Value,
    supports_strict: bool,
) -> Result<(Value, bool), Error> {
    tool_parameters_with(definition, supports_strict, None)
}

pub(crate) fn tool_parameters_with(
    definition: &Value,
    supports_strict: bool,
    unsupported_keyword: Option<UnsupportedKeyword>,
) -> Result<(Value, bool), Error> {
    let function = &definition["function"];
    let sampling = &definition["constrainedSampling"];
    let mut parameters = function["parameters"].clone();
    let strict = if sampling["type"] == "json_schema" {
        if !supports_strict {
            if sampling["strict"] == "require" {
                return Err(format!(
                    "Tool \"{}\" requires JSON-schema constrained sampling, but strict tools are unsupported.",
                    function["name"]
                ).into());
            }
            return Ok((parameters, false));
        }
        let mut strict_parameters = parameters.clone();
        let normalized = if strict_parameters["type"] == "object" {
            make_strict_schema(&mut strict_parameters, unsupported_keyword)
        } else {
            Err("root schema must have type object".into())
        };
        match normalized {
            Ok(()) => {
                parameters = strict_parameters;
                true
            }
            Err(error) if sampling["strict"] == "require" => {
                return Err(format!(
                    "Tool \"{}\" requires JSON-schema constrained sampling, but {error}.",
                    function["name"]
                )
                .into());
            }
            Err(_) => false,
        }
    } else {
        false
    };
    Ok((parameters, strict))
}
