//! `typo guide [topic]`: Typo's own documentation, built into the program so it always
//! matches the running version. The system prompt points the agent here.
use crate::Error;
use std::process::ExitCode;

const TOPICS: &[(&str, &str)] = &[
    ("index", include_str!("guide/index.md")),
    ("settings", include_str!("guide/settings.md")),
    ("models", include_str!("guide/models.md")),
    ("tools", include_str!("guide/tools.md")),
    ("mcp", include_str!("guide/mcp.md")),
    ("skills", include_str!("guide/skills.md")),
    ("secrets", include_str!("guide/secrets.md")),
    ("subagents", include_str!("guide/subagents.md")),
    ("hooks", include_str!("guide/hooks.md")),
    ("extensions", include_str!("guide/extensions.md")),
    ("extensions-reference", include_str!("../docs/EXTENSIONS.md")),
    ("schedule", include_str!("guide/schedule.md")),
    ("statusline", include_str!("guide/statusline.md")),
    ("permissions", include_str!("guide/permissions.md")),
    ("automation", include_str!("guide/automation.md")),
];

pub(crate) fn topic(name: &str) -> Option<&'static str> {
    let name = if name.is_empty() { "index" } else { name };
    TOPICS.iter().find(|(topic, _)| *topic == name).map(|(_, text)| *text)
}

pub(crate) fn names() -> impl Iterator<Item = &'static str> {
    TOPICS.iter().map(|(name, _)| *name).filter(|name| *name != "index")
}

pub(crate) fn run(args: Vec<String>) -> Result<ExitCode, Error> {
    let name = args.first().map_or("", String::as_str);
    match topic(name) {
        Some(text) => {
            print!("{text}");
            Ok(ExitCode::SUCCESS)
        }
        None => Err(format!(
            "No guide topic `{name}`. Topics: {}",
            names().collect::<Vec<_>>().join(", ")
        )
        .into()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_topic_is_listed_in_the_index_and_nothing_is_empty() {
        let index = super::topic("index").unwrap();
        for name in super::names() {
            assert!(index.contains(&format!("`{name}`")), "{name} missing from the index");
            assert!(super::topic(name).unwrap().lines().count() > 5, "{name} is too short");
        }
        assert!(super::topic("nope").is_none());
    }
}
