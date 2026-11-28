#!/usr/bin/env python3
"""Execute the pinned Pi 1.0.0 model-registry cases through the public extension SDK.

Each case gets a fresh temporary agent directory and profile, then loads one
small extension through the official Pi executable and the Rust port.  The
extension uses only ``ctx.modelRegistry`` and public ``@earendil-works/pi-ai``
helpers. Request-routing cases use a local HTTP server.

The case table below records, for every expectation, the exact assertion text
from ``packages/coding-agent/test/model-registry.test.ts`` at the pinned
revision.  ``--audit`` checks that each recorded assertion still occurs in the
corresponding upstream test body.  Request-routing cases use a loopback HTTP
server so the observed URL, headers and body come from the provider request
itself, not from configuration or a JavaScript-only fetch hook.

Usage:
    python3 tests/reference/model-registry-public-suite.py \
        --pi /tmp/pi-v100-darwin-reference/pi/pi \
        --rust target/debug/pi-port \
        --upstream /tmp/pi-v100-tag-current \
        --report-json tests/reference/upstream-suites/S8d8833bcc0.json
"""
from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve()
REPO = HERE.parents[2]
EXTENSION = REPO / "tests/fixtures/model-registry-public-extension.ts"
MISSING = object()
SSE = {
    "openai-completions": (
        'data: {"id":"c1","model":"m","choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}\n\n'
        "data: [DONE]\n\n"
    ),
    "anthropic-messages": "".join(
        f"event: {event['type']}\ndata: {json.dumps(event)}\n\n"
        for event in [
            {"type": "message_start", "message": {"id": "m1", "model": "m", "usage": {"input_tokens": 5, "output_tokens": 1}}},
            {"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}},
            {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "ok"}},
            {"type": "content_block_stop", "index": 0},
            {"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 3}},
            {"type": "message_stop"},
        ]
    ),
}

CASES = []
AUDIT = {}


def add(line, title, *, models=None, auth=None, env=None, unset=None, ops=None, checks=None,
        original=None, kind="public", files=None, runs=None, loopback=False, reason=None, gap=None):
    CASES.append({
        "line": line,
        "title": title,
        "models": models,
        "auth": auth,
        "env": env or {},
        "unset": unset or [],
        "ops": ops or [],
        "checks": checks or [],
        "original": original or [],
        "kind": kind,
        "files": files or {},
        "runs": runs,
        "loopback": loopback,
        "reason": reason,
        "gap": gap,
    })


def eq(path, value):
    return {"path": path, "equals": value}


def ne(path, value):
    return {"path": path, "not_equals": value}


def defined(path):
    return {"path": path, "defined": True}


def undefined(path):
    return {"path": path, "undefined": True}


def gt(path, value):
    return {"path": path, "gt": value}


def contains(path, value):
    return {"path": path, "contains": value}


def length(path, value):
    return {"path": path, "length": value}


def ids(path, value):
    return {"path": path, "ids": value}


def every(path, value):
    return {"path": path, "every": value}


def every_contains(path, field, substring):
    return {"path": path, "every_contains": [field, substring]}


def some(path, value):
    return {"path": path, "some": value}


def id_contains(path, value):
    return {"path": path, "id_contains": value}


def none(path, value):
    return {"path": path, "none": value}


def match(path, value):
    return {"path": path, "match": value}


def provider_config(base_url, models, api="anthropic-messages", api_key="test-key"):
    return {
        "baseUrl": base_url,
        "apiKey": api_key,
        "api": api,
        "models": [
            {
                "id": item["id"],
                "name": item.get("name", item["id"]),
                "reasoning": False,
                "input": ["text"],
                "cost": {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0},
                "contextWindow": 100000,
                "maxTokens": 8000,
            }
            for item in models
        ],
    }


def provider_with_key(api_key):
    return provider_config("https://example.com/v1", [{"id": "test-model", "name": "Test Model"}], api_key=api_key)


COST = {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0}

# ---------------------------------------------------------------------------
# baseUrl override (no custom models)

add(95, "overriding baseUrl keeps all built-in models",
    models={"anthropic": {"baseUrl": "https://my-proxy.example.com/v1"}},
    ops=[{"op": "snapshot", "provider": "anthropic", "as": "anthropic"}],
    checks=[gt("out.anthropic", 1), id_contains("out.anthropic", "claude")],
    original=['expect(anthropicModels.length).toBeGreaterThan(1);',
              'expect(anthropicModels.some((m) => m.id.includes("claude"))).toBe(true);'])

add(108, "overriding baseUrl changes URL on all built-in models",
    models={"anthropic": {"baseUrl": "{{BASE_URL}}/v1"}},
    ops=[{"op": "snapshot", "provider": "anthropic", "as": "anthropic"},
         {"op": "request", "provider": "anthropic", "id": "claude-fable-5", "as": "request", "loopback": True}],
    env={"ANTHROPIC_API_KEY": "request-time-anthropic-key"},
    checks=[every("out.anthropic", {"baseUrl": "{{BASE_URL}}/v1"}),
            length("out.request.requests", 1),
            contains("out.request.requests.0.url", "/v1/messages"),
            eq("out.request.requests.0.headers.x-api-key", "request-time-anthropic-key")],
    original=['expect(model.baseUrl).toBe("https://my-proxy.example.com/v1");'],
    kind="adapt", loopback=True, reason="loopback provider request captures the effective URL and headers at request time")

add(122, "overriding headers resolves at request time",
    models={"anthropic": {"baseUrl": "{{BASE_URL}}/v1", "headers": {"X-Custom-Header": "custom-value"}}},
    env={"ANTHROPIC_API_KEY": "request-time-anthropic-key"},
    ops=[{"op": "snapshot", "provider": "anthropic", "as": "anthropic"},
         {"op": "getApiKeyAndHeaders", "provider": "anthropic", "id": "claude-fable-5", "as": "auth"},
         {"op": "request", "provider": "anthropic", "id": "claude-fable-5", "as": "request", "loopback": True}],
    checks=[eq("out.auth.ok", True),
            eq("out.auth.headers.X-Custom-Header", "custom-value"),
            length("out.request.requests", 1),
            eq("out.request.requests.0.headers.x-custom-header", "custom-value")],
    original=['expect(auth.ok).toBe(true);', 'expect(auth.headers?.["X-Custom-Header"]).toBe("custom-value");'],
    kind="adapt", loopback=True, reason="loopback provider request captures the effective URL and headers at request time")

add(141, "headers-only override resolves at request time",
    models={"anthropic": {"headers": {"X-Custom-Header": "custom-value"}}},
    env={"ANTHROPIC_API_KEY": "request-time-anthropic-key"},
    ops=[{"op": "getError", "as": "error"},
         {"op": "snapshot", "provider": "anthropic", "as": "anthropic"},
         {"op": "getApiKeyAndHeaders", "provider": "anthropic", "id": "claude-fable-5", "as": "auth"},
         {"op": "writeModels", "models": {"anthropic": {"baseUrl": "{{BASE_URL}}/v1", "headers": {"X-Custom-Header": "custom-value"}}}},
         {"op": "refresh"},
         {"op": "request", "provider": "anthropic", "id": "claude-fable-5", "as": "request", "loopback": True}],
    checks=[undefined("out.error"), eq("out.auth.ok", True),
            eq("out.auth.headers.X-Custom-Header", "custom-value"),
            length("out.request.requests", 1),
            eq("out.request.requests.0.headers.x-custom-header", "custom-value")],
    original=['expect(registry.getError()).toBeUndefined();', 'expect(auth.ok).toBe(true);',
              'expect(auth.headers?.["X-Custom-Header"]).toBe("custom-value");'],
    kind="adapt", loopback=True, reason="loopback provider request captures the effective URL and headers at request time")

add(163, "unconfigured compatibility auth includes static model headers",
    ops=[{"op": "getApiKeyAndHeaders", "mutateModel": {"provider": "missing-provider",
            "headers": {"X-Static-Model": "static-value"}}, "as": "auth"}],
    checks=[eq("out.auth", {"ok": True, "headers": {"X-Static-Model": "static-value"}})],
    original=['expect(auth).toEqual({ ok: true, headers: { "X-Static-Model": "static-value" } });'])


add(177, "baseUrl-only override does not affect other providers",
    models={"anthropic": {"baseUrl": "https://my-proxy.example.com/v1"}},
    ops=[{"op": "snapshot", "provider": "google", "as": "google"}],
    checks=[gt("out.google", 0), ne("out.google.0.baseUrl", "https://my-proxy.example.com/v1")],
    original=['expect(googleModels.length).toBeGreaterThan(0);',
              'expect(googleModels[0].baseUrl).not.toBe("https://my-proxy.example.com/v1");'])

add(190, "can mix baseUrl override and models merge",
    models={
        "anthropic": {"baseUrl": "https://anthropic-proxy.example.com/v1"},
        "google": provider_config("https://google-proxy.example.com/v1", [{"id": "gemini-custom"}], "google-generative-ai"),
    },
    ops=[{"op": "snapshot", "provider": "anthropic", "as": "anthropic"},
         {"op": "snapshot", "provider": "google", "as": "google"}],
    checks=[gt("out.anthropic", 1), eq("out.anthropic.0.baseUrl", "https://anthropic-proxy.example.com/v1"),
            gt("out.google", 1), some("out.google", {"id": "gemini-custom"})],
    original=['expect(anthropicModels.length).toBeGreaterThan(1);',
              'expect(anthropicModels[0].baseUrl).toBe("https://anthropic-proxy.example.com/v1");',
              'expect(googleModels.length).toBeGreaterThan(1);',
              'expect(googleModels.some((m) => m.id === "gemini-custom")).toBe(true);'])

add(215, "refresh() picks up baseUrl override changes",
    models={"anthropic": {"baseUrl": "https://first-proxy.example.com/v1"}},
    ops=[{"op": "snapshot", "provider": "anthropic", "as": "first"},
         {"op": "writeModels", "models": {"anthropic": {"baseUrl": "https://second-proxy.example.com/v1"}}},
         {"op": "refresh"},
         {"op": "snapshot", "provider": "anthropic", "as": "second"}],
    checks=[eq("out.first.0.baseUrl", "https://first-proxy.example.com/v1"),
            eq("out.second.0.baseUrl", "https://second-proxy.example.com/v1")],
    original=['expect(getModelsForProvider(registry, "anthropic")[0].baseUrl).toBe("https://first-proxy.example.com/v1");',
              'expect(getModelsForProvider(registry, "anthropic")[0].baseUrl).toBe("https://second-proxy.example.com/v1");'])

# ---------------------------------------------------------------------------
# custom models merge behavior

add(234, "built-in provider custom models inherit api and baseUrl without explicit fields",
    models={"openrouter": {"models": [{"id": "fake-provider/fake-model", "name": "Fake model", "reasoning": True, "input": ["text"]}]}},
    ops=[{"op": "getError", "as": "error"}, {"op": "find", "provider": "openrouter", "id": "fake-provider/fake-model", "as": "model"}],
    checks=[undefined("out.error"), defined("out.model"), eq("out.model.api", "openai-completions"),
            eq("out.model.baseUrl", "https://openrouter.ai/api/v1")],
    original=['expect(registry.getError()).toBeUndefined();', 'expect(model).toBeDefined();',
              'expect(model?.api).toBe("openai-completions");',
              'expect(model?.baseUrl).toBe("https://openrouter.ai/api/v1");'])

add(259, "non-built-in provider custom models still require baseUrl",
    models={"my-custom-provider": {"apiKey": "test-key", "models": [{"id": "my-model", "api": "openai-completions", "reasoning": False, "input": ["text"]}]}},
    ops=[{"op": "getError", "as": "error"}],
    checks=[contains("out.error", "baseUrl")],
    original=['expect(registry.getError()).toContain("baseUrl");'])

add(278, "reports every provider composition error",
    models={"broken-one": {"api": "openai-completions", "models": [{"id": "one"}]},
            "broken-two": {"api": "openai-completions", "models": [{"id": "two"}]}},
    ops=[{"op": "getError", "as": "error"}],
    checks=[contains("out.error", 'Provider "broken-one"'), contains("out.error", 'Provider "broken-two"')],
    original=["expect(error).toContain('Provider \"broken-one\"');",
              "expect(error).toContain('Provider \"broken-two\"');"])

add(291, "custom provider with same name as built-in merges with built-in models",
    models={"anthropic": provider_config("https://my-proxy.example.com/v1", [{"id": "claude-custom"}])},
    ops=[{"op": "snapshot", "provider": "anthropic", "as": "anthropic"}],
    checks=[gt("out.anthropic", 1), some("out.anthropic", {"id": "claude-custom"}), id_contains("out.anthropic", "claude")],
    original=['expect(anthropicModels.length).toBeGreaterThan(1);',
              'expect(anthropicModels.some((m) => m.id === "claude-custom")).toBe(true);',
              'expect(anthropicModels.some((m) => m.id.includes("claude"))).toBe(true);'])

add(304, "custom model with same id replaces built-in model by id",
    models={"openrouter": provider_config("https://my-proxy.example.com/v1", [{"id": "anthropic/claude-sonnet-4"}], "openai-completions")},
    ops=[{"op": "snapshot", "provider": "openrouter", "as": "models"}],
    checks=[{"path": "out.models", "id_count": ["anthropic/claude-sonnet-4", 1]},
            {"path": "out.models", "where": {"id": "anthropic/claude-sonnet-4", "equals": {"baseUrl": "https://my-proxy.example.com/v1"}}}],
    original=['expect(sonnetModels).toHaveLength(1);',
              'expect(sonnetModels[0].baseUrl).toBe("https://my-proxy.example.com/v1");'])

add(321, "custom provider with same name as built-in does not affect other built-in providers",
    models={"anthropic": provider_config("https://my-proxy.example.com/v1", [{"id": "claude-custom"}])},
    ops=[{"op": "snapshot", "provider": "google", "as": "google"},
         {"op": "snapshot", "provider": "openai", "as": "openai"}],
    checks=[gt("out.google", 0), gt("out.openai", 0)],
    original=['expect(getModelsForProvider(registry, "google").length).toBeGreaterThan(0);',
              'expect(getModelsForProvider(registry, "openai").length).toBeGreaterThan(0);'])

add(332, "provider-level baseUrl applies to both built-in and custom models",
    models={"anthropic": provider_config("https://merged-proxy.example.com/v1", [{"id": "claude-custom"}])},
    ops=[{"op": "snapshot", "provider": "anthropic", "as": "anthropic"}],
    checks=[every("out.anthropic", {"baseUrl": "https://merged-proxy.example.com/v1"})],
    original=['expect(model.baseUrl).toBe("https://merged-proxy.example.com/v1");'])

add(345, "provider-level compat applies to custom models",
    models={"demo": {"baseUrl": "https://example.com/v1", "apiKey": "DEMO_KEY", "api": "openai-completions",
                     "compat": {"supportsUsageInStreaming": False, "maxTokensField": "max_tokens"},
                     "models": [{"id": "demo-model", "reasoning": False, "input": ["text"], "cost": COST, "contextWindow": 1000, "maxTokens": 100}]}},
    ops=[{"op": "find", "provider": "demo", "id": "demo-model", "as": "model"}],
    checks=[eq("out.model.compat.supportsUsageInStreaming", False), eq("out.model.compat.maxTokensField", "max_tokens")],
    original=['expect(compat?.supportsUsageInStreaming).toBe(false);',
              'expect(compat?.maxTokensField).toBe("max_tokens");'])

add(375, "model-level compat overrides provider-level compat for custom models",
    models={"demo": {"baseUrl": "https://example.com/v1", "apiKey": "DEMO_KEY", "api": "openai-completions",
                     "compat": {"supportsUsageInStreaming": False, "maxTokensField": "max_tokens"},
                     "models": [{"id": "demo-model", "reasoning": False, "input": ["text"], "cost": COST, "contextWindow": 1000, "maxTokens": 100,
                                 "compat": {"supportsUsageInStreaming": True, "maxTokensField": "max_completion_tokens"}}]}},
    ops=[{"op": "find", "provider": "demo", "id": "demo-model", "as": "model"}],
    checks=[eq("out.model.compat.supportsUsageInStreaming", True), eq("out.model.compat.maxTokensField", "max_completion_tokens")],
    original=['expect(compat?.supportsUsageInStreaming).toBe(true);',
              'expect(compat?.maxTokensField).toBe("max_completion_tokens");'])

add(409, "provider-level compat applies to built-in models",
    models={"openrouter": {"compat": {"supportsUsageInStreaming": False, "supportsStrictMode": False}}},
    ops=[{"op": "snapshot", "provider": "openrouter", "as": "models"}],
    checks=[gt("out.models", 0), every("out.models", {"compat": {"supportsUsageInStreaming": False, "supportsStrictMode": False}})],
    original=['expect(models.length).toBeGreaterThan(0);',
              'expect(compat?.supportsUsageInStreaming).toBe(false);',
              'expect(compat?.supportsStrictMode).toBe(false);'])

add(430, "model schema accepts thinkingLevelMap and compat schema accepts supportsStrictMode and cacheControlFormat",
    models={"demo": {"baseUrl": "https://example.com/v1", "apiKey": "DEMO_KEY", "api": "openai-completions",
                     "models": [{"id": "demo-model", "reasoning": True, "input": ["text"], "cost": COST, "contextWindow": 1000, "maxTokens": 100,
                                 "thinkingLevelMap": {"minimal": None, "high": "max"},
                                 "compat": {"supportsStrictMode": False, "cacheControlFormat": "anthropic"}}]}},
    ops=[{"op": "getError", "as": "error"}, {"op": "find", "provider": "demo", "id": "demo-model", "as": "model"}],
    checks=[undefined("out.error"), eq("out.model.thinkingLevelMap", {"minimal": None, "high": "max"}),
            eq("out.model.compat.supportsStrictMode", False), eq("out.model.compat.cacheControlFormat", "anthropic")],
    original=['expect(registry.getError()).toBeUndefined();',
              'expect(model?.thinkingLevelMap).toEqual({ minimal: null, high: "max" });',
              'expect(compat?.supportsStrictMode).toBe(false);',
              'expect(compat?.cacheControlFormat).toBe("anthropic");'])

add(467, "compat schema accepts chat template thinking configuration",
    models={"demo": {"baseUrl": "https://example.com/v1", "apiKey": "DEMO_KEY", "api": "openai-completions",
                     "models": [
                         {"id": "kwargs-model", "reasoning": True, "input": ["text"], "cost": COST, "contextWindow": 1000, "maxTokens": 100,
                          "compat": {"thinkingFormat": "chat-template", "chatTemplateKwargs": {"preserve_thinking": True, "thinking": {"$var": "thinking.enabled"}}}},
                         {"id": "args-model", "reasoning": True, "input": ["text"], "cost": COST, "contextWindow": 1000, "maxTokens": 100,
                          "compat": {"thinkingFormat": "baseten", "chatTemplateArgs": {"enable_thinking": {"$var": "thinking.enabled"}}}},
                     ]}},
    ops=[{"op": "getError", "as": "error"}, {"op": "find", "provider": "demo", "id": "kwargs-model", "as": "kwargs"},
         {"op": "find", "provider": "demo", "id": "args-model", "as": "args"}],
    checks=[undefined("out.error"), eq("out.kwargs.compat.thinkingFormat", "chat-template"),
            eq("out.kwargs.compat.chatTemplateKwargs", {"preserve_thinking": True, "thinking": {"$var": "thinking.enabled"}}),
            eq("out.args.compat.thinkingFormat", "baseten"),
            eq("out.args.compat.chatTemplateArgs", {"enable_thinking": {"$var": "thinking.enabled"}})],
    original=['expect(registry.getError()).toBeUndefined();',
              'expect(kwargsCompat?.thinkingFormat).toBe("chat-template");',
              'expect(kwargsCompat?.chatTemplateKwargs).toEqual({',
              'preserve_thinking: true,',
              'thinking: { $var: "thinking.enabled" },',
              'expect(argsCompat?.thinkingFormat).toBe("baseten");',
              'expect(argsCompat?.chatTemplateArgs).toEqual({',
              'enable_thinking: { $var: "thinking.enabled" },'])

add(523, "compat schema accepts Anthropic eager tool input streaming flag",
    models={"demo": {"baseUrl": "https://example.com", "apiKey": "DEMO_KEY", "api": "anthropic-messages",
                     "compat": {"supportsEagerToolInputStreaming": False},
                     "models": [{"id": "demo-model", "reasoning": True, "input": ["text"], "cost": COST, "contextWindow": 1000, "maxTokens": 100}]}},
    ops=[{"op": "getError", "as": "error"}, {"op": "find", "provider": "demo", "id": "demo-model", "as": "model"}],
    checks=[undefined("out.error"), eq("out.model.compat.supportsEagerToolInputStreaming", False)],
    original=['expect(registry.getError()).toBeUndefined();',
              'expect(compat?.supportsEagerToolInputStreaming).toBe(false);'])

add(552, "compat schema accepts long cache retention flag",
    models={"demo": {"baseUrl": "https://example.com", "apiKey": "DEMO_KEY", "api": "anthropic-messages",
                     "compat": {"supportsLongCacheRetention": False},
                     "models": [{"id": "demo-model", "reasoning": True, "input": ["text"], "cost": COST, "contextWindow": 1000, "maxTokens": 100}]}},
    ops=[{"op": "getError", "as": "error"}, {"op": "find", "provider": "demo", "id": "demo-model", "as": "model"}],
    checks=[undefined("out.error"), eq("out.model.compat.supportsLongCacheRetention", False)],
    original=['expect(registry.getError()).toBeUndefined();',
              'expect(compat?.supportsLongCacheRetention).toBe(false);'])

add(581, "model-level baseUrl overrides provider-level baseUrl for custom models",
    models={"opencode-go": {"baseUrl": "https://opencode.ai/zen/go/v1", "apiKey": "TEST_KEY",
                            "models": [
                                {"id": "minimax-m2.5", "api": "anthropic-messages", "baseUrl": "https://opencode.ai/zen/go", "reasoning": True, "input": ["text"], "cost": {"input": 0.3, "output": 1.2, "cacheRead": 0.03, "cacheWrite": 0}, "contextWindow": 204800, "maxTokens": 131072},
                                {"id": "glm-5", "api": "openai-completions", "reasoning": True, "input": ["text"], "cost": {"input": 1, "output": 3.2, "cacheRead": 0.2, "cacheWrite": 0}, "contextWindow": 204800, "maxTokens": 131072},
                            ]}},
    ops=[{"op": "find", "provider": "opencode-go", "id": "minimax-m2.5", "as": "m25"},
         {"op": "find", "provider": "opencode-go", "id": "glm-5", "as": "glm5"}],
    checks=[eq("out.m25.baseUrl", "https://opencode.ai/zen/go"), eq("out.glm5.baseUrl", "https://opencode.ai/zen/go/v1")],
    original=['expect(m25?.baseUrl).toBe("https://opencode.ai/zen/go");',
              'expect(glm5?.baseUrl).toBe("https://opencode.ai/zen/go/v1");'])

add(618, "modelOverrides still apply when provider also defines models",
    models={"openrouter": {"baseUrl": "https://my-proxy.example.com/v1", "apiKey": "OPENROUTER_API_KEY", "api": "openai-completions",
                           "models": [{"id": "custom/openrouter-model", "name": "Custom OpenRouter Model", "reasoning": False, "input": ["text"], "cost": COST, "contextWindow": 128000, "maxTokens": 16384}],
                           "modelOverrides": {"anthropic/claude-sonnet-4": {"name": "Overridden Built-in Sonnet"}}}},
    ops=[{"op": "snapshot", "provider": "openrouter", "as": "models"}],
    checks=[some("out.models", {"id": "custom/openrouter-model"}),
            some("out.models", {"id": "anthropic/claude-sonnet-4", "name": "Overridden Built-in Sonnet"})],
    original=['expect(models.some((m) => m.id === "custom/openrouter-model")).toBe(true);',
              'expect(\n\t\t\t\tmodels.some((m) => m.id === "anthropic/claude-sonnet-4" && m.name === "Overridden Built-in Sonnet"),\n\t\t\t).toBe(true);'])

add(652, "refresh() reloads merged custom models from disk",
    models={"anthropic": provider_config("https://first-proxy.example.com/v1", [{"id": "claude-custom"}])},
    ops=[{"op": "snapshot", "provider": "anthropic", "as": "first"},
         {"op": "writeModels", "models": {"anthropic": provider_config("https://second-proxy.example.com/v1", [{"id": "claude-custom-2"}])}},
         {"op": "refresh"},
         {"op": "snapshot", "provider": "anthropic", "as": "second"}],
    checks=[some("out.first", {"id": "claude-custom"}), none("out.second", {"id": "claude-custom"}),
            some("out.second", {"id": "claude-custom-2"}), id_contains("out.second", "claude")],
    original=['expect(getModelsForProvider(registry, "anthropic").some((m) => m.id === "claude-custom")).toBe(true);',
              'expect(anthropicModels.some((m) => m.id === "claude-custom")).toBe(false);',
              'expect(anthropicModels.some((m) => m.id === "claude-custom-2")).toBe(true);',
              'expect(anthropicModels.some((m) => m.id.includes("claude"))).toBe(true);'])

add(671, "removing custom models from models.json keeps built-in provider models",
    models={"anthropic": provider_config("https://proxy.example.com/v1", [{"id": "claude-custom"}])},
    ops=[{"op": "snapshot", "provider": "anthropic", "as": "first"},
         {"op": "writeModels", "models": {}}, {"op": "refresh"},
         {"op": "snapshot", "provider": "anthropic", "as": "second"}],
    checks=[some("out.first", {"id": "claude-custom"}), none("out.second", {"id": "claude-custom"}),
            id_contains("out.second", "claude")],
    original=['expect(getModelsForProvider(registry, "anthropic").some((m) => m.id === "claude-custom")).toBe(true);',
              'expect(anthropicModels.some((m) => m.id === "claude-custom")).toBe(false);',
              'expect(anthropicModels.some((m) => m.id.includes("claude"))).toBe(true);'])

# ---------------------------------------------------------------------------
# modelOverrides (per-model customization)

add(689, "model override applies to a single built-in model",
    models={"openrouter": {"modelOverrides": {"anthropic/claude-sonnet-4": {"name": "Custom Sonnet Name"}}}},
    ops=[{"op": "snapshot", "provider": "openrouter", "as": "models"}],
    checks=[some("out.models", {"id": "anthropic/claude-sonnet-4", "name": "Custom Sonnet Name"}),
            {"path": "out.models", "where": {"id": "anthropic/claude-opus-4.1", "not_equals": {"name": "Custom Sonnet Name"}}}],
    original=['expect(sonnet?.name).toBe("Custom Sonnet Name");',
              'expect(opus?.name).not.toBe("Custom Sonnet Name");'])

ALLOWED_FALLBACK_MODELS = [
    {"provider": "anthropic", "model": "claude-opus-5", "cost": {"input": 5, "output": 25, "cacheRead": 0.5, "cacheWrite": 6.25}},
    {"provider": "anthropic", "model": "claude-opus-4-8", "cost": {"input": 4, "output": 20, "cacheRead": 0.4, "cacheWrite": 5}},
]
add(711, "Anthropic model override replaces allowed fallback metadata",
    models={"anthropic": {"modelOverrides": {"claude-fable-5": {"compat": {"allowedFallbackModels": ALLOWED_FALLBACK_MODELS}}}}},
    ops=[{"op": "getError", "as": "error"}, {"op": "find", "provider": "anthropic", "id": "claude-fable-5", "as": "model"}],
    checks=[undefined("out.error"), eq("out.model.compat.allowedFallbackModels", ALLOWED_FALLBACK_MODELS)],
    original=['expect(registry.getError()).toBeUndefined();',
              'expect(compat?.allowedFallbackModels).toEqual(allowedFallbackModels);'])

add(741, "empty allowed fallback model override disables server-side fallback",
    models={"anthropic": {"modelOverrides": {"claude-fable-5": {"compat": {"allowedFallbackModels": []}}}}},
    ops=[{"op": "getError", "as": "error"}, {"op": "find", "provider": "anthropic", "id": "claude-fable-5", "as": "model"}],
    checks=[undefined("out.error"), eq("out.model.compat.allowedFallbackModels", [])],
    original=['expect(registry.getError()).toBeUndefined();',
              'expect(compat?.allowedFallbackModels).toEqual([]);'])

add(757, "custom model and model override carry sampling params",
    models={"openrouter": {"baseUrl": "https://my-proxy.example.com/v1", "api": "openai-completions",
                           "models": [{"id": "custom/sampling-model", "samplingParams": {"temperature": 1, "top_p": 0.95, "top_k": 0}}],
                           "modelOverrides": {"anthropic/claude-sonnet-4": {"samplingParams": {"top_p": 0.9}}}}},
    ops=[{"op": "snapshot", "provider": "openrouter", "as": "models"}],
    checks=[some("out.models", {"id": "custom/sampling-model", "samplingParams": {"temperature": 1, "top_p": 0.95, "top_k": 0}}),
            some("out.models", {"id": "anthropic/claude-sonnet-4", "samplingParams": {"top_p": 0.9}}),
            {"path": "out.models", "where": {"id": "anthropic/claude-opus-4.1", "undefined": "samplingParams"}}],
    original=['expect(custom?.samplingParams).toEqual({ temperature: 1, top_p: 0.95, top_k: 0 });',
              'expect(sonnet?.samplingParams).toEqual({ top_p: 0.9 });',
              'expect(opus?.samplingParams).toBeUndefined();'])

add(790, "custom model and model override carry prompt cache lifetimes",
    models={"openrouter": {"baseUrl": "https://my-proxy.example.com/v1", "api": "openai-completions",
                           "models": [{"id": "custom/cached-model", "promptCache": {"short": 120}}],
                           "modelOverrides": {"anthropic/claude-sonnet-4": {"promptCache": {"short": 300}}}},
            "anthropic": {"modelOverrides": {"claude-sonnet-4-6": {"promptCache": {"long": 1800}}}}},
    ops=[{"op": "getError", "as": "error"}, {"op": "snapshot", "provider": "openrouter", "as": "openrouter"},
         {"op": "find", "provider": "anthropic", "id": "claude-sonnet-4-6", "as": "anthropic"}],
    checks=[undefined("out.error"),
            some("out.openrouter", {"id": "custom/cached-model", "promptCache": {"short": 120}}),
            some("out.openrouter", {"id": "anthropic/claude-sonnet-4", "promptCache": {"short": 300}}),
            {"path": "out.openrouter", "where": {"id": "anthropic/claude-opus-4.1", "undefined": "promptCache"}},
            eq("out.anthropic.promptCache", {"short": 300, "long": 1800})],
    original=['expect(registry.getError()).toBeUndefined();',
              'expect(openrouter.find((m) => m.id === "custom/cached-model")?.promptCache).toEqual({ short: 120 });',
              'expect(openrouter.find((m) => m.id === "anthropic/claude-sonnet-4")?.promptCache).toEqual({ short: 300 });',
              'expect(openrouter.find((m) => m.id === "anthropic/claude-opus-4.1")?.promptCache).toBeUndefined();',
              'expect(registry.find("anthropic", "claude-sonnet-4-6")?.promptCache).toEqual({ short: 300, long: 1800 });'])

add(819, "model override deep-merges image resize limits",
    models={"test": {"baseUrl": "https://example.com", "apiKey": "test-key", "api": "openai-completions",
                     "models": [{"id": "vision-model", "input": ["text", "image"],
                                 "inputLimits": {"maxRequestBytes": 32 * 1024 * 1024,
                                                 "images": {"maxPerRequest": 100, "resize": {"maxWidth": 2000, "maxHeight": 2000, "maxBytes": 4.5 * 1024 * 1024, "jpegQuality": 80}}}}],
                     "modelOverrides": {"vision-model": {"inputLimits": {"images": {"resize": {"maxWidth": 1568, "maxBytes": 524288, "jpegQuality": 75}}}}}}},
    ops=[{"op": "getError", "as": "error"}, {"op": "find", "provider": "test", "id": "vision-model", "as": "model"}],
    checks=[undefined("out.error"), match("out.model.inputLimits", {"maxRequestBytes": 32 * 1024 * 1024,
            "images": {"maxPerRequest": 100, "resize": {"maxWidth": 1568, "maxHeight": 2000, "maxBytes": 524288, "jpegQuality": 75}}})],
    original=['expect(registry.getError()).toBeUndefined();',
              'expect(model?.inputLimits).toMatchObject({',
              'maxRequestBytes: 32 * 1024 * 1024,',
              'resize: { maxWidth: 1568, maxHeight: 2000, maxBytes: 524288, jpegQuality: 75 },'])

add(866, "model override with compat.openRouterRouting",
    models={"openrouter": {"modelOverrides": {"anthropic/claude-sonnet-4": {"compat": {"openRouterRouting": {"only": ["amazon-bedrock"]}}}}}},
    ops=[{"op": "find", "provider": "openrouter", "id": "anthropic/claude-sonnet-4", "as": "sonnet"}],
    checks=[eq("out.sonnet.compat.openRouterRouting", {"only": ["amazon-bedrock"]})],
    original=['expect(compat?.openRouterRouting).toEqual({ only: ["amazon-bedrock"] });'])

add(887, "supportsFinishReason can be configured at provider and model levels",
    models={"openrouter": {"compat": {"supportsFinishReason": True},
                           "modelOverrides": {"anthropic/claude-sonnet-4": {"compat": {"supportsFinishReason": False}}}}},
    ops=[{"op": "find", "provider": "openrouter", "id": "anthropic/claude-sonnet-4", "as": "sonnet"},
         {"op": "find", "provider": "openrouter", "id": "anthropic/claude-opus-4.1", "as": "opus"}],
    checks=[eq("out.sonnet.compat.supportsFinishReason", False), eq("out.opus.compat.supportsFinishReason", True)],
    original=['expect((sonnet?.compat as OpenAICompletionsCompat | undefined)?.supportsFinishReason).toBe(false);',
              'expect((opus?.compat as OpenAICompletionsCompat | undefined)?.supportsFinishReason).toBe(true);'])

add(907, "model override deep merges compat settings",
    models={"openrouter": {"modelOverrides": {"anthropic/claude-sonnet-4": {"compat": {"openRouterRouting": {"order": ["anthropic", "together"]}}}}}},
    ops=[{"op": "find", "provider": "openrouter", "id": "anthropic/claude-sonnet-4", "as": "sonnet"}],
    checks=[eq("out.sonnet.compat.openRouterRouting", {"order": ["anthropic", "together"]})],
    original=['expect(compat?.openRouterRouting).toEqual({ order: ["anthropic", "together"] });'])

add(929, "multiple model overrides on same provider",
    models={"openrouter": {"modelOverrides": {
        "anthropic/claude-sonnet-4": {"compat": {"openRouterRouting": {"only": ["amazon-bedrock"]}}},
        "anthropic/claude-opus-4.1": {"compat": {"openRouterRouting": {"only": ["anthropic"]}}}}}},
    ops=[{"op": "find", "provider": "openrouter", "id": "anthropic/claude-sonnet-4", "as": "sonnet"},
         {"op": "find", "provider": "openrouter", "id": "anthropic/claude-opus-4.1", "as": "opus"}],
    checks=[eq("out.sonnet.compat.openRouterRouting", {"only": ["amazon-bedrock"]}),
            eq("out.opus.compat.openRouterRouting", {"only": ["anthropic"]})],
    original=['expect(sonnetCompat?.openRouterRouting).toEqual({ only: ["amazon-bedrock"] });',
              'expect(opusCompat?.openRouterRouting).toEqual({ only: ["anthropic"] });'])

add(955, "model override combined with baseUrl override",
    models={"openrouter": {"baseUrl": "https://my-proxy.example.com/v1",
                           "modelOverrides": {"anthropic/claude-sonnet-4": {"name": "Proxied Sonnet"}}}},
    ops=[{"op": "find", "provider": "openrouter", "id": "anthropic/claude-sonnet-4", "as": "sonnet"},
         {"op": "find", "provider": "openrouter", "id": "anthropic/claude-opus-4.1", "as": "opus"}],
    checks=[eq("out.sonnet.baseUrl", "https://my-proxy.example.com/v1"), eq("out.sonnet.name", "Proxied Sonnet"),
            eq("out.opus.baseUrl", "https://my-proxy.example.com/v1"), ne("out.opus.name", "Proxied Sonnet")],
    original=['expect(sonnet?.baseUrl).toBe("https://my-proxy.example.com/v1");',
              'expect(sonnet?.name).toBe("Proxied Sonnet");',
              'expect(opus?.baseUrl).toBe("https://my-proxy.example.com/v1");',
              'expect(opus?.name).not.toBe("Proxied Sonnet");'])

add(981, "model override for non-existent model ID is ignored",
    models={"openrouter": {"modelOverrides": {"nonexistent/model-id": {"name": "This should not appear"}}}},
    ops=[{"op": "snapshot", "provider": "openrouter", "as": "models"}, {"op": "getError", "as": "error"}],
    checks=[none("out.models", {"id": "nonexistent/model-id"}), undefined("out.error")],
    original=['expect(models.find((m) => m.id === "nonexistent/model-id")).toBeUndefined();',
              'expect(registry.getError()).toBeUndefined();'])

add(1001, "model override can change cost fields partially",
    models={"openrouter": {"modelOverrides": {"anthropic/claude-sonnet-4": {"cost": {"input": 99}}}}},
    ops=[{"op": "find", "provider": "openrouter", "id": "anthropic/claude-sonnet-4", "as": "sonnet"}],
    checks=[eq("out.sonnet.cost.input", 99), gt("out.sonnet.cost.output", 0)],
    original=['expect(sonnet?.cost.input).toBe(99);', 'expect(sonnet?.cost.output).toBeGreaterThan(0);'])

add(1022, "model override can add headers at request time",
    models={"openrouter": {"baseUrl": "{{BASE_URL}}", "modelOverrides": {"anthropic/claude-sonnet-4": {"headers": {"X-Custom-Model-Header": "value"}}}}},
    env={"OPENROUTER_API_KEY": "request-time-openrouter-key"},
    ops=[{"op": "find", "provider": "openrouter", "id": "anthropic/claude-sonnet-4", "as": "sonnet"},
         {"op": "getApiKeyAndHeaders", "provider": "openrouter", "id": "anthropic/claude-sonnet-4", "as": "auth"},
         {"op": "request", "provider": "openrouter", "id": "anthropic/claude-sonnet-4", "as": "request", "loopback": True}],
    checks=[defined("out.sonnet"), eq("out.auth.ok", True),
            eq("out.auth.headers.X-Custom-Model-Header", "value"),
            length("out.request.requests", 1),
            eq("out.request.requests.0.headers.x-custom-model-header", "value"),
            eq("out.request.requests.0.headers.x-api-key", "request-time-openrouter-key")],
    original=['expect(sonnet).toBeDefined();', 'expect(auth.ok).toBe(true);',
              'expect(auth.headers?.["X-Custom-Model-Header"]).toBe("value");'],
    kind="adapt", loopback=True, reason="loopback provider request captures the effective URL and headers at request time")

add(1045, "refresh() picks up model override changes",
    models={"openrouter": {"modelOverrides": {"anthropic/claude-sonnet-4": {"name": "First Name"}}}},
    ops=[{"op": "find", "provider": "openrouter", "id": "anthropic/claude-sonnet-4", "as": "first"},
         {"op": "writeModels", "models": {"openrouter": {"modelOverrides": {"anthropic/claude-sonnet-4": {"name": "Second Name"}}}}},
         {"op": "refresh"}, {"op": "find", "provider": "openrouter", "id": "anthropic/claude-sonnet-4", "as": "second"}],
    checks=[eq("out.first.name", "First Name"), eq("out.second.name", "Second Name")],
    original=[').toBe("First Name");', ').toBe("Second Name");'])

add(1078, "removing model override restores built-in values",
    models={"openrouter": {"modelOverrides": {"anthropic/claude-sonnet-4": {"name": "Custom Name"}}}},
    ops=[{"op": "find", "provider": "openrouter", "id": "anthropic/claude-sonnet-4", "as": "first"},
         {"op": "writeModels", "models": {}}, {"op": "refresh"},
         {"op": "find", "provider": "openrouter", "id": "anthropic/claude-sonnet-4", "as": "second"}],
    checks=[eq("out.first.name", "Custom Name"), ne("out.second.name", "Custom Name")],
    original=['expect(customName).toBe("Custom Name");', 'expect(restoredName).not.toBe("Custom Name");'])

# ---------------------------------------------------------------------------
# dynamic provider lifecycle

add(1107, "getProviderDisplayName resolves registered, OAuth, built-in, and fallback names",
    ops=[
        {"op": "getProviderDisplayName", "provider": "openai", "as": "openai"},
        {"op": "getProviderDisplayName", "provider": "github-copilot", "as": "copilot"},
        {"op": "getProviderDisplayName", "provider": "zai", "as": "zai"},
        {"op": "getProviderDisplayName", "provider": "unknown-provider", "as": "unknown"},
        {"op": "registerProvider", "name": "named-provider", "config": {
            "name": "Named Provider", "baseUrl": "https://provider.test/v1", "apiKey": "test-key",
            "api": "openai-completions",
            "models": [{"id": "demo-model", "name": "Demo Model", "reasoning": False, "input": ["text"],
                        "cost": COST, "contextWindow": 128000, "maxTokens": 4096}]}},
        {"op": "getProviderDisplayName", "provider": "named-provider", "as": "named"},
        {"op": "oauthDisplay"},
    ],
    checks=[eq("out.openai", "OpenAI"), eq("out.copilot", "GitHub Copilot"), eq("out.zai", "Z.AI"),
            eq("out.unknown", "unknown-provider"), eq("out.named", "Named Provider"),
            eq("out.oauthDisplay", "OAuth Provider")],
    original=['expect(registry.getProviderDisplayName("openai")).toBe("OpenAI");',
              'expect(registry.getProviderDisplayName("github-copilot")).toBe("GitHub Copilot");',
              'expect(registry.getProviderDisplayName("zai")).toBe("Z.AI");',
              'expect(registry.getProviderDisplayName("unknown-provider")).toBe("unknown-provider");',
              'expect(registry.getProviderDisplayName("named-provider")).toBe("Named Provider");',
              'expect(registry.getProviderDisplayName("oauth-provider")).toBe("OAuth Provider");'])

add(1158, "modelOverrides apply to dynamically registered provider models",
    models={"extension-provider": {"modelOverrides": {"extension-model": {
        "name": "Overridden Extension Model",
        "thinkingLevelMap": {"off": None, "minimal": None, "low": None, "medium": None, "xhigh": "max"},
        "headers": {"x-model-override": "enabled"}}}}},
    ops=[
        {"op": "registerProvider", "name": "extension-provider", "config": {
            "baseUrl": "https://provider.test/v1", "apiKey": "test-key", "api": "openai-completions",
            "models": [{"id": "extension-model", "name": "Extension Model", "reasoning": True, "input": ["text"],
                        "cost": COST, "contextWindow": 128000, "maxTokens": 4096}]}},
        {"op": "refresh"},
        {"op": "find", "provider": "extension-provider", "id": "extension-model", "as": "model"},
        {"op": "getSupportedThinkingLevels", "provider": "extension-provider", "id": "extension-model", "as": "levels"},
        {"op": "getApiKeyAndHeaders", "provider": "extension-provider", "id": "extension-model", "as": "auth"},
    ],
    checks=[defined("out.model"), eq("out.model.name", "Overridden Extension Model"),
            eq("out.model.thinkingLevelMap", {"off": None, "minimal": None, "low": None, "medium": None, "xhigh": "max"}),
            eq("out.levels", ["high", "xhigh"]),
            match("out.auth", {"ok": True, "headers": {"x-model-override": "enabled"}})],
    original=['expect(model.name).toBe("Overridden Extension Model");',
              'expect(model.thinkingLevelMap).toEqual({',
              'expect(getSupportedThinkingLevels(model)).toEqual(["high", "xhigh"]);',
              'expect(await registry.getApiKeyAndHeaders(model)).toMatchObject({',
              'headers: { "x-model-override": "enabled" },'])

add(1215, "stored API key env propagates to request auth and resolves headers",
    auth={"cloudflare-ai-gateway": {"type": "api_key", "key": "$CLOUDFLARE_API_KEY",
          "env": {"CLOUDFLARE_API_KEY": "stored-cf-token", "CLOUDFLARE_ACCOUNT_ID": "stored-account", "CLOUDFLARE_GATEWAY_ID": "stored-gateway"}}},
    models={"cloudflare-ai-gateway": {"headers": {"x-account": "$CLOUDFLARE_ACCOUNT_ID"}}},
    ops=[{"op": "storedEnvAuth"}],
    checks=[eq("out.auth", {"ok": True, "headers": {"cf-aig-authorization": "Bearer stored-cf-token",
            "Authorization": None, "x-api-key": None, "x-account": "stored-account"},
            "env": {"CLOUDFLARE_ACCOUNT_ID": "stored-account", "CLOUDFLARE_GATEWAY_ID": "stored-gateway"}})],
    original=['expect(model).toBeDefined();', 'expect(auth).toEqual({',
              '"cf-aig-authorization": "Bearer stored-cf-token",',
              'Authorization: null,', '"x-api-key": null,', '"x-account": "stored-account",',
              'CLOUDFLARE_ACCOUNT_ID: "stored-account",', 'CLOUDFLARE_GATEWAY_ID: "stored-gateway",'])

add(1253, "registerProvider treats uppercase apiKey and headers as literals",
    env={"CUSTOM_NAME": "env-CUSTOM_NAME", "BEARER": "env-BEARER", "MODEL_TOKEN": "env-MODEL_TOKEN"},
    ops=[
        {"op": "registerProvider", "name": "literal-provider", "config": {
            "baseUrl": "https://provider.test/v1", "apiKey": "CUSTOM_NAME", "api": "openai-completions",
            "headers": {"Authorization": "BEARER"},
            "models": [{"id": "demo-model", "name": "demo-model", "reasoning": False, "input": ["text"],
                        "cost": COST, "contextWindow": 100000, "maxTokens": 8000,
                        "headers": {"x-model-token": "MODEL_TOKEN"}}]}},
        {"op": "getApiKeyForProvider", "provider": "literal-provider", "as": "key"},
        {"op": "find", "provider": "literal-provider", "id": "demo-model", "as": "model"},
        {"op": "getApiKeyAndHeaders", "provider": "literal-provider", "id": "demo-model", "as": "auth"},
    ],
    checks=[eq("out.key", "CUSTOM_NAME"), defined("out.model"),
            match("out.auth", {"ok": True, "apiKey": "CUSTOM_NAME",
                               "headers": {"Authorization": "BEARER", "x-model-token": "MODEL_TOKEN"}})],
    original=['expect(await registry.getApiKeyForProvider("literal-provider")).toBe("CUSTOM_NAME");',
              'expect(model).toBeDefined();',
              'expect(await registry.getApiKeyAndHeaders(model!)).toMatchObject({',
              'apiKey: "CUSTOM_NAME",', 'Authorization: "BEARER",', '"x-model-token": "MODEL_TOKEN",',
              'expect(warnSpy).not.toHaveBeenCalled();'])

add(1306, "failed registerProvider does not persist invalid streamSimple config",
    ops=[{"op": "failedStream"}, {"op": "refresh", "as": "refresh"}],
    checks=[contains("out.registerError", 'Provider broken-provider: "api" is required when registering streamSimple.'),
            eq("out.refresh.aborted", False)],
    original=[').toThrow(\'Provider broken-provider: "api" is required when registering streamSimple.\');',
              'await expect(registry.refresh()).resolves.toMatchObject({ aborted: false });'])

add(1320, "failed registerProvider does not remove existing provider models",
    ops=[{"op": "failedModels"}],
    checks=[eq("out.beforeFailedRegister", True),
            contains("out.failedRegisterError", 'Provider demo-provider, model broken-model: no "api" specified.'),
            eq("out.afterFailedRegister", True), eq("out.refresh.aborted", False), eq("out.afterRefresh", True)],
    original=['expect(registry.find("demo-provider", "demo-model")).toBeDefined();',
              ').toThrow(\'Provider demo-provider, model broken-model: no "api" specified.\');',
              'await expect(registry.refresh()).resolves.toMatchObject({ aborted: false });'])

add(1365, "unregisterProvider removes the runtime OAuth overlay without mutating global state",
    ops=[{"op": "oauthAnthropic"}],
    checks=[eq("out.beforeUnregister", "Custom Anthropic OAuth"), undefined("out.afterUnregister")],
    original=['expect(registry.getRegisteredProviderConfig("anthropic")?.oauth?.name).toBe("Custom Anthropic OAuth");',
              'expect(registry.getRegisteredProviderConfig("anthropic")).toBeUndefined();'])

add(1388, "streamSimple overlays do not mutate the global compat API registry",
    ops=[{"op": "streamOverlay"}],
    checks=[ne("out.beforeError", "custom streamSimple override"),
            ne("out.afterError", "custom streamSimple override")],
    original=['expect(threwCustomOverride).toBe(false);',
              'expect(threwCustomOverrideAfterUnregister).toBe(false);'])

add(1419, "baseUrl-only override keeps built-in provider models after refresh",
    ops=[{"op": "registerProvider", "name": "anthropic", "config": {"baseUrl": "https://proxy.test/anthropic"}},
         {"op": "refresh"}, {"op": "snapshot", "provider": "anthropic", "as": "anthropic"}],
    checks=[gt("out.anthropic", 1), every("out.anthropic", {"baseUrl": "https://proxy.test/anthropic"})],
    original=['expect(anthropicModels.length).toBeGreaterThan(1);',
              'expect(anthropicModels.every((m) => m.baseUrl === "https://proxy.test/anthropic")).toBe(true);'])

add(1430, "models-only override replaces built-in provider models after refresh",
    ops=[{"op": "registerProvider", "name": "anthropic", "config": provider_config("https://custom.test/anthropic", [{"id": "custom-claude"}])},
         {"op": "refresh"}, {"op": "snapshot", "provider": "anthropic", "as": "anthropic"},
         {"op": "find", "provider": "anthropic", "id": "custom-claude", "as": "model"}],
    checks=[ids("out.anthropic", ["custom-claude"]), eq("out.model.baseUrl", "https://custom.test/anthropic")],
    original=['expect(getModelsForProvider(registry, "anthropic").map((m) => m.id)).toEqual(["custom-claude"]);',
              'expect(registry.find("anthropic", "custom-claude")?.baseUrl).toBe("https://custom.test/anthropic");'])

add(1443, "models plus baseUrl override replaces built-in provider models after refresh",
    ops=[{"op": "registerProvider", "name": "anthropic", "config": provider_config("https://custom.test/anthropic", [{"id": "custom-claude"}])},
         {"op": "registerProvider", "name": "anthropic", "config": {"baseUrl": "https://proxy.test/anthropic"}},
         {"op": "refresh"}, {"op": "snapshot", "provider": "anthropic", "as": "anthropic"},
         {"op": "find", "provider": "anthropic", "id": "custom-claude", "as": "model"}],
    checks=[ids("out.anthropic", ["custom-claude"]), eq("out.model.baseUrl", "https://proxy.test/anthropic")],
    original=['expect(getModelsForProvider(registry, "anthropic").map((m) => m.id)).toEqual(["custom-claude"]);',
              'expect(registry.find("anthropic", "custom-claude")?.baseUrl).toBe("https://proxy.test/anthropic");'])

add(1457, "models-only custom provider registration survives refresh",
    ops=[{"op": "registerProvider", "name": "custom-provider",
          "config": provider_config("https://custom.test/v1", [{"id": "custom-a"}, {"id": "custom-b"}], "openai-completions")},
         {"op": "refresh"}, {"op": "snapshot", "provider": "custom-provider", "as": "models"}],
    checks=[ids("out.models", ["custom-a", "custom-b"])],
    original=['expect(getModelsForProvider(registry, "custom-provider").map((m) => m.id)).toEqual([',
              '"custom-a",', '"custom-b",'])

add(1472, "baseUrl-only override keeps custom provider models after refresh",
    ops=[{"op": "registerProvider", "name": "custom-provider",
          "config": provider_config("https://custom.test/v1", [{"id": "custom-a"}, {"id": "custom-b"}], "openai-completions")},
         {"op": "registerProvider", "name": "custom-provider", "config": {"baseUrl": "https://proxy.test/custom"}},
         {"op": "refresh"}, {"op": "snapshot", "provider": "custom-provider", "as": "models"}],
    checks=[ids("out.models", ["custom-a", "custom-b"]), every("out.models", {"baseUrl": "https://proxy.test/custom"})],
    original=['expect(getModelsForProvider(registry, "custom-provider").map((m) => m.id)).toEqual([',
              '(m) => m.baseUrl === "https://proxy.test/custom",'])

add(1493, "headers-only override keeps custom provider models after refresh",
    ops=[{"op": "registerProvider", "name": "custom-provider",
          "config": provider_config("https://custom.test/v1", [{"id": "custom-a"}, {"id": "custom-b"}], "openai-completions")},
         {"op": "registerProvider", "name": "custom-provider", "config": {"headers": {"x-proxy": "enabled"}}},
         {"op": "refresh"}, {"op": "snapshot", "provider": "custom-provider", "as": "models"},
         {"op": "getApiKeyAndHeaders", "provider": "custom-provider", "id": "custom-a", "as": "auth"}],
    checks=[ids("out.models", ["custom-a", "custom-b"]), every("out.models", {"baseUrl": "https://custom.test/v1"}),
            match("out.auth", {"ok": True, "headers": {"x-proxy": "enabled"}})],
    original=['expect(models.map((m) => m.id)).toEqual(["custom-a", "custom-b"]);',
              'expect(models.every((m) => m.baseUrl === "https://custom.test/v1")).toBe(true);',
              'expect(await registry.getApiKeyAndHeaders(models[0])).toMatchObject({',
              'headers: { "x-proxy": "enabled" },'])

# ---------------------------------------------------------------------------
# API key resolution

def key_case(line, title, key, expected, *, env=None, unset=None, original=None):
    add(line, title, models={"custom-provider": provider_with_key(key)}, env=env, unset=unset,
        ops=[{"op": "getApiKeyForProvider", "provider": "custom-provider", "as": "key"}],
        checks=[undefined("out.key")] if expected is MISSING else [eq("out.key", expected)],
        original=original or [])


key_case(1535, "apiKey with ! prefix executes command and uses stdout",
         "!echo test-api-key-from-command", "test-api-key-from-command",
         original=['expect(apiKey).toBe("test-api-key-from-command");'])
key_case(1546, "apiKey with ! prefix trims whitespace from command output",
         "!echo '  spaced-key  '", "spaced-key",
         original=['expect(apiKey).toBe("spaced-key");'])
key_case(1557, "apiKey with ! prefix handles multiline output (uses trimmed result)",
         r"!printf 'line1\nline2'", "line1\nline2",
         original=['expect(apiKey).toBe("line1\\nline2");'])
key_case(1568, "apiKey with ! prefix returns undefined on command failure",
         "!exit 1", MISSING, original=['expect(apiKey).toBeUndefined();'])
key_case(1579, "apiKey with ! prefix returns undefined on nonexistent command",
         "!nonexistent-command-12345", MISSING, original=['expect(apiKey).toBeUndefined();'])
key_case(1590, "apiKey with ! prefix returns undefined on empty output",
         "!printf ''", MISSING, original=['expect(apiKey).toBeUndefined();'])
key_case(1601, "apiKey with $ prefix resolves to env value",
         "$TEST_API_KEY_12345", "env-api-key-value", env={"TEST_API_KEY_12345": "env-api-key-value"},
         original=['expect(apiKey).toBe("env-api-key-value");'])
key_case(1623, "apiKey with braced env syntax resolves to env value",
         "${TEST_BRACED_API_KEY_12345}", "braced-env-api-key-value",
         env={"TEST_BRACED_API_KEY_12345": "braced-env-api-key-value"},
         original=['expect(apiKey).toBe("braced-env-api-key-value");'])
key_case(1646, "apiKey interpolates braced env references inside literals",
         "${TEST_INTERPOLATED_PART_A_12345}_${TEST_INTERPOLATED_PART_B_12345}", "left_right",
         env={"TEST_INTERPOLATED_PART_A_12345": "left", "TEST_INTERPOLATED_PART_B_12345": "right"},
         original=['expect(apiKey).toBe("left_right");'])
key_case(1678, "apiKey with $$ prefix escapes a leading dollar",
         "$$TEST_API_KEY_12345", "$TEST_API_KEY_12345",
         original=['expect(apiKey).toBe("$TEST_API_KEY_12345");'])
key_case(1689, "apiKey with $! escapes a literal bang and still interpolates later env refs",
         "$!literal-$TEST_API_KEY_12345", "!literal-env-api-key-value",
         env={"TEST_API_KEY_12345": "env-api-key-value"},
         original=['expect(apiKey).toBe("!literal-env-api-key-value");'])
key_case(1711, "plain apiKey is used directly even when it matches an env var",
         "TEST_API_KEY_12345", "TEST_API_KEY_12345", env={"TEST_API_KEY_12345": "env-api-key-value"},
         original=['expect(apiKey).toBe("TEST_API_KEY_12345");'])
key_case(1733, "apiKey as literal value is used directly when not an env var",
         "literal_api_key_value", "literal_api_key_value", unset=["literal_api_key_value"],
         original=['expect(apiKey).toBe("literal_api_key_value");'])
key_case(1747, "apiKey command can use shell features like pipes",
         "!echo 'hello world' | tr ' ' '-'", "hello-world",
         original=['expect(apiKey).toBe("hello-world");'])

# ---------------------------------------------------------------------------
# request-time resolution

COUNTER_COMMAND = '!sh -c \'count=$(cat "{{TMP}}/counter"); echo $((count + 1)) > "{{TMP}}/counter"; echo "key-value"\''
FAILING_COUNTER_COMMAND = '!sh -c \'count=$(cat "{{TMP}}/counter"); echo $((count + 1)) > "{{TMP}}/counter"; exit 1\''
STATUS_COUNTER_COMMAND = '!sh -c \'echo 1 > "{{TMP}}/counter"; echo key-value\''

add(1759, "command is executed on every provider lookup",
    models={"custom-provider": provider_with_key(COUNTER_COMMAND)}, files={"counter": "0"},
    ops=[{"op": "getApiKeyForProvider", "provider": "custom-provider", "as": "key1"},
         {"op": "getApiKeyForProvider", "provider": "custom-provider", "as": "key2"},
         {"op": "getApiKeyForProvider", "provider": "custom-provider", "as": "key3"},
         {"op": "readFile", "path": "{{TMP}}/counter", "as": "counter"}],
    checks=[eq("out.key1", "key-value"), eq("out.key2", "key-value"), eq("out.key3", "key-value"),
            eq("out.counter", "3")],
    original=['expect(count).toBe(3);'])

add(1778, "commands are re-executed across registry instances",
    models={"custom-provider": provider_with_key(COUNTER_COMMAND)}, files={"counter": "0"},
    runs=[[{"op": "getApiKeyForProvider", "provider": "custom-provider", "as": "key"}],
          [{"op": "getApiKeyForProvider", "provider": "custom-provider", "as": "key"}]],
    checks=[eq("out.run1.key", "key-value"), eq("out.run2.key", "key-value"), eq("out.counter", "2")],
    original=['expect(count).toBe(2);'])

add(1798, "different commands resolve independently",
    models={"provider-a": provider_with_key("!echo key-a"), "provider-b": provider_with_key("!echo key-b")},
    ops=[{"op": "getApiKeyForProvider", "provider": "provider-a", "as": "keyA"},
         {"op": "getApiKeyForProvider", "provider": "provider-b", "as": "keyB"}],
    checks=[eq("out.keyA", "key-a"), eq("out.keyB", "key-b")],
    original=['expect(keyA).toBe("key-a");', 'expect(keyB).toBe("key-b");'])

add(1813, "failed commands are retried",
    models={"custom-provider": provider_with_key(FAILING_COUNTER_COMMAND)}, files={"counter": "0"},
    ops=[{"op": "getApiKeyForProvider", "provider": "custom-provider", "as": "key1"},
         {"op": "getApiKeyForProvider", "provider": "custom-provider", "as": "key2"},
         {"op": "readFile", "path": "{{TMP}}/counter", "as": "counter"}],
    checks=[undefined("out.key1"), undefined("out.key2"), eq("out.counter", "2")],
    original=['expect(key1).toBeUndefined();', 'expect(key2).toBeUndefined();', 'expect(count).toBe(2);'])

add(1834, "provider auth status reports apiKey environment variables from models.json",
    models={"custom-provider": provider_with_key("$TEST_API_KEY_STATUS_TEST_98765")},
    env={"TEST_API_KEY_STATUS_TEST_98765": "status-test-key"},
    ops=[{"op": "getProviderAuthStatus", "provider": "custom-provider", "as": "status"}],
    checks=[eq("out.status", {"configured": True, "source": "environment", "label": "TEST_API_KEY_STATUS_TEST_98765"})],
    original=['expect(registry.getProviderAuthStatus("custom-provider")).toEqual({',
              'source: "environment",', 'label: envVarName,'])

add(1861, "provider auth status reports interpolated apiKey environment variables",
    models={"custom-provider": provider_with_key("${TEST_API_KEY_STATUS_PART_A_98765}_${TEST_API_KEY_STATUS_PART_B_98765}")},
    env={"TEST_API_KEY_STATUS_PART_A_98765": "left", "TEST_API_KEY_STATUS_PART_B_98765": "right"},
    ops=[{"op": "getProviderAuthStatus", "provider": "custom-provider", "as": "status"}],
    checks=[eq("out.status", {"configured": True, "source": "environment",
                              "label": "TEST_API_KEY_STATUS_PART_A_98765, TEST_API_KEY_STATUS_PART_B_98765"})],
    original=['source: "environment",', 'label: `${envVarNameA}, ${envVarNameB}`,'])

add(1896, "provider auth status reports non-env apiKey values from models.json as a config key",
    models={"custom-provider": provider_with_key("literal_api_key_value")},
    ops=[{"op": "getProviderAuthStatus", "provider": "custom-provider", "as": "status"}],
    checks=[eq("out.status", {"configured": True, "source": "models_json_key"})],
    original=['expect(registry.getProviderAuthStatus("custom-provider")).toEqual({',
              'source: "models_json_key",'])

add(1909, "missing explicit env apiKey keeps provider unavailable",
    models={"custom-provider": provider_with_key("$TEST_API_KEY_MISSING_TEST_98765")},
    unset=["TEST_API_KEY_MISSING_TEST_98765"],
    ops=[{"op": "getProviderAuthStatus", "provider": "custom-provider", "as": "status"},
         {"op": "getAvailable", "as": "available"}],
    checks=[eq("out.status", {"configured": False}), none("out.available", {"provider": "custom-provider"})],
    original=['expect(registry.getProviderAuthStatus("custom-provider")).toEqual({ configured: false });',
              'expect(registry.getAvailable().some((model) => model.provider === "custom-provider")).toBe(false);'])

add(1932, "provider auth status reports command apiKey values from models.json without executing them",
    models={"custom-provider": provider_with_key(STATUS_COUNTER_COMMAND)}, files={"counter": "0"},
    ops=[{"op": "getProviderAuthStatus", "provider": "custom-provider", "as": "status"},
         {"op": "readFile", "path": "{{TMP}}/counter", "as": "counter"}],
    checks=[eq("out.status", {"configured": True, "source": "models_json_command"}), eq("out.counter", "0")],
    original=['expect(registry.getProviderAuthStatus("custom-provider")).toEqual({',
              'source: "models_json_command",', 'expect(readFileSync(counterFile, "utf-8")).toBe("0");'])

add(1950, "environment variables are not cached (changes are picked up)",
    models={"custom-provider": provider_with_key("$TEST_API_KEY_CACHE_TEST_98765")},
    env={"TEST_API_KEY_CACHE_TEST_98765": "first-value"},
    ops=[{"op": "getApiKeyForProvider", "provider": "custom-provider", "as": "key1"},
         {"op": "setEnv", "name": "TEST_API_KEY_CACHE_TEST_98765", "value": "second-value"},
         {"op": "getApiKeyForProvider", "provider": "custom-provider", "as": "key2"},
         {"op": "deleteEnv", "name": "TEST_API_KEY_CACHE_TEST_98765"},
         {"op": "getApiKeyForProvider", "provider": "custom-provider", "as": "afterDelete"}],
    checks=[eq("out.key1", "first-value"), eq("out.key2", "second-value"), undefined("out.afterDelete")],
    original=['expect(key1).toBe("first-value");', 'expect(key2).toBe("second-value");'])

add(1979, "getAvailable does not execute command-backed apiKey resolution",
    models={"custom-provider": provider_with_key(COUNTER_COMMAND)}, files={"counter": "0"},
    ops=[{"op": "getAvailable", "as": "available"},
         {"op": "readFile", "path": "{{TMP}}/counter", "as": "counter"}],
    checks=[some("out.available", {"provider": "custom-provider"}), eq("out.counter", "0")],
    original=['expect(available.some((m) => m.provider === "custom-provider")).toBe(true);',
              'expect(count).toBe(0);'])

add(1997, "getAvailable filters GitHub Copilot OAuth models to account picker availability",
    auth={"github-copilot": {"type": "oauth", "refresh": "github-access-token",
          "access": "tid=test;exp=9999999999;proxy-ep=proxy.individual.githubcopilot.com;",
          "expires": 4102444800000, "availableModelIds": ["claude-fable-5"]}},
    ops=[{"op": "getAvailable", "provider": "github-copilot", "as": "available"}],
    checks=[ids("out.available", ["claude-fable-5"])],
    original=['registry\n\t\t\t\t\t\t.getAvailable()\n\t\t\t\t\t\t.filter((m) => m.provider === "github-copilot")\n\t\t\t\t\t\t.map((m) => m.id),\n\t\t\t\t).toEqual([copilotModel.id]);'])

add(2019, "getApiKeyAndHeaders resolves authHeader on every request",
    models={"custom-provider": {**provider_with_key('!sh -c \'cat "{{TMP}}/token"\''), "authHeader": True}},
    files={"token": "token-1"},
    ops=[{"op": "find", "provider": "custom-provider", "id": "test-model", "as": "model"},
         {"op": "getApiKeyAndHeaders", "provider": "custom-provider", "id": "test-model", "as": "auth1"},
         {"op": "writeFile", "path": "{{TMP}}/token", "content": "token-2"},
         {"op": "getApiKeyAndHeaders", "provider": "custom-provider", "id": "test-model", "as": "auth2"}],
    checks=[defined("out.model"),
            eq("out.auth1", {"ok": True, "apiKey": "token-1", "headers": {"Authorization": "Bearer token-1"}}),
            eq("out.auth2", {"ok": True, "apiKey": "token-2", "headers": {"Authorization": "Bearer token-2"}})],
    original=['expect(auth1).toEqual({', 'apiKey: "token-1",', 'headers: { Authorization: "Bearer token-1" },',
              'expect(auth2).toEqual({', 'apiKey: "token-2",', 'headers: { Authorization: "Bearer token-2" },'])

add(2052, "getApiKeyAndHeaders resolves configured auth exactly once",
    models={"custom-provider": {**provider_with_key(
        '!sh -c \'count=$(cat "{{TMP}}/counter"); count=$((count + 1)); echo "$count" > "{{TMP}}/counter"; echo "token-$count"\''),
        "authHeader": True}}, files={"counter": "0"},
    ops=[{"op": "getApiKeyAndHeaders", "provider": "custom-provider", "id": "test-model", "as": "auth"},
         {"op": "readFile", "path": "{{TMP}}/counter", "as": "counter"}],
    checks=[eq("out.auth", {"ok": True, "apiKey": "token-1", "headers": {"Authorization": "Bearer token-1"}}),
            eq("out.counter", "1")],
    original=['expect(auth).toEqual({', 'apiKey: "token-1",', 'headers: { Authorization: "Bearer token-1" },',
              'expect(readFileSync(counterFile, "utf-8").trim()).toBe("1");'])

add(2076, "stored credentials bypass lower-priority configured auth commands",
    models={"custom-provider": provider_with_key('!sh -c \'echo 1 > "{{TMP}}/counter"; echo fallback-key\'')},
    auth={"custom-provider": {"type": "api_key", "key": "stored-key"}}, files={"counter": "0"},
    ops=[{"op": "getApiKeyAndHeaders", "provider": "custom-provider", "id": "test-model", "as": "auth"},
         {"op": "readFile", "path": "{{TMP}}/counter", "as": "counter"}],
    checks=[match("out.auth", {"ok": True, "apiKey": "stored-key"}), eq("out.counter", "0")],
    original=['expect(auth).toMatchObject({ ok: true, apiKey: "stored-key" });',
              'expect(readFileSync(counterFile, "utf-8").trim()).toBe("0");'])

add(2092, "getApiKeyAndHeaders preserves the legacy missing-key authHeader error",
    models={"custom-provider": {"baseUrl": "https://example.test/v1", "api": "openai-completions",
                                "authHeader": True, "models": [{"id": "test-model"}]}},
    ops=[{"op": "getApiKeyAndHeaders", "provider": "custom-provider", "id": "test-model", "as": "auth"}],
    checks=[eq("out.auth", {"ok": False, "error": 'No API key found for "custom-provider"'})],
    original=['expect(auth).toEqual({ ok: false, error: \'No API key found for "custom-provider"\' });'])

add(2108, "getApiKeyAndHeaders returns an error for failed authHeader resolution",
    models={"custom-provider": {**provider_with_key("!exit 1"), "authHeader": True}},
    ops=[{"op": "find", "provider": "custom-provider", "id": "test-model", "as": "model"},
         {"op": "getApiKeyAndHeaders", "provider": "custom-provider", "id": "test-model", "as": "auth"}],
    checks=[defined("out.model"), eq("out.auth.ok", False),
            contains("out.auth.error", 'Failed to resolve API key for provider "custom-provider"')],
    original=['expect(model).toBeDefined();', 'expect(auth.ok).toBe(false);',
              'expect(auth.error).toContain(\'Failed to resolve API key for provider "custom-provider"\');'])

# ---------------------------------------------------------------------------
# runner

def normalize_space(text: str) -> str:
    return re.sub(r"\s+", " ", text).strip()


def upstream_bodies(path: Path):
    text = path.read_text()
    matches = list(re.finditer(r'^\s*test\("((?:[^"\\]|\\.)*)"', text, re.M))
    result = {}
    for index, match in enumerate(matches):
        end = matches[index + 1].start() if index + 1 < len(matches) else len(text)
        result[match.start()] = (json.loads(f'"{match.group(1)}"'), text[match.start():end], match.start(1))
    return result


def audit_cases(upstream: Path):
    path = upstream / "packages/coding-agent/test/model-registry.test.ts"
    bodies = upstream_bodies(path)
    by_line = {}
    for (offset, (title, body, title_offset)) in bodies.items():
        line = path.read_text()[:title_offset].count("\n") + 1
        by_line[line] = (title, body)
    problems = []
    if len(CASES) != 87:
        problems.append(f"case table has {len(CASES)} entries, expected 87")
    seen = set()
    for case in CASES:
        line = case["line"]
        if line in seen:
            problems.append(f"duplicate line {line}")
        seen.add(line)
        entry = by_line.get(line)
        if entry is None:
            problems.append(f"line {line}: no upstream test starts there")
            continue
        title, body = entry
        if title != case["title"]:
            problems.append(f"line {line}: title mismatch: {case['title']!r} != {title!r}")
        normalized_body = normalize_space(body)
        for snippet in case["original"]:
            if normalize_space(snippet) not in normalized_body:
                problems.append(f"line {line}: original assertion not found: {snippet!r}")
    missing = sorted(set(by_line) - seen)
    if missing:
        problems.append(f"upstream tests without a case: lines {missing}")
    return problems


def get_path(value, path: str):
    if path.startswith("out."):
        path = path[4:]
    current = value
    for part in path.split("."):
        if isinstance(current, dict):
            if part not in current:
                return MISSING
            current = current[part]
        elif isinstance(current, list) and part.isdigit():
            index = int(part)
            if index >= len(current):
                return MISSING
            current = current[index]
        else:
            return MISSING
    return current


def subset_match(actual, expected):
    if isinstance(expected, dict):
        if not isinstance(actual, dict):
            return False
        return all(key in actual and subset_match(actual[key], value) for key, value in expected.items())
    if isinstance(expected, list):
        return actual == expected
    return actual == expected


def evaluate(check, out):
    path = check["path"]
    actual = get_path(out, path)
    if "equals" in check:
        return actual is not MISSING and actual == check["equals"]
    if "not_equals" in check:
        return actual is not MISSING and actual != check["not_equals"]
    if check.get("defined"):
        return actual is not MISSING and actual is not None
    if check.get("undefined"):
        return actual is MISSING or actual is None
    if "gt" in check:
        value = len(actual) if isinstance(actual, (list, str, dict)) else actual
        return actual is not MISSING and actual is not None and value > check["gt"]
    if "gte" in check:
        value = len(actual) if isinstance(actual, (list, str, dict)) else actual
        return actual is not MISSING and actual is not None and value >= check["gte"]
    if "contains" in check:
        return isinstance(actual, str) and check["contains"] in actual
    if "length" in check:
        return isinstance(actual, (list, str, dict)) and len(actual) == check["length"]
    if "ids" in check:
        return isinstance(actual, list) and [item.get("id") for item in actual if isinstance(item, dict)] == check["ids"]
    if "some" in check:
        return isinstance(actual, list) and any(subset_match(item, check["some"]) for item in actual)
    if "id_contains" in check:
        return isinstance(actual, list) and any(check["id_contains"] in str(item.get("id", "")) for item in actual)
    if "none" in check:
        return isinstance(actual, list) and not any(subset_match(item, check["none"]) for item in actual)
    if "every" in check:
        return isinstance(actual, list) and all(subset_match(item, check["every"]) for item in actual)
    if "every_contains" in check:
        field, substring = check["every_contains"]
        return isinstance(actual, list) and all(
            isinstance(item, dict) and substring in str(item.get(field, "")) for item in actual)
    if "match" in check:
        return actual is not MISSING and subset_match(actual, check["match"])
    if "id_count" in check:
        model_id, count = check["id_count"]
        return isinstance(actual, list) and sum(1 for item in actual if item.get("id") == model_id) == count
    if "where" in check:
        model_id = check["where"]["id"]
        items = [item for item in actual if isinstance(item, dict) and item.get("id") == model_id] if isinstance(actual, list) else []
        if not items:
            return False
        item = items[0]
        if "equals" in check["where"]:
            return subset_match(item, check["where"]["equals"])
        if "not_equals" in check["where"]:
            return all(not subset_match(item, {key: value}) for key, value in check["where"]["not_equals"].items())
        if "undefined" in check["where"]:
            return check["where"]["undefined"] not in item
        return False
    raise ValueError(f"unknown check {check!r}")


def first_failure(checks, out):
    for check in checks:
        if not evaluate(check, out):
            return check, get_path(out, check["path"])
    return None, None


def substitute(value, tmp: Path, base_url: str | None = None):
    if isinstance(value, str):
        value = value.replace("{{TMP}}", str(tmp))
        return value.replace("{{BASE_URL}}", base_url or "")
    if isinstance(value, list):
        return [substitute(item, tmp, base_url) for item in value]
    if isinstance(value, dict):
        return {key: substitute(item, tmp, base_url) for key, item in value.items()}
    return value


def clean_environment(tmp: Path, case):
    env = {}
    for key, value in os.environ.items():
        if key in {"HOME", "XDG_CONFIG_HOME"} or key.startswith("PI_"):
            continue
        if re.search(r"(API_KEY|_TOKEN|ACCESS_KEY|SECRET|BASE_URL)", key):
            continue
        env[key] = value
    home = tmp / "home"
    (home / ".config").mkdir(parents=True, exist_ok=True)
    env.update({
        "HOME": str(home),
        "XDG_CONFIG_HOME": str(home / ".config"),
        "PI_CODING_AGENT_DIR": str(tmp / "agent"),
        "PI_OFFLINE": "1",
        "PI_SKIP_VERSION_CHECK": "1",
        "NO_COLOR": "1",
        "TERM": "dumb",
    })
    env.update({key: str(value) for key, value in case["env"].items()})
    for key in case["unset"]:
        env.pop(key, None)
    return env


def write_case_files(case, tmp: Path):
    for relative, content in case["files"].items():
        target = tmp / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(content)


class Loopback:
    """Capture one provider request and answer with a minimal SSE stream."""

    def __init__(self):
        self.requests = []
        owner = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *_args):
                pass

            def do_POST(self):
                length = int(self.headers.get("content-length", "0"))
                body = self.rfile.read(length).decode("utf-8", "replace")
                owner.requests.append({
                    "url": f"http://127.0.0.1:{owner.port}{self.path}",
                    "path": self.path,
                    "method": "POST",
                    "headers": {name.lower(): value for name, value in self.headers.items()},
                    "body": body,
                })
                payload = SSE["anthropic-messages"] if "/messages" in self.path else SSE["openai-completions"]
                data = payload.encode()
                self.send_response(200)
                self.send_header("content-type", "text/event-stream")
                self.send_header("content-length", str(len(data)))
                self.send_header("connection", "close")
                self.end_headers()
                self.wfile.write(data)

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.port = self.server.server_address[1]
        self.url = f"http://127.0.0.1:{self.port}"
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *_exc):
        self.server.shutdown()
        self.server.server_close()


def run_host(binary: Path, case, ops, tmp: Path, tag: str, timeout: int, base_url: str | None = None):
    agent = tmp / "agent"
    agent.mkdir(parents=True, exist_ok=True)
    (tmp / "work").mkdir(parents=True, exist_ok=True)
    if case["models"] is not None:
        (agent / "models.json").write_text(json.dumps({"providers": substitute(case["models"], tmp, base_url)}))
    if case["auth"] is not None:
        (agent / "auth.json").write_text(json.dumps(substitute(case["auth"], tmp, base_url)))
    spec = tmp / f"{tag}-spec.json"
    log = tmp / f"{tag}.log"
    spec.write_text(json.dumps({"ops": substitute(ops, tmp, base_url)}))
    if log.exists():
        log.unlink()
    env = clean_environment(tmp, case)
    env["PI_MODEL_CASE_FILE"] = str(spec)
    env["PI_MODEL_LOG"] = str(log)
    argv = [str(binary), "--mode", "rpc", "--offline", "--no-session", "--model",
            "anthropic/claude-sonnet-4", "-e", str(EXTENSION)]
    started = time.time()
    try:
        proc = subprocess.Popen(argv, cwd=tmp / "work", env=env, stdin=subprocess.PIPE,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        stdout, stderr = proc.communicate('{"type":"prompt","id":"1","message":"/probe"}\n', timeout=timeout)
    except subprocess.TimeoutExpired:
        proc.kill()
        stdout, stderr = proc.communicate()
        return {"ok": False, "error": f"host timed out after {timeout}s", "stdout": stdout, "stderr": stderr,
                "seconds": time.time() - started}
    records = []
    if log.exists():
        for line in log.read_text().splitlines():
            try:
                records.append(json.loads(line))
            except json.JSONDecodeError:
                records.append({"op": "invalid", "line": line})
    result = next((record for record in records if record.get("op") == "result"), None)
    error = next((record for record in records if record.get("op") == "error"), None)
    done = any(record.get("op") == "case_done" for record in records)
    evidence = {
        "exit": proc.returncode,
        "done": done,
        "stdout": stdout[-2000:],
        "stderr": stderr[-4000:],
        "log": records[-6:],
    }
    if not done:
        return {"ok": False, "error": "extension did not finish", "stdout": stdout, "stderr": stderr,
                "evidence": evidence, "seconds": time.time() - started}
    if error:
        return {"ok": False, "error": error.get("error", "extension error"), "stack": error.get("stack"),
                "stdout": stdout, "stderr": stderr, "evidence": evidence, "seconds": time.time() - started}
    return {"ok": True, "out": result.get("out", {}) if result else {}, "stdout": stdout, "stderr": stderr,
            "evidence": evidence, "seconds": time.time() - started}


def run_case(binary: Path, case, timeout: int, keep: bool):
    tmp = Path(tempfile.mkdtemp(prefix=f"pi-mr-{case['line']}-"))
    try:
        server = Loopback() if case["loopback"] else None
        base_url = None
        if server:
            server.thread.start()
            base_url = server.url
        try:
            write_case_files(case, tmp)
            if case["runs"]:
                out = {}
                runs = []
                for index, ops in enumerate(case["runs"], 1):
                    run = run_host(binary, case, ops, tmp, f"run{index}", timeout, base_url)
                    runs.append(run)
                    if not run["ok"]:
                        return run
                    out[f"run{index}"] = run["out"]
                counter = tmp / "counter"
                if counter.exists():
                    out["counter"] = counter.read_text().strip()
                return {"ok": True, "out": out, "runs": runs, "checks": substitute(case["checks"], tmp, base_url)}
            run = run_host(binary, case, case["ops"], tmp, "run", timeout, base_url)
            if server and run["ok"] and server.requests:
                request = run["out"].get("request")
                if isinstance(request, dict):
                    request["requests"] = server.requests
            if run["ok"]:
                run["checks"] = substitute(case["checks"], tmp, base_url)
                counter = tmp / "counter"
                if counter.exists() and "counter" not in run["out"]:
                    run["out"]["counter"] = counter.read_text().strip()
            return run
        finally:
            if server:
                server.server.shutdown()
                server.server.server_close()
    finally:
        if not keep:
            shutil.rmtree(tmp, ignore_errors=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pi", type=Path, default=Path("/tmp/pi-v100-darwin-reference/pi/pi"))
    parser.add_argument("--rust", type=Path, default=REPO / "target/debug/pi-port")
    parser.add_argument("--upstream", type=Path, default=Path("/tmp/pi-v100-tag-current"))
    parser.add_argument("--report-json", type=Path, help="write observed case dispositions to this path")
    parser.add_argument("--case", help="only cases whose title contains this text")
    parser.add_argument("--line", type=int, action="append", help="only this upstream line")
    parser.add_argument("--audit", action="store_true", help="only audit the case table against upstream")
    hosts = parser.add_mutually_exclusive_group()
    hosts.add_argument("--official-only", action="store_true")
    hosts.add_argument("--rust-only", action="store_true")
    parser.add_argument("--jobs", type=int, default=3, help="concurrent isolated case pairs")
    parser.add_argument("--timeout", type=int, default=90)
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    if args.jobs < 1:
        parser.error("--jobs must be positive")

    tracked_report = HERE.parent / "upstream-suites/S8d8833bcc0.json"
    if args.report_json and args.report_json.resolve() == tracked_report.resolve():
        if args.case or args.line or args.official_only or args.rust_only:
            parser.error("the tracked report requires all cases on both hosts")

    problems = audit_cases(args.upstream)
    if problems:
        print("case audit failed:")
        for problem in problems:
            print(f"  {problem}")
        return 2
    if args.audit:
        print(f"audit ok: {len(CASES)} cases, all titles and original assertions matched")
        return 0

    selected = CASES
    if args.case:
        selected = [case for case in selected if args.case.lower() in case["title"].lower()]
    if args.line:
        wanted = set(args.line)
        selected = [case for case in selected if case["line"] in wanted]
    if not selected:
        print("no cases selected")
        return 2

    started = time.time()
    def compare(case):
        official = None if args.rust_only else run_case(args.pi, case, args.timeout, args.keep)
        rust = None if args.official_only else run_case(args.rust, case, args.timeout, args.keep)
        status = "verified"
        reason = None
        details = {}
        if official is not None and not official["ok"]:
            status = "blocked"
            reason = f"official host: {official.get('error')}"
            details["official"] = official.get("evidence", official)
        else:
            if official is not None:
                check, actual = first_failure(official["checks"], official["out"])
                if check is not None:
                    status = "blocked"
                    reason = f"official expectation failed: {check} (actual {actual!r})"
                    details["official_out"] = official["out"]
        if rust is not None and status == "verified":
            if not rust["ok"]:
                status = "divergent"
                reason = f"rust host: {rust.get('error')}"
                details["rust"] = rust.get("evidence", rust)
            else:
                check, actual = first_failure(rust["checks"], rust["out"])
                if check is not None:
                    status = "divergent"
                    reason = f"rust expectation failed: {check} (actual {actual!r})"
                    details["rust_out"] = rust["out"]
                    if official is not None:
                        details["official_out"] = official["out"]
        if status == "verified" and case["kind"] == "adapt":
            reason = case["reason"] or "public SDK setup adapted; original assertions remain the checks"
        if status == "verified" and case["kind"] not in ("public", "adapt"):
            status = case["kind"]
        if status == "divergent" and case["gap"]:
            reason = f"{reason} -- {case['gap']}"
        if status == "verified" and (args.rust_only or args.official_only):
            status = "passed-rust-only" if args.rust_only else "passed-official-only"
        return {
            "line": case["line"],
            "title": case["title"],
            "status": status,
            "evidence": "tests/reference/model-registry-public-suite.py::run_case",
            **({"reason": reason} if reason else {}),
            **({"details": details} if details else {}),
        }

    results = []
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        for row in pool.map(compare, selected):
            results.append(row)
            reason = row.get("reason")
            print(f"{row['status'].upper():18} {row['line']:>4} {row['title']}" +
                  (f" -- {reason}" if reason else ""), flush=True)

    seconds = round(time.time() - started, 3)
    summary = {}
    for result in results:
        summary[result["status"]] = summary.get(result["status"], 0) + 1
    report = {
        "suite": "packages/coding-agent/test/model-registry.test.ts",
        "pin": "a13d35a742c6ef8462812a28fbe1d8c8b7431c32",
        "argv": ["{python}", "tests/reference/model-registry-public-suite.py", "--pi", "{pi}", "--rust", "{rust}",
                 "--upstream", "{upstream}"],
        "command": ("{python} tests/reference/model-registry-public-suite.py --pi {pi} --rust {rust} "
                    "--upstream {upstream}"),
        "seconds": seconds,
        "cases": results,
        "generated_cases": [],
        "summary": summary,
    }
    if args.report_json:
        args.report_json.parent.mkdir(parents=True, exist_ok=True)
        args.report_json.write_text(json.dumps(report, indent=2) + "\n")
    print(f"\nsummary: {summary}")
    if args.report_json:
        print(f"report: {args.report_json}")
    return int(any(row["status"] not in ("verified", "verified-adapted", "passed-rust-only", "passed-official-only") for row in results))


if __name__ == "__main__":
    sys.exit(main())
