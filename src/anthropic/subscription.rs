//! Anthropic's subscription endpoint uses Claude Code's tool spellings and system identity.
use json::{JsonValue as Value, object};

pub(crate) fn active(provider: &str, key: &str) -> bool {
    provider != "github-copilot" && key.contains("sk-ant-oat")
}
const NAMES: [&str; 17] = [
    "Read",
    "Write",
    "Edit",
    "Bash",
    "Grep",
    "Glob",
    "AskUserQuestion",
    "EnterPlanMode",
    "ExitPlanMode",
    "KillShell",
    "NotebookEdit",
    "Skill",
    "Task",
    "TaskOutput",
    "TodoWrite",
    "WebFetch",
    "WebSearch",
];

fn canonicalize(tool: &mut Value) {
    if let Some(name) = tool["name"]
        .as_str()
        .and_then(|s| NAMES.iter().find(|n| n.eq_ignore_ascii_case(s)))
    {
        tool["name"] = (*name).into()
    }
}
pub(crate) fn current_tools(definitions: &Value, messages: &Value) -> Vec<String> {
    let mut names: Vec<String> = definitions
        .members()
        .filter_map(|d| d["function"]["name"].as_str().map(str::to_owned))
        .collect();
    for update in messages.members().filter(|m| m["_systemUpdate"] == true) {
        for tool in update["toolsRemoved"].members() {
            if let Some(name) = tool["name"].as_str() {
                names.retain(|n| n != name);
            }
        }
        for tool in update["toolsAdded"].members() {
            if let Some(name) = tool["name"].as_str()
                && !names.iter().any(|n| n == name)
            {
                names.push(name.to_owned());
            }
        }
    }
    names
}
pub(super) fn project(body: &mut Value, cache: Option<Value>) {
    let mut identity =
        object! {type:"text",text:"You are Claude Code, Anthropic's official CLI for Claude."};
    if let Some(cache) = cache {
        identity["cache_control"] = cache
    }
    let mut system = vec![identity];
    system.extend(body["system"].members().cloned());
    body["system"] = system.into();
    for definition in body["tools"].members_mut() {
        canonicalize(definition)
    }
    for message in body["messages"].members_mut() {
        for block in message["content"].members_mut() {
            match block["type"].as_str() {
                Some("tool_use") => canonicalize(block),
                Some("tool_addition" | "tool_removal") => canonicalize(&mut block["tool"]),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_only_known_api_names_and_tracks_tool_changes() {
        let mut body = object! { tools:[{name:"bash"},{name:"customSearch"}],messages:[{content:[
            {type:"tool_removal",tool:{type:"tool_reference",name:"grep"}},
            {type:"tool_addition",tool:{type:"tool_reference",name:"webSearch"}},
            {type:"tool_use",name:"write",input:{name:"read"}}
        ]}] };
        project(&mut body, None);
        assert_eq!(body["tools"][0]["name"], "Bash");
        assert_eq!(body["tools"][1]["name"], "customSearch");
        assert_eq!(body["messages"][0]["content"][0]["tool"]["name"], "Grep");
        assert_eq!(
            body["messages"][0]["content"][1]["tool"]["name"],
            "WebSearch"
        );
        assert_eq!(body["messages"][0]["content"][2]["input"]["name"], "read");
        assert!(!body["system"][0].has_key("cache_control"));
        let tools = json::array![
            object! {function:{name:"read"}},
            object! {function:{name:"grep"}}
        ];
        let changes = json::array![
            object! {_systemUpdate:true,toolsRemoved:[{name:"grep"}],toolsAdded:[{name:"webSearch"}]}
        ];
        assert_eq!(current_tools(&tools, &changes), ["read", "webSearch"]);
    }
}
