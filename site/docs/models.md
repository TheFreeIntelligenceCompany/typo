# Models

Set the key for your provider:

| Provider | Variable |
|---|---|
| OpenRouter | `OPENROUTER_API_KEY` |
| OpenAI | `OPENAI_API_KEY` |
| Anthropic | `ANTHROPIC_API_KEY` |
| Google Gemini | `GEMINI_API_KEY` |
| Mistral | `MISTRAL_API_KEY` |

Then pick a model:

```sh
typo --model anthropic/claude-opus-4-8
```

Inside Typo, `/provider` walks you through setup, `/login` signs in with a subscription and `/model` switches. `typo --list-models` shows what you can use.

## Local or custom server

For Ollama, vLLM, LM Studio and similar, add `~/.typo/agent/models.json`:

```json
{
  "providers": {
    "local": {
      "baseUrl": "http://127.0.0.1:8000/v1",
      "api": "openai-completions",
      "apiKey": "$LOCAL_LLM_KEY",
      "models": [{ "id": "qwen3-coder" }]
    }
  }
}
```

```sh
typo --model local/qwen3-coder
```

## Settings

Save your defaults in `~/.typo/agent/settings.json`:

```json
{
  "defaultProvider": "openrouter",
  "defaultModel": "openai/gpt-4o-mini"
}
```

Every option is in the [configuration reference](https://github.com/TheFreeIntelligenceCompany/typo/blob/main/docs/CONFIGURATION.md).
