use super::result;
use crate::{Error, provider::Cancellation};
use json::{JsonValue as Value, object};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ResourceTool {
    List,
    Templates,
    Read,
}

impl ResourceTool {
    pub const ALL: [Self; 3] = [Self::List, Self::Templates, Self::Read];

    pub fn name(self) -> &'static str {
        match self {
            Self::List => "list_mcp_resources",
            Self::Templates => "list_mcp_resource_templates",
            Self::Read => "read_mcp_resource",
        }
    }
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Templates => "resourceTemplates",
            _ => "resources",
        }
    }
    pub(super) fn method(self) -> &'static str {
        match self {
            Self::List => "resources/list",
            Self::Templates => "resources/templates/list",
            Self::Read => "resources/read",
        }
    }
    pub fn output_schema(self) -> Value {
        let string = object! { "type": "string" };
        let mut item = object! {server: string.clone(), name:string.clone(), title:string.clone(), description:string.clone(), mimeType:string.clone()};
        if self == Self::Read {
            let text = object! {"type":"object",properties:{uri:string.clone(),mimeType:string.clone(),text:string.clone()},required:["uri","text"]};
            let blob = object! {"type":"object",properties:{uri:string.clone(),mimeType:string.clone(),blob:{"type":"string",description:"base64"}},required:["uri","blob"]};
            return object! {"type":"object",properties:{server:string.clone(),uri:string.clone(),contents:{"type":"array",items:{anyOf:[text,blob]}}},required:["server","uri","contents"]};
        }
        let id = if self == Self::List {
            item["uri"] = string.clone();
            item["size"] = object! {"type":"number"};
            "uri"
        } else {
            item["uriTemplate"] = object! {"type":"string",description:"RFC 6570 URI template"};
            "uriTemplate"
        };
        let errors = object! {"type":"array",description:"Servers that could not be listed",items:{"type":"object",properties:{server:string.clone(),error:string.clone()},required:["server","error"]}};
        let mut properties = object! {server:string.clone(),nextCursor:string,errors:errors};
        properties[self.key()] = object! {"type":"array",items:{"type":"object",properties:item,required:["server",id,"name"]}};
        object! {"type":"object",properties:properties,required:[self.key()]}
    }
    pub fn definition(self) -> Value {
        let desc = match self {
            Self::List => {
                "Lists resources provided by MCP servers. Resources allow servers to share data that provides context to language models, such as files, database schemas, or application-specific information. Prefer resources over web search when possible."
            }
            Self::Templates => {
                "Lists resource templates provided by MCP servers. Parameterized resource templates allow servers to share data that takes parameters and provides context to language models, such as files, database schemas, or application-specific information. Prefer resource templates over web search when possible."
            }
            Self::Read => {
                "Read a specific resource from an MCP server given the server name and resource URI."
            }
        };
        let string = |description: &str| object! {"type":"string",description:description};
        let schema = if self == Self::Read {
            object! {"type":"object",properties:{server:string("MCP server name exactly as configured. Must match the 'server' field returned by list_mcp_resources."),uri:string("Resource URI to read. Must be one of the URIs returned by list_mcp_resources.")},required:["server","uri"],additionalProperties:false}
        } else {
            object! {"type":"object",properties:{server:string("MCP server name. Omit to list every server with resources."),cursor:string("Opaque cursor from a previous call with the same server; omit for the first page.")},additionalProperties:false}
        };
        object! {"type":"function",function:{name:self.name(),description:desc,parameters:schema}}
    }

    fn read(self, name: &str, uri: &str, response: Value) -> Result<Value, Error> {
        let mut blocks = Vec::new();
        let mut contents = Vec::new();
        for mut item in response["contents"].members().cloned() {
            item.remove("_meta");
            if response["contents"].len() > 1 {
                blocks.push(
                    object! {"type":"text",text:format!("{}:",item["uri"].as_str().unwrap_or(""))},
                );
            }
            blocks.push(object! {"type":"resource",resource:item.clone()});
            contents.push(item);
        }
        if blocks.is_empty() {
            blocks.push(object! {"type":"text",text:format!("Resource {uri} is empty.")});
        }
        self.output(
            name,
            blocks,
            object! {server:name,uri:uri,contents:contents},
        )
    }

    fn output(self, server: &str, blocks: Vec<Value>, payload: Value) -> Result<Value, Error> {
        let mut result = result::convert(server, self.name(), object! {content:blocks}, false)?;
        result["structuredContent"] = payload;
        Ok(result)
    }
}

pub(super) struct ResourceCall {
    pub tool: ResourceTool,
    pub cancel: Option<Cancellation>,
    server: Option<String>,
    uri: Option<String>,
    remaining: usize,
    results: BTreeMap<String, Result<Vec<Value>, String>>,
}

impl ResourceCall {
    pub fn prepare(
        tool: ResourceTool,
        args: &Value,
        mut servers: Vec<String>,
        cancel: Option<Cancellation>,
    ) -> Result<(Self, Vec<String>, Value), Error> {
        let argument = |key: &str| args[key].as_str().map(str::trim).filter(|s| !s.is_empty());
        let server = argument("server");
        let cursor = argument("cursor");
        let uri = argument("uri");
        let mut params = Value::new_object();
        if tool == ResourceTool::Read {
            if server.is_none() {
                return Err("server must be provided".into());
            }
            params["uri"] = uri.ok_or("uri must be provided")?.into();
        } else if let Some(cursor) = cursor {
            if server.is_none() {
                return Err("cursor can only be used when a server is specified".into());
            }
            params["cursor"] = cursor.into();
        }
        if let Some(name) = server {
            if !servers.iter().any(|server| server == name) {
                let suffix = if servers.is_empty() {
                    String::new()
                } else {
                    format!(". Servers with resources: {}", servers.join(", "))
                };
                return Err(format!("MCP server \"{name}\" has no resources{suffix}").into());
            }
            servers.retain(|server| server == name);
        } else {
            servers.sort();
        }
        let call = Self {
            tool,
            cancel,
            server: server.map(str::to_owned),
            uri: uri
                .filter(|_| tool == ResourceTool::Read)
                .map(str::to_owned),
            remaining: servers.len(),
            results: BTreeMap::new(),
        };
        Ok((call, servers, params))
    }

    pub fn aggregate(&self) -> bool {
        self.server.is_none()
    }

    pub fn finish_page(&self, response: Result<Value, String>) -> Result<Value, Error> {
        let response = response?;
        let server = self.server.as_deref().expect("single resource server");
        if let Some(uri) = &self.uri {
            return self.tool.read(server, uri, response);
        }
        let key = self.tool.key();
        let mut payload = object! {server:server};
        payload[key] = listed(server, response[key].members().cloned()).into();
        if let Some(cursor) = response["nextCursor"].as_str() {
            payload["nextCursor"] = cursor.into();
        }
        self.listing(payload)
    }

    pub fn record(&mut self, server: String, result: Result<Vec<Value>, String>) -> bool {
        self.results.insert(server, result);
        self.remaining -= 1;
        self.remaining == 0
    }

    pub fn finish_listing(mut self) -> Result<Value, Error> {
        let mut items = Vec::new();
        let mut errors = Vec::new();
        for (server, result) in std::mem::take(&mut self.results) {
            match result {
                Ok(values) => items.extend(listed(&server, values.into_iter())),
                Err(error) => errors.push(object! {server:server,error:error}),
            }
        }
        let mut payload = Value::new_object();
        payload[self.tool.key()] = items.into();
        if !errors.is_empty() {
            payload["errors"] = errors.into();
        }
        self.listing(payload)
    }

    fn listing(&self, payload: Value) -> Result<Value, Error> {
        let blocks = vec![object! {"type":"text",text:payload.dump()}];
        self.tool
            .output(self.server.as_deref().unwrap_or(""), blocks, payload)
    }
}

pub(super) fn visible(item: &Value) -> bool {
    let uri = item["uri"]
        .as_str()
        .or(item["uriTemplate"].as_str())
        .unwrap_or("");
    let app = item["mimeType"]
        .as_str()
        .unwrap_or("")
        .split(';')
        .skip(1)
        .filter_map(|p| p.split_once('='))
        .any(|(k, v)| {
            k.trim().eq_ignore_ascii_case("profile")
                && v.trim().trim_matches('"').eq_ignore_ascii_case("mcp-app")
        });
    !uri.starts_with("ui://") && !app
}

fn listed(server: &str, items: impl Iterator<Item = Value>) -> Vec<Value> {
    items
        .filter(visible)
        .map(|mut item| {
            item.remove("_meta");
            item.remove("icons");
            let mut row = object! {server:server};
            for (k, v) in item.entries() {
                row[k] = v.clone();
            }
            row
        })
        .collect()
}
