//! Script-visible tool samples. Formatting follows Pi's codemode/declarations.ts.
use json::JsonValue as Value;
use percent_encoding::percent_decode_str;

const INPUT_BUDGET: usize = 16_000;

pub(crate) fn identifier(name: &str) -> String {
    let mut id = String::new();
    for ch in name.chars() {
        let valid = ch.is_ascii_alphabetic()
            || matches!(ch, '_' | '$')
            || !id.is_empty() && ch.is_ascii_digit();
        id.push(if valid { ch } else { '_' });
    }
    if id.is_empty() { "_".into() } else { id }
}

fn union(types: impl Iterator<Item = String>) -> String {
    let mut unique = Vec::new();
    for ty in types {
        if ty == "unknown" {
            return ty;
        }
        if !unique.contains(&ty) {
            unique.push(ty);
        }
    }
    if unique.is_empty() {
        "never".into()
    } else {
        unique.join(" | ")
    }
}

struct Schema<'a> {
    root: &'a Value,
    resolving: Vec<String>,
    expansions: usize,
}

impl Schema<'_> {
    fn reference(&mut self, reference: &str) -> String {
        if self.expansions >= 32 || self.resolving.iter().any(|v| v == reference) {
            return "unknown".into();
        }
        let mut target = self.root;
        if reference != "#" {
            let Some(path) = reference.strip_prefix("#/") else {
                return "unknown".into();
            };
            for segment in path.split('/').filter(|key| !key.is_empty()) {
                let Ok(key) = percent_decode_str(segment).decode_utf8() else {
                    return "unknown".into();
                };
                target = &target[&key.replace("~1", "/").replace("~0", "~")];
            }
        }
        if !target.is_object() && !target.is_boolean() {
            return "unknown".into();
        }
        self.expansions += 1;
        self.resolving.push(reference.to_owned());
        let result = self.render(target);
        self.resolving.pop();
        result
    }

    fn render(&mut self, schema: &Value) -> String {
        if schema == false {
            return "never".into();
        }
        if let Some(reference) = schema["$ref"].as_str() {
            return self.reference(reference);
        }
        if schema.has_key("const") {
            return schema["const"].dump();
        }
        if schema["enum"].is_array() {
            return union(schema["enum"].members().map(Value::dump));
        }
        for key in ["anyOf", "oneOf"] {
            if schema[key].is_array() {
                return union(schema[key].members().map(|v| self.render(v)));
            }
        }
        if schema["allOf"].is_array() {
            let parts: Vec<_> = schema["allOf"]
                .members()
                .map(|v| self.render(v))
                .filter(|ty| ty != "unknown")
                .map(|ty| {
                    if ty.contains(" | ") {
                        format!("({ty})")
                    } else {
                        ty
                    }
                })
                .collect();
            return if parts.is_empty() {
                "unknown".into()
            } else {
                parts.join(" & ")
            };
        }
        if schema["type"].is_array() {
            return union(
                schema["type"]
                    .members()
                    .map(|ty| self.typed(schema, ty.as_str())),
            );
        }
        self.typed(schema, schema["type"].as_str())
    }

    fn typed(&mut self, schema: &Value, ty: Option<&str>) -> String {
        match ty {
            Some("integer" | "number") => "number".into(),
            Some(kind @ ("boolean" | "string" | "null")) => kind.into(),
            Some("object") => self.object(schema),
            Some("array") => self.array(schema),
            None if ["properties", "required", "additionalProperties"]
                .iter()
                .any(|k| schema.has_key(k)) =>
            {
                self.object(schema)
            }
            None if schema.has_key("items") || schema.has_key("prefixItems") => self.array(schema),
            _ => "unknown".into(),
        }
    }

    fn array(&mut self, schema: &Value) -> String {
        if schema.has_key("items") && !schema["items"].is_array() {
            return format!("Array<{}>", self.render(&schema["items"]));
        }
        let tuple = if schema["prefixItems"].is_array() {
            &schema["prefixItems"]
        } else {
            &schema["items"]
        };
        if tuple.is_empty() {
            return "unknown[]".into();
        }
        format!(
            "[{}]",
            tuple
                .members()
                .map(|v| self.render(v))
                .collect::<Vec<_>>()
                .join(", ")
        )
    }

    fn object(&mut self, schema: &Value) -> String {
        let mut props: Vec<_> = schema["properties"].entries().collect();
        props.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
        let mut members = Vec::new();
        for (name, property) in props {
            let key = if !name.is_empty() && identifier(name) == name {
                name.to_owned()
            } else {
                Value::from(name).dump()
            };
            let optional = if schema["required"].members().any(|key| key == name) {
                ""
            } else {
                "?"
            };
            members.push((
                property["description"].as_str().unwrap_or("").trim(),
                format!("{key}{optional}: {};", self.render(property)),
            ));
        }
        if schema.has_key("additionalProperties") && schema["additionalProperties"] != false {
            members.push((
                "",
                format!(
                    "[key: string]: {};",
                    self.render(&schema["additionalProperties"])
                ),
            ));
        } else if members.is_empty() && !schema.has_key("additionalProperties") {
            members.push(("", "[key: string]: unknown;".into()));
        }
        if members.is_empty() {
            return "{}".into();
        }
        if members
            .iter()
            .all(|(description, _)| description.is_empty())
        {
            return format!(
                "{{ {} }}",
                members
                    .into_iter()
                    .map(|(_, ty)| ty)
                    .collect::<Vec<_>>()
                    .join(" ")
            );
        }
        let mut out = String::from("{\n");
        for (description, member) in members {
            for line in description.lines().map(str::trim).filter(|s| !s.is_empty()) {
                out.push_str(&format!("  // {line}\n"));
            }
            out.push_str(&format!("  {}\n", member.replace('\n', "\n  ")));
        }
        out.push('}');
        out
    }
}

fn schema_type(root: &Value) -> String {
    Schema {
        root,
        resolving: Vec::new(),
        expansions: 0,
    }
    .render(root)
}

pub(super) fn sample(tool: &Value) -> String {
    let name = identifier(tool["name"].as_str().unwrap_or(""));
    let input = schema_type(&tool["parameters"]);
    let input = if input.encode_utf16().count() > INPUT_BUDGET {
        "unknown"
    } else {
        &input
    };
    let output = &tool["outputSchema"];
    let props = &output["properties"];
    let output_type = if props["content"]["type"] == "array"
        && props["content"]["items"]["type"] == "object"
        && props["isError"]["type"] == "boolean"
        && props["_meta"]["type"] == "object"
    {
        let ty = schema_type(&props["structuredContent"]);
        if ty == "unknown" {
            "CallToolResult".into()
        } else {
            format!("CallToolResult<{ty}>")
        }
    } else if output.is_null() {
        "string".into()
    } else {
        schema_type(output)
    };
    let description = tool["description"].as_str().unwrap_or("").trim();
    format!(
        "{description}\n\ncodemode tool declaration:\n```ts\ndeclare const tools: {{ {name}(args: {input}): Promise<{output_type}>; }};\n```"
    )
}
