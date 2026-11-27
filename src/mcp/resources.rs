use super::{client::Client, result};
use crate::{Error, provider::Cancellation};
use json::{JsonValue as Value, object};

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
    fn key(self) -> &'static str {
        match self {
            Self::Templates => "resourceTemplates",
            _ => "resources",
        }
    }
    fn method(self) -> &'static str {
        match self {
            Self::List => "resources/list",
            Self::Templates => "resources/templates/list",
            Self::Read => "resources/read",
        }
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

    pub fn execute(
        self,
        mut servers: Vec<(&str, &mut Client)>,
        args: &Value,
        cancel: &Cancellation,
    ) -> Result<Value, Error> {
        let argument = |key: &str| args[key].as_str().map(str::trim).filter(|s| !s.is_empty());
        let server = argument("server");
        let cursor = argument("cursor");
        let uri = argument("uri");
        if self == Self::Read {
            if server.is_none() {
                return Err("server must be provided".into());
            }
            if uri.is_none() {
                return Err("uri must be provided".into());
            }
        }
        let key = self.key();
        let mut payload = Value::new_object();
        if let Some(name) = server {
            let available = servers
                .iter()
                .map(|(n, _)| *n)
                .collect::<Vec<_>>()
                .join(", ");
            let (_, client) = servers
                .iter_mut()
                .find(|(n, _)| *n == name)
                .ok_or_else(|| {
                    let suffix = if available.is_empty() {
                        String::new()
                    } else {
                        format!(". Servers with resources: {available}")
                    };
                    format!("MCP server \"{name}\" has no resources{suffix}")
                })?;
            payload["server"] = name.into();
            if self == Self::Read {
                return self.read(name, client, uri.expect("validated URI"), cancel);
            }
            let mut params = Value::new_object();
            if let Some(c) = cursor {
                params["cursor"] = c.into();
            }
            let page = client.request_with_cancel(self.method(), params, Some(cancel))?;
            payload[key] = listed(name, page[key].members().cloned()).into();
            if let Some(c) = page["nextCursor"].as_str() {
                payload["nextCursor"] = c.into();
            }
        } else {
            if cursor.is_some() {
                return Err("cursor can only be used when a server is specified".into());
            }
            servers.sort_by(|a, b| a.0.cmp(b.0));
            let mut items = Vec::new();
            let mut errors = Vec::new();
            std::thread::scope(|scope| {
                let jobs = servers
                    .into_iter()
                    .map(|(name, client)| {
                        (
                            name,
                            scope.spawn(move || {
                                client
                                    .pages_with_cancel(self.method(), key, Some(cancel))
                                    .map(|rows| listed(name, rows.into_iter()))
                                    .map_err(|e| e.to_string())
                            }),
                        )
                    })
                    .collect::<Vec<_>>();
                for (name, job) in jobs {
                    match job.join().expect("resource listing worker") {
                        Ok(mut rows) => items.append(&mut rows),
                        Err(e) => errors.push(object! {server:name,error:e}),
                    }
                }
            });
            payload[key] = items.into();
            if !errors.is_empty() {
                payload["errors"] = errors.into();
            }
        }
        let blocks = vec![object! {"type":"text",text:payload.dump()}];
        self.output(server.unwrap_or(""), blocks, payload)
    }

    fn read(
        self,
        name: &str,
        client: &mut Client,
        uri: &str,
        cancel: &Cancellation,
    ) -> Result<Value, Error> {
        let response =
            client.request_with_cancel(self.method(), object! {uri:uri}, Some(cancel))?;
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
