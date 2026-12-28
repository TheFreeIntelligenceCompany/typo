use json::JsonValue as Value;
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Block {
    pub(crate) code: String,
    language: String,
}

impl Block {
    /// Format a picker row, where index 1 denotes the newest block.
    pub(crate) fn label(&self, index: usize) -> String {
        let line_count = if self.code.is_empty() {
            0
        } else {
            self.code.matches('\n').count() + 1
        };
        let lines = if line_count == 1 {
            "1 line".to_owned()
        } else {
            format!("{line_count} lines")
        };
        let tag = if self.language.is_empty() {
            lines
        } else {
            format!("{} ({lines})", self.language)
        };
        let preview = self
            .code
            .lines()
            .map(|line| clean_picker_text(line.trim()))
            .find(|line| !line.is_empty())
            .map(|line| {
                let chars: Vec<char> = line.chars().collect();
                if chars.len() > 48 {
                    format!("{}...", chars[..45].iter().collect::<String>())
                } else {
                    line
                }
            })
            .unwrap_or_else(|| "(empty)".to_owned());
        format!("#{index} · {tag} — {preview}")
    }
}

/// Extract fenced code blocks from assistant messages, oldest first.
pub(crate) fn blocks<'a>(messages: impl IntoIterator<Item = &'a Value>) -> Vec<Block> {
    let mut result = Vec::new();
    for entry in messages {
        if entry["type"] != "message" || entry["message"]["role"] != "assistant" {
            continue;
        }
        let content = &entry["message"]["content"];
        if let Some(text) = content.as_str() {
            result.extend(fenced_blocks(text));
        } else {
            for part in content.members() {
                if part["type"] == "text"
                    && let Some(text) = part["text"].as_str()
                {
                    result.extend(fenced_blocks(text));
                }
            }
        }
    }
    result
}

/// Select a fenced block by distance from newest (one means newest).
pub(crate) fn extract(markdown: &str, index_from_end: usize) -> Option<String> {
    if index_from_end == 0 {
        return None;
    }
    let found = fenced_blocks(markdown);
    found
        .get(found.len().checked_sub(index_from_end)?)
        .map(|block| block.code.clone())
}

fn clean_picker_text(text: &str) -> String {
    text.chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(
                    *c as u32,
                    0x061c | 0x200e..=0x200f | 0x202a..=0x202e | 0x2066..=0x2069 | 0xfeff
                )
        })
        .collect()
}

fn fenced_blocks(markdown: &str) -> Vec<Block> {
    let normalized = markdown.replace("\r\n", "\n").replace('\r', "\n");
    let mut blocks = Vec::new();
    let mut current: Option<Block> = None;
    for event in Parser::new(&normalized) {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                let language =
                    clean_picker_text(info.split_whitespace().next().unwrap_or_default());
                current = Some(Block {
                    code: String::new(),
                    language,
                });
            }
            Event::Text(text) if let Some(block) = &mut current => block.code.push_str(&text),
            Event::End(TagEnd::CodeBlock) => {
                if let Some(mut block) = current.take() {
                    if block.code.ends_with('\n') {
                        block.code.pop();
                    }
                    blocks.push(block);
                }
            }
            _ => {}
        }
    }
    if let Some(block) = current {
        let mut block = block;
        if block.code.ends_with('\n') {
            block.code.pop();
        }
        blocks.push(block);
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;

    #[test]
    fn extracts_fenced_contents_oldest_first_and_formats_picker_rows() {
        let messages = [
            object! {type:"message", message:{role:"assistant", content:"```rust extra\nlet x = `value`;\n````\n\n~~~js\nrun()\n~~~"}},
        ];
        let blocks = blocks(messages.iter());
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].code, "let x = `value`;");
        assert_eq!(blocks[0].label(2), "#2 · rust (1 line) — let x = `value`;");
        assert_eq!(blocks[1].code, "run()");
        assert_eq!(blocks[1].label(1), "#1 · js (1 line) — run()");
    }

    #[test]
    fn keeps_unclosed_fences_and_ignores_indented_blocks_and_non_assistant_text() {
        let messages = [
            object! {type:"message", message:{role:"user", content:"```no\nignore\n```"}},
            object! {type:"message", message:{role:"assistant", content:"    ```not fenced\n~~~txt note\ntext\n"}},
        ];
        let found = blocks(messages.iter());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code, "text");
        assert_eq!(found[0].label(1), "#1 · txt (1 line) — text");
    }

    #[test]
    fn empty_content_and_out_of_range_selection_are_empty() {
        assert!(blocks(std::iter::empty()).is_empty());
        assert_eq!(extract("no fence", 1), None);
        assert_eq!(extract("```\nx\n```", 0), None);
        assert_eq!(extract("```\nx\n```", 1).as_deref(), Some("x"));
        assert_eq!(extract("```\nx\n```", usize::MAX), None);
    }

    #[test]
    fn picker_label_removes_control_and_direction_override_characters() {
        let messages = [
            object! {type:"message", message:{role:"assistant", content:"```ru\u{202e}st\nhello\u{0007} world\n```"}},
        ];
        let found = blocks(messages.iter());
        assert_eq!(found[0].language, "rust");
        assert_eq!(found[0].label(1), "#1 · rust (1 line) — hello world");
    }
}
