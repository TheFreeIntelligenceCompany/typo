const WIDE_COLUMNS: usize = 80;
const SECTION_TITLE: &str = "Terminal media and FreePi commands";

pub(crate) fn render(text: &str, columns: usize) -> String {
    if columns >= WIDE_COLUMNS {
        return text.to_owned();
    }
    let Some(start) = text.find(SECTION_TITLE) else {
        return text.to_owned();
    };
    let end = text[start..]
        .find("\n\n")
        .map_or(text.len(), |offset| start + offset);
    let section = render_section(&text[start..end], columns);
    format!("{}{}{}", &text[..start], section, &text[end..])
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
    if !command_line.starts_with('/') {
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
    }
}
