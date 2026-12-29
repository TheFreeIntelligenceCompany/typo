# Your own provider or model

In a session, `/provider` shows what you connected and what is left on each subscription and balance, and adds any server: paste its address, then its key. Choosing a provider there also offers **Add another key**, so several keys share the work (useful when each has its own request limit). Claude and ChatGPT (Codex) subscriptions offer **Add another account** instead: each account gets its own row and limits, and **Use this account** switches between them. Typo never switches by itself. This page is for writing it by hand, in `~/.typo/agent/models.json` (global; `TYPO_AGENT_DIR` overrides the folder). The file may hold `//` comments and trailing commas. When Typo changes a file that holds comments (`/provider` does), the old file is kept beside it as `models.json.bak`.

A complete example for a server that speaks the OpenAI format:

```json
{
  "providers": {
    "acme": {
      "baseUrl": "https://api.acme.example/v1",
      "api": "openai-completions",
      "apiKey": "$ACME_API_KEY",
      "models": [
        {
          "id": "acme-large",
          "name": "Acme Large",
          "reasoning": true,
          "input": ["text", "image"],
          "contextWindow": 200000,
          "maxTokens": 32000,
          "cost": { "input": 0.5, "output": 1.5, "cacheRead": 0.05, "cacheWrite": 0 }
        }
      ]
    }
  }
}
```

- `acme` is the name you use in Typo. `id` is the model's name as the server knows it.
- `api` is the format the server speaks: `openai-completions` (most servers), `openai-responses`, `anthropic-messages` or `google-generative-ai`.
- `reasoning` says the model can think first, `input` what it accepts. `cost` is in US dollars per million tokens, for the running total.
- If a server refuses messages sent as a list of parts, add `"compat": { "requiresStringContent": true }` to the provider.

## Ways to write `apiKey`

| Written as | Meaning |
|---|---|
| `"$ACME_API_KEY"` or `"${ACME_API_KEY}"` | the environment variable, or the value saved with `typo secret set ACME_API_KEY` |
| `"!command"` | what the command prints, for example a password manager |
| `"none"` | any text, for a local server that needs no key |

Without the `$`, the name itself is sent as the key and the server refuses it. Do not write a real key into the file: save it with `typo secret set ACME_API_KEY` (see `typo guide secrets`).

## Test it

```sh
typo auth check --provider acme
typo --list-models acme
typo -p --provider acme --model acme-large "Say hi"
```

1. `auth check` prints `ready` when a key is configured. It warns when the `$` is missing, but does not contact the server.
2. `--list-models` shows the model, or says what is wrong in `models.json`.
3. The last command sends a real message. `401` means the server refused the key.

To start with this model every time, choose it in `/model` and press Ctrl+S.
