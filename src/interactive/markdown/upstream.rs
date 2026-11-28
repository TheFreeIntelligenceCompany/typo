//! Batched adapter used by `tests/reference/run-markdown-suite.mjs`.
//!
//! The original pinned `packages/tui/test/markdown.test.ts` suite runs twice:
//! once against Pi's own `Markdown` component and once with that component
//! replaced by the production Rust renderer. Each render request observed in
//! the Pi pass arrives here as JSON and its Rust rows are written back, so the
//! unmodified upstream assertions decide every verdict.
use super::{DefaultStyle, Markdown};
use std::collections::HashMap;

const THEME_KEYS: [&str; 10] = [
    "Heading",
    "Link",
    "LinkUrl",
    "Code",
    "CodeBlock",
    "CodeBlockBorder",
    "Quote",
    "QuoteBorder",
    "Hr",
    "ListBullet",
];

fn string(value: &json::JsonValue) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn number(value: &json::JsonValue) -> usize {
    value.as_usize().unwrap_or_default()
}

fn colors(request: &json::JsonValue) -> HashMap<String, String> {
    let theme = &request["theme"];
    THEME_KEYS
        .into_iter()
        .map(|key| (key.to_owned(), string(&theme[key])))
        .collect()
}

fn default_style(request: &json::JsonValue) -> Option<DefaultStyle> {
    let style = &request["defaultStyle"];
    style.has_key("color").then(|| DefaultStyle {
        color: Some(string(&style["color"])),
        italic: style["italic"].as_bool().unwrap_or(false),
    })
}

fn render(request: &json::JsonValue) -> Markdown {
    let options = &request["options"];
    Markdown {
        output_pad: number(&request["paddingX"]),
        transformer: None,
        colors: colors(request).into(),
        styled: true,
        hyperlinks: request["hyperlinks"].as_bool().unwrap_or(false),
        preserve_ordered_list_markers: options["preserveOrderedListMarkers"]
            .as_bool()
            .unwrap_or(false),
        preserve_backslash_escapes: options["preserveBackslashEscapes"]
            .as_bool()
            .unwrap_or(false),
        render_latex: options["renderLatex"].as_bool().unwrap_or(true),
        faint_dim: false,
        default_style: default_style(request),
    }
}

#[test]
#[ignore = "driven by tests/reference/run-markdown-suite.mjs on the pinned Pi checkout"]
fn upstream_suite_adapter() {
    let inputs = std::fs::read_to_string(std::env::var_os("PI_UPSTREAM_INPUTS").unwrap()).unwrap();
    let inputs = json::parse(&inputs).unwrap();
    let mut results = json::JsonValue::new_array();
    for call in inputs.members() {
        assert_eq!(call["op"].as_str(), Some("render"), "unsupported operation");
        let request = &call["args"];
        let source = string(&request["source"]);
        let width = number(&request["width"]).max(1);
        let output = render(request).render(&source, width, "assistant", false);
        let mut rows = json::JsonValue::new_array();
        for row in output.split('\n') {
            rows.push(row).unwrap();
        }
        results.push(rows).unwrap();
    }
    std::fs::write(
        std::env::var_os("PI_UPSTREAM_OUTPUTS").unwrap(),
        results.dump(),
    )
    .unwrap();
}
