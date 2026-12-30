# MCP servers

An MCP server gives Typo extra tools. Add and check them without starting a session.

```sh
# A local server that runs as a command
typo mcp add notes --exposure direct -- npx -y some-notes-mcp

# A remote Streamable HTTP server
typo mcp add docs https://mcp.example.com/mcp

# Sign in through the browser for servers that use OAuth
typo mcp login docs

# Check state, tools and errors (exits 1 if something is broken)
typo mcp list
typo mcp remove notes
```

Server names that differ only by `-` and `_` count as the same name, so the second one is refused. Config is `~/.typo/agent/mcp.json`. Add `-l` to use the project's `.pi/mcp.json` instead (trusted projects only). A config file that cannot be used is named at start as `config error:`.

Options for `add`: `--env KEY=VALUE`, `--cwd DIR`, `--header KEY=VALUE`, `--bearer-token-env-var NAME`, `--description TEXT`, and `--exposure`:
- `direct`: tools are in the model's tool list from the start
- `deferred`: found on demand with `tool_search`
- `codemode`: used from Code Mode scripts (the default; needs Node.js)
- `hidden`: not shown to the model

Tokens: never write a token into `mcp.json`. Store it with `typo secret set NAME` (see `typo guide secrets`) and reference it as `${NAME}`:

```sh
typo secret set DOCS_TOKEN --clipboard
typo mcp add docs --url https://mcp.example.com/mcp --bearer-token-env-var DOCS_TOKEN
```

`${NAME}` is read from the environment first, then from the vault.
In a session, `/panel mcp` shows every server with its state and tools, and signs in, reconnects or turns it on and off. The same as commands: `/mcp login|logout|reconnect|enable|disable <server>`. `/reload` picks up changes to the file.
