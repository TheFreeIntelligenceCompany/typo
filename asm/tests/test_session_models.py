"""The model catalog, models.json and auth.json against the Rust executable."""
import json

from support import TYPO, RUST, same

# Claude Code's models appear only where `claude` is installed; the reference build lists them
# then, this build does not, so the tests run without it.
BASE = {"PATH": "/usr/bin:/bin"}


def both(case, *argv, env=None, input=b""):
    env = {**BASE, **(env or {})}
    a = case.typo(*argv, env=env, input=input)
    b = case.rust(*argv, env=env, input=input)
    same(a.out, b.out, f"stdout of {argv}")
    same(a.err, b.err, f"stderr of {argv}")
    same(a.code, b.code, f"exit code of {argv}")
    return a


def agent(case, name, content):
    case.write(f"../home/.typo/agent/{name}", content if isinstance(content, str) else json.dumps(content))


KEYS = {
    "ANTHROPIC_API_KEY": "x", "OPENAI_API_KEY": "x", "GEMINI_API_KEY": "x", "GROQ_API_KEY": "x",
    "XAI_API_KEY": "x", "MISTRAL_API_KEY": "x", "OPENROUTER_API_KEY": "x", "HF_TOKEN": "x",
    "DEEPSEEK_API_KEY": "x", "CEREBRAS_API_KEY": "x", "ZAI_API_KEY": "x", "AI_GATEWAY_API_KEY": "x",
    "COPILOT_GITHUB_TOKEN": "x", "MINIMAX_API_KEY": "x", "MOONSHOT_API_KEY": "x",
    "FIREWORKS_API_KEY": "x", "TOGETHER_API_KEY": "x", "NVIDIA_API_KEY": "x", "KIMI_API_KEY": "x",
}


def test_list_nothing(case):
    both(case, "--list-models")


def test_list_every_key(case):
    both(case, "--list-models", env=KEYS)


def test_list_queries(case):
    for query in ["opus", "gpt 5", "anthropic/claude", "openai", "son46", "nomatch-zzz", "  ",
                  "K2.6", "gpt-oss", "openrouter/free", "gemini flash"]:
        both(case, "--list-models", query, env=KEYS)


def test_list_cloud(case):
    both(case, "--list-models", env={"AWS_ACCESS_KEY_ID": "a", "AWS_SECRET_ACCESS_KEY": "b"})
    both(case, "--list-models", env={"CLOUDFLARE_API_KEY": "k"})
    both(case, "--list-models", "kimi", env={"CLOUDFLARE_API_KEY": "k", "CLOUDFLARE_ACCOUNT_ID": "a"})
    both(case, "--list-models", "kimi", env={
        "CLOUDFLARE_API_KEY": "k", "CLOUDFLARE_ACCOUNT_ID": "a", "CLOUDFLARE_GATEWAY_ID": "g"})


def test_list_auth_file(case):
    agent(case, "auth.json", {
        "openai": {"type": "api_key", "key": "sk-test"},
        "groq": {"type": "api_key", "key": "$MY_GROQ", "env": {"MY_GROQ": "g"}},
        "mistral": {"type": "api_key", "key": "$UNSET_ONE"},
        "xai": {"type": "api_key", "key": "   "},
        "deepseek": {"type": "other"},
        "anthropic": {"type": "oauth", "access": "sk-ant-oat01-old", "refresh": "r", "expires": 1},
    })
    both(case, "--list-models")


def test_list_custom_provider(case):
    agent(case, "models.json", """{
      // a comment
      "providers": {
        "mine": {"baseUrl": "http://127.0.0.1:1/v1", "apiKey": "k", "api": "openai-completions",
                 "models": [{"id": "b-model", "contextWindow": 2000000, "maxTokens": 1250},
                            {"id": "A-model", "reasoning": true, "input": ["text", "image"],
                             "contextWindow": 1.5e6, "maxTokens": 750},
                            {"id": "a_model"}, {"id": "a.model", "contextWindow": 999},
                            {"id": "a-model", "name": "last wins"}, {"id": "a-model"},]},
        "openai": {"modelOverrides": {"gpt-5.5": {"contextWindow": 3000, "reasoning": false}}},
        "anthropic": {"apiKey": "sk-x", "models": [{"id": "claude-mine"}]},
        "bad-api": {"baseUrl": "http://x", "apiKey": "k", "api": "nope", "models": [{"id": "m"}]},
        "unset": {"baseUrl": "http://x", "apiKey": "$NOT_SET_A${NOT_SET_B}", "api": "openai-completions",
                  "models": [{"id": "m"}]},
      },
    }""")
    both(case, "--list-models", env={"OPENAI_API_KEY": "x"})
    both(case, "--list-models", "mine", env={"OPENAI_API_KEY": "x"})


def test_models_json_errors(case):
    for content in [
        "{", "[1]", '{"providers": 3}', '{"providers": {"p": {"models": [{}]}}}',
        '{"providers": {"p": {"baseUrl": "", "models": [{"id": "", "maxTokens": "a"}]}}}',
        '{"providers": {"p": {"api": 3, "headers": {"a": 1}}}}',
        '{"providers": {"p": {"models": [{"id": "m", "input": ["audio"], "cost": {"input": 1}}]}}}',
    ]:
        agent(case, "models.json", content)
        both(case, "--list-models", env={"OPENAI_API_KEY": "x"})
