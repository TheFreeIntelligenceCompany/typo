const WIDE_COLUMNS: usize = 80;
const SECTION_TITLES: [&str; 2] = [
    "Terminal media and FreePi commands",
    "Subagents & peer messaging",
];

pub(crate) fn render(text: &str, columns: usize) -> String {
    if columns >= WIDE_COLUMNS {
        return text.to_owned();
    }
    let mut sections = SECTION_TITLES
        .into_iter()
        .filter_map(|title| {
            let marker = format!("{title}\n");
            let start = text.find(&marker)?;
            let end = text[start..]
                .find("\n\n")
                .map_or(text.len(), |offset| start + offset);
            Some((start, end, render_section(&text[start..end], columns)))
        })
        .collect::<Vec<_>>();
    sections.sort_by_key(|(start, _, _)| *start);

    let mut rendered = text.to_owned();
    for (start, end, section) in sections.into_iter().rev() {
        rendered.replace_range(start..end, &section);
    }
    rendered
}

fn render_section(section: &str, columns: usize) -> String {
    let mut lines = section.lines();
    let mut output = lines.next().unwrap_or_default().to_owned();
    let mut commands: Vec<(String, String)> = Vec::new();
    for line in lines {
        if let Some((command, description)) = split_command(line) {
            commands.push((command.to_owned(), description.to_owned()));
        } else if let Some((_, description)) = commands.last_mut()
            && !line.trim().is_empty()
        {
            if !description.is_empty() {
                description.push(' ');
            }
            description.push_str(line.trim());
        }
    }
    for (command, description) in commands {
        for line in crate::session_picker::wrap_with_hang(&command, "  ", "    ", columns) {
            output.push('\n');
            output.push_str(&line);
        }
        if !description.is_empty() {
            for line in crate::session_picker::wrap_with_hang(&description, "    ", "    ", columns)
            {
                output.push('\n');
                output.push_str(&line);
            }
        }
    }
    output
}

fn split_command(line: &str) -> Option<(&str, &str)> {
    let command_line = line.strip_prefix("  ")?;
    let command_line = command_line.trim_start_matches(' ');
    if !command_line.starts_with('/') && !command_line.starts_with("--") {
        return None;
    }
    let split = command_line.find("  ")?;
    Some((
        command_line[..split].trim_end(),
        command_line[split..].trim(),
    ))
}

#[cfg(test)]
mod tests {
    use super::render;

    fn media_commands() -> &'static str {
        let help = include_str!("help.txt");
        let start = help.find("Terminal media and FreePi commands\n").unwrap();
        let end = help[start..].find("\n\n").unwrap() + start;
        &help[start..end]
    }

    fn subagent_commands() -> &'static str {
        let help = include_str!("help.txt");
        let start = help.find("Subagents & peer messaging\n").unwrap();
        let end = help[start..].find("\n\n").unwrap() + start;
        &help[start..end]
    }

    #[test]
    fn narrow_help_stacks_commands_and_wraps_their_descriptions() {
        let rendered = render(media_commands(), 44);
        assert!(
            rendered.contains("  /login guest\n    Start a FreePi guest trial"),
            "slash commands should sit above their descriptions: {rendered}"
        );
        assert!(
            rendered.contains("  /tools [compact|full|hidden]\n    Set FreePi tool output detail"),
            "the /tools row should use the same command/description layout: {rendered}"
        );
        assert!(
            rendered.contains("  /skill:<id> [task]\n    "),
            "the skill command should align with the stacked help layout: {rendered}"
        );

        let normalized = rendered.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(
            normalized,
            media_commands()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        );
        assert!(
            normalized.contains("Drag a model or rotate with --left, --right, --up, --down. Use --open for the original file."),
            "the /preview continuation should be retained: {rendered}"
        );
        assert!(
            normalized
                .contains("/skill:<id> [task] Use a local skill or FreePi guide for your task"),
            "the skill description should survive wrapping: {rendered}"
        );
        assert!(
            rendered
                .lines()
                .all(|line| crate::width::visible_width(line) <= 44),
            "a rendered help line exceeded 44 terminal columns: {rendered}"
        );
    }

    #[test]
    fn wide_help_keeps_the_existing_alignment() {
        let source = media_commands();
        assert_eq!(render(source, 120), source);
        let source = subagent_commands();
        assert_eq!(render(source, 80), source);
        assert_eq!(render(source, 120), source);
    }

    #[test]
    fn narrow_subagent_help_stacks_flags_and_wraps_without_losing_text() {
        let source = subagent_commands();
        let rendered = render(source, 44);
        for expected in [
            "  --subagents\n    Let Typo delegate work to other agents.",
            "  --no-subagents\n    Disable task delegation",
            "  --max-subagent-depth N\n    Max recursion depth",
            "  --agent NAME\n    Start with an active agent mode",
            "  --tutorial\n    Start the interactive Typo Tutorial\n    Coach",
        ] {
            assert!(
                rendered.contains(expected),
                "narrow subagent help did not stack the expected row {expected:?}: {rendered}"
            );
        }

        let normalized = rendered.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(
            normalized,
            source.split_whitespace().collect::<Vec<_>>().join(" ")
        );
        assert!(
            rendered
                .lines()
                .all(|line| crate::width::visible_width(line) <= 44),
            "a rendered subagent help line exceeded 44 terminal columns: {rendered}"
        );
    }

    #[test]
    fn text_without_a_target_section_is_left_byte_identical() {
        let source = "Usage\n      --subagents             Enable subagents\n\nOther options\n";
        assert_eq!(render(source, 44), source);
    }

    #[test]
    fn narrow_renderer_handles_a_missing_peer_section_and_preserves_neighbors() {
        let source = "Before section\n\nSubagents & peer messaging\n      --tutorial             Start the tutorial\n                              Continuation text stays here.\n\nAfter section\n";
        let rendered = render(source, 44);
        assert!(rendered.starts_with("Before section\n\n"));
        assert!(rendered.ends_with("\n\nAfter section\n"));
        assert!(
            rendered.contains("  --tutorial\n    Start the tutorial Continuation text\n    stays here.")
        );
    }
}
