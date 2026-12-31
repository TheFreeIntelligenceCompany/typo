"""Sign-in: `typo auth`, `typo logout`, token refresh, /login, /logout and /provider.

auth.json and models.json here are input files of the program. Refreshing calls the real
sign-in servers: where they cannot be reached, both executables say so in the same words.
"""
import base64
import json
import os
import stat
import time

from support import same

PAST, FUTURE = 1000, 4102444800000


def jwt(claims):
    part = base64.urlsafe_b64encode(json.dumps(claims).encode()).decode().rstrip("=")
    return f"e30.{part}.sig"


def oauth(access="tok-access", expires=FUTURE, **more):
    return {"type": "oauth", "access": access, "refresh": "tok-refresh", "expires": expires, **more}


AUTH = {
    "openai": {"type": "api_key", "key": "sk-stored"},
    "anthropic": {"type": "api_key", "key": "$UNSET_HERE"},
    "xai": oauth(),
    "openrouter": oauth("or-key", 9007199254740991, refresh=""),
    "groq": {"type": "api_key", "key": "!echo from-command"},
    "mistral": {"type": "api_key", "key": "MISTRAL_API_KEY"},
    "cerebras": {"type": "api_key", "key": "$WHERE", "env": {"WHERE": "from-record"}},
    "meta": oauth(expires="soon"),
    "kimi-coding": {"type": "oauth", "access": "no-expiry"},
    "moonshotai": {"type": "api_key", "key": 5},
}


def both(case, arguments, auth=AUTH, models=None, env=None):
    """Run both executables on their own copy of the files and compare everything."""
    results = []
    for run in (case.rust, case.typo):
        home = f"{case.root}/{run.__name__}-{len(os.listdir(case.root))}"
        os.makedirs(f"{home}/.typo/agent")
        for name, value in (("auth.json", auth), ("models.json", models)):
            if value is not None:
                with open(f"{home}/.typo/agent/{name}", "w") as file:
                    file.write(value if isinstance(value, str) else json.dumps(value))
        results.append((run(*arguments, env={"HOME": home, **(env or {})}), home))
    (expected, _), (actual, home) = results
    for part in ("err", "out", "code"):
        same(getattr(actual, part), getattr(expected, part), f"{part} of {arguments} {env or ''}")
    return actual, home


def test_auth_arguments(case):
    for arguments in (
        [], ["help"], ["--help"], ["check", "-h"], ["nothing"], ["check"], ["print-api-key"],
        ["print-bearer-token"], ["check", "--provider", " "], ["check", "--nope"], ["print-api-key", "--nope"],
        ["print-bearer-token", "--nope=1"], ["print-api-key", "--json"], ["print-bearer-token", "--credentials"],
        ["print-api-key", "--no-refresh"], ["check", "--min-expiry", "1m"], ["print-bearer-token", "--min-expiry"],
        ["print-bearer-token", "--min-expiry", "soon"], ["print-bearer-token", "--min-expiry", "1d"],
        ["check", "--provider", "openai", "extra"], ["check", "--provider", "openai", "--api-key", "x"],
        ["check", "--provider", "openai", "@file"], ["print-api-key", "--provider"],
    ):
        both(case, ["auth", *arguments])


def test_auth_check(case):
    providers = [*AUTH, "nosuch", "google", "github-copilot", "openai-codex", "radius"]
    for provider in providers:
        for extra in ([], ["--json"], ["--json", "--no-refresh"], ["--credentials", "--json"], ["--credentials", "--no-refresh"]):
            both(case, ["auth", "check", "--provider", provider, *extra])
    for extra in ([], ["--json"], ["--credentials"]):
        both(case, ["auth", "check", "--provider", "google", *extra], env={"GEMINI_API_KEY": "from-env"})
        both(case, ["auth", "check", "--provider", "openai", *extra], auth={}, env={"OPENAI_API_KEY": "from-env"})


def test_auth_check_models_and_damage(case):
    own = {"providers": {"mine": {"baseUrl": "http://127.0.0.1:9/v1", "api": "openai-completions",
                                  "apiKey": "literal", "models": [{"id": "m1"}]}}}
    for arguments in (
        ["--provider", "mine"], ["--model", "mine/m1"], ["--provider", "mine", "--model", "m1"],
        ["--model", "gpt-5.1"], ["--model", "openai/gpt-5.1"], ["--model", "no-such-model-anywhere"],
        ["--provider", "nosuch", "--model", "m1"],
    ):
        for extra in ([], ["--json"], ["--credentials", "--json"]):
            both(case, ["auth", "check", *arguments, *extra], models=own)
    for damaged in ("{", "[]", "", '{"openai":{"type":"api_key","key":1}}', '{"xai":{"type":"oauth"}}'):
        for extra in (["--json"], ["--json", "--no-refresh"]):
            both(case, ["auth", "check", "--provider", "openai", *extra], auth=damaged)
    both(case, ["auth", "check", "--provider", "openai", "--json"], models="{")


def test_auth_print(case):
    for provider in [*AUTH, "nosuch", "google", "openai-codex"]:
        for command in ("print-api-key", "print-bearer-token"):
            both(case, ["auth", command, "--provider", provider])
    both(case, ["auth", "print-api-key", "--model", "openai/gpt-5.1"])
    both(case, ["auth", "print-api-key", "--model", "gpt-5.1"])
    both(case, ["auth", "print-api-key", "--model", "no-such-model-anywhere"])
    both(case, ["auth", "print-bearer-token", "--model", "gpt-5.1"])
    two = {"openai": {"type": "api_key", "key": "a"}, "openrouter": {"type": "api_key", "key": "b"}}
    both(case, ["auth", "print-api-key", "--model", "openai/gpt-5.1"], auth=two)
    both(case, ["auth", "print-api-key", "--provider", "openai"], auth={"openai": None})
    both(case, ["auth", "print-api-key", "--provider", "openai"], auth="{")
    for expiry in ("0s", "30m", "1H", "500ms", "99999999999999999999h"):
        both(case, ["auth", "print-bearer-token", "--provider", "openrouter", "--min-expiry", expiry])


RECORDS = {
    "xai": oauth(expires=PAST),
    "kimi-coding": oauth(expires=PAST),
    "meta": oauth(expires=PAST),
    "openai": oauth(expires=PAST, clientId="client-1"),
    "openai-codex": oauth(expires=PAST, accountId="acct"),
}


def test_refresh_failures(case):
    """An expired sign-in is refreshed at its server; a refusal or an unreachable server is told,
    and the stored sign-in is left alone."""
    for provider, record in RECORDS.items():
        # kimi retries for seven seconds, which one comparison covers
        result, home = both(case, ["auth", "print-bearer-token", "--provider", provider], auth={provider: record})
        same(result.code, 1, provider)
        same(json.load(open(f"{home}/.typo/agent/auth.json")), {provider: record}, "unchanged")
        result, _ = both(case, ["auth", "check", "--provider", provider, "--json"], auth={provider: record})
        same(result.code, 2, provider)
    for provider, record in (("github-copilot", {"type": "oauth", "access": "a", "expires": PAST}),
                             ("openai", {"type": "oauth", "access": "a", "expires": PAST}),
                             ("xai", {"type": "oauth", "access": "a", "expires": PAST})):
        both(case, ["auth", "print-bearer-token", "--provider", provider], auth={provider: record})


def test_no_refresh_needed_and_no_refresh_asked(case):
    """--no-refresh prints what is stored and never calls a server."""
    for provider, record in RECORDS.items():
        started = time.monotonic()
        both(case, ["auth", "check", "--provider", provider, "--no-refresh", "--credentials", "--json"], auth={provider: record})
        assert time.monotonic() - started < 20


def test_request_refreshes_an_expired_sign_in(case):
    """A turn renews the sign-in before the request, so its failure is the turn's error."""
    both(case, ["-p", "--offline", "--no-session", "--provider", "xai", "--model", "grok-4", "hi"],
         auth={"xai": oauth(expires=PAST)})


def test_logout(case):
    for stored in (None, {"token": jwt({"sub": "u1"}), "issuer": "http://127.0.0.1:9"},
                   {"token": jwt({"guest": True})}):
        homes = []
        for run in (case.rust, case.typo):
            home = f"{case.root}/{run.__name__}{len(os.listdir(case.root))}"
            agent = f"{home}/.typo/agent"
            os.makedirs(agent)
            open(f"{agent}/auth.json", "w").write(json.dumps({"free-pi": {"type": "api_key", "key": "k"}, "xai": oauth()}))
            open(f"{agent}/attribution.json", "w").write("{}")
            if stored:
                open(f"{agent}/credentials.json", "w").write(json.dumps(stored))
            result = run("logout", env={"HOME": home, "FREEPI_BASE_URL": "http://127.0.0.1:9/"})
            kept = json.load(open(f"{agent}/auth.json"))
            homes.append((result.code, result.out, result.err, sorted(os.listdir(agent)), kept,
                          stat.S_IMODE(os.stat(f"{agent}/auth.json").st_mode)))
        same(homes[1], homes[0], str(stored))
