# Scripts and editors

## Scripts

```sh
git diff | typo -p "Review this diff"      # print one answer
typo --mode json "Inspect Cargo.toml"      # stream JSON events
typo --mode rpc                            # control it over stdin and stdout
```

`typo --describe` lists every flag and command for programs to read.

## Editors

`typo acp` works with Agent Client Protocol editors such as Zed and JetBrains. In Zed's settings:

```json
{
  "agent_servers": {
    "Typo": { "type": "custom", "command": "typo", "args": ["acp"] }
  }
}
```

> In version 0.1.0, editor sessions don't ask for approval unless you set `permissionMode` to `ask`.

## MCP

```sh
typo mcp add docs --url https://mcp.example.com/mcp   # use a server
typo mcp serve --read-only                            # be a server
```

## Embed it

To drive Typo over RPC or use it as a Rust library, read the [embedding guide](https://github.com/TheFreeIntelligenceCompany/typo/blob/main/docs/RPC_AND_EMBEDDING.md).
