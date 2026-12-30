"""The model catalog, models.json and auth.json against the Rust executable."""
import json
import os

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


def picked(case, *flags, env=None):
    """The model both start with: build/session_driver against the Rust RPC state."""
    from support import ASM
    env = {**BASE, "OPENAI_API_KEY": "x", "ANTHROPIC_API_KEY": "x", "GROQ_API_KEY": "x", **(env or {})}
    ours = case.run(f"{ASM}/build/session_driver", "--no-session", *flags, input="model\n", env=env)
    theirs = case.rust("--mode", "rpc", "--no-session", *flags, input='{"type":"get_state","id":"1"}\n', env=env)
    states = [json.loads(line) for line in theirs.out.decode().splitlines() if '"get_state"' in line]
    if not states:
        raise AssertionError(f"no state from Rust: {theirs}")
    model = states[0]["data"]["model"]
    same(ours.out.decode().split(" ")[0].strip(), f"{model['provider']}/{model['id']}", f"{flags}: {ours}")
    same(ours.err, theirs.err, f"warnings of {flags}")
    return f"{model['provider']}/{model['id']}"


def test_settings_default_model(case):
    picked(case)
    agent(case, "settings.json", {"defaultProvider": "groq", "defaultModel": "openai/gpt-oss-20b"})
    same(picked(case), "groq/openai/gpt-oss-20b")
    agent(case, "settings.json", {"enabledModels": ["anthropic/*sonnet*", "openai/gpt-5.4"]})
    picked(case)
    agent(case, "settings.json", {"defaultProvider": "openai", "defaultModel": "gpt-5.4",
                                  "enabledModels": ["anthropic/*sonnet*", "openai/gpt-5.4"]})
    same(picked(case), "openai/gpt-5.4")


def test_project_settings_need_trust(case):
    case.write(".pi/settings.json", json.dumps({"defaultProvider": "groq", "defaultModel": "openai/gpt-oss-20b"}))
    same(picked(case, "--approve"), "groq/openai/gpt-oss-20b")
    assert picked(case, "--no-approve") != "groq/openai/gpt-oss-20b"
    agent(case, "trust.json", {case.work: True})
    same(picked(case), "groq/openai/gpt-oss-20b")
    agent(case, "trust.json", {case.work: False})
    picked(case)
    agent(case, "trust.json", {})
    agent(case, "settings.json", {"defaultProjectTrust": "always"})
    same(picked(case), "groq/openai/gpt-oss-20b")


def test_broken_settings(case):
    agent(case, "settings.json", "{ nope")
    both(case, "--list-models", "gpt-5.5", env={"OPENAI_API_KEY": "x"})


def test_no_model_and_broken_models_json(case):
    """Without a usable model, and with a models.json that cannot be read, in every mode."""
    os.makedirs(f"{case.home}/.typo/agent")
    for text in (None, "{}", "{bad", '{"providers":{}}'):
        if text is not None:
            with open(f"{case.home}/.typo/agent/models.json", "w") as file:
                file.write(text)
        for arguments, typed in ((["-p", "hi"], b""), (["--mode", "json", "hi"], b""),
                                 (["--mode", "rpc", "--no-session"], b'{"type":"prompt","message":"x"}\n')):
            ours, theirs = case.typo(*arguments, input=typed), case.rust(*arguments, input=typed)
            same((ours.code, ours.err), (theirs.code, theirs.err), f"{text} {arguments}")
            if "json" not in arguments:
                same(ours.out, theirs.out, f"{text} {arguments}")


def test_catalog_index(case):
    """build/catalog.inc: each provider of the catalog once, at its first line."""
    import re
    from support import ASM
    expected, at = [], 0
    with open(f"{ASM}/../data/chat-models.jsonl", "rb") as file:
        for line in file:
            name = json.loads(line)["provider"]
            if not expected or expected[-1][0] != name:
                expected.append((name, at))
            at += len(line)
    same(len({name for name, _ in expected}), len(expected), "the models of a provider stand together")
    with open(f"{ASM}/build/catalog.inc") as file:
        found = [(name, int(at)) for name, at in re.findall(r'PROVIDER "([^"]+)", (\d+)', file.read())]
    same(found, expected, "index")
