#!/usr/bin/env python3
"""Differential evidence for packages/coding-agent/test/suite/agent-session-boundaries.test.ts.

Each case from the pinned upstream suite is driven through RPC on the official
Pi 1.0.0 binary and on the Rust port with the same extension fixture.  The
fixture registers a scripted provider (the same response model the upstream
faux provider uses) plus the hooks the upstream test installs.  Assertions are
the upstream test assertions expressed against observable RPC state: provider
requests, session entries, projected messages, lifecycle events and stats.
"""

from __future__ import annotations

import argparse
import json
import os
import queue
import select
import subprocess
import sys
import tempfile
import time
from pathlib import Path

PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/coding-agent/test/suite/agent-session-boundaries.test.ts"

PROVIDER_JS = r'''
import { createAssistantMessageEventStream } from "@earendil-works/pi-ai";
import { appendFileSync } from "node:fs";

const LOG = process.env.BOUNDARY_LOG;
const rec = (row) => appendFileSync(LOG, JSON.stringify(row) + "\n");
const STEPS = JSON.parse(process.env.BOUNDARY_SCRIPT || "[]");
const MODELS = JSON.parse(process.env.BOUNDARY_MODELS || "[]");
// Upstream faux responses created before the prompt keep their setup-time
// timestamp. Scripts that need to follow a compaction request an offset.
const SCRIPT_START = Date.now();
const SCRIPT_TIMESTAMPS = STEPS.map((_, index) => SCRIPT_START + index);
let pending = STEPS.slice();
let callCount = 0;
const promptCache = new Map();

const DEFAULT_USAGE = {
  input: 0, output: 0, cacheRead: 0, cacheWrite: 0, totalTokens: 0,
  cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, total: 0 },
};
const clone = (value) => JSON.parse(JSON.stringify(value));
const estimateTokens = (text) => Math.ceil(text.length / 4);

function contentText(content) {
  if (typeof content === "string") return content;
  return content.filter((block) => block.type === "text").map((block) => block.text).join("\n");
}
function systemText(message) {
  const parts = [contentText(message.content)];
  for (const text of Object.values(message.sections ?? {})) {
    if (text !== null) parts.push(text);
  }
  return parts.filter((part) => part.length > 0).join("\n\n");
}
function contentToText(content) {
  if (typeof content === "string") return content;
  return content.map((block) => block.type === "text" ? block.text
    : `[image:${block.mimeType}:${block.data.length}]`).join("\n");
}
function assistantContentToText(content) {
  if (typeof content === "string") return content;
  return content.map((block) => {
    if (block.type === "text") return block.text;
    if (block.type === "thinking") return block.thinking;
    return `${block.name}:${JSON.stringify(block.arguments)}`;
  }).join("\n");
}
function toolResultToText(message) {
  if (typeof message.content === "string") return [message.toolName, message.content].join("\n");
  return [message.toolName, ...message.content.map((block) => contentToText([block]))].join("\n");
}
function messageToText(message) {
  if (message.role === "system") {
    return [systemText(message),
      ...(message.toolsRemoved?.map((tool) => `tool-:${JSON.stringify(tool)}`) ?? []),
      ...(message.toolsAdded?.map((tool) => `tool+:${JSON.stringify(tool)}`) ?? [])]
      .filter((part) => part.length > 0).join("\n");
  }
  if (message.role === "user") return contentToText(message.content);
  if (message.role === "assistant") return assistantContentToText(message.content);
  if (message.role === "custom") return `custom:${message.customType}:${contentToText(message.content)}`;
  return toolResultToText(message);
}
function serializeContext(context) {
  return context.messages.map((message) => `${message.role}:${messageToText(message)}`).join("\n\n");
}
function messageText(message) {
  const content = message.content;
  if (typeof content === "string") return content;
  return contentText(content ?? []);
}
function commonPrefixLength(a, b) {
  const length = Math.min(a.length, b.length);
  let index = 0;
  while (index < length && a[index] === b[index]) index++;
  return index;
}
function withUsageEstimate(message, context, options) {
  const promptText = serializeContext(context);
  const promptTokens = estimateTokens(promptText);
  const outputTokens = estimateTokens(assistantContentToText(message.content));
  let input = promptTokens;
  let cacheRead = 0;
  let cacheWrite = 0;
  const sessionId = options?.sessionId;
  if (sessionId && options?.cacheRetention !== "none") {
    const previousPrompt = promptCache.get(sessionId);
    if (previousPrompt) {
      const cachedChars = commonPrefixLength(previousPrompt, promptText);
      cacheRead = estimateTokens(previousPrompt.slice(0, cachedChars));
      cacheWrite = estimateTokens(promptText.slice(cachedChars));
      input = Math.max(0, promptTokens - cacheRead);
    } else {
      cacheWrite = promptTokens;
    }
    promptCache.set(sessionId, promptText);
  }
  return { ...message, usage: {
    input, output: outputTokens, cacheRead, cacheWrite,
    totalTokens: input + outputTokens + cacheRead + cacheWrite,
    cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, total: 0 },
  } };
}

function buildMessage(spec, model, timestamp = Date.now()) {
  const content = (spec.blocks ?? [{ type: "text", text: spec.text ?? "" }]).map(clone);
  return {
    role: "assistant",
    content,
    api: "faux",
    provider: "faux",
    model: model.id,
    usage: clone(DEFAULT_USAGE),
    stopReason: spec.stopReason ?? "stop",
    ...(spec.errorMessage === undefined ? {} : { errorMessage: spec.errorMessage }),
    timestamp,
  };
}

function streamWithDeltas(stream, message) {
  const partial = { ...message, content: [], stopReason: "pending" };
  stream.push({ type: "start", partial: clone(partial) });
  for (let index = 0; index < message.content.length; index++) {
    const block = message.content[index];
    if (block.type === "thinking") {
      partial.content = [...partial.content, { type: "thinking", thinking: "" }];
      stream.push({ type: "thinking_start", contentIndex: index, partial: clone(partial) });
      partial.content[index].thinking = block.thinking;
      stream.push({ type: "thinking_delta", contentIndex: index, delta: block.thinking, partial: clone(partial) });
      stream.push({ type: "thinking_end", contentIndex: index, content: block.thinking, partial: clone(partial) });
      continue;
    }
    if (block.type === "text") {
      partial.content = [...partial.content, { type: "text", text: "" }];
      stream.push({ type: "text_start", contentIndex: index, partial: clone(partial) });
      partial.content[index].text = block.text;
      stream.push({ type: "text_delta", contentIndex: index, delta: block.text, partial: clone(partial) });
      stream.push({ type: "text_end", contentIndex: index, content: block.text, partial: clone(partial) });
      continue;
    }
    partial.content = [...partial.content, { type: "toolCall", id: block.id, name: block.name, arguments: {} }];
    stream.push({ type: "toolcall_start", contentIndex: index, partial: clone(partial) });
    const delta = JSON.stringify(block.arguments);
    stream.push({ type: "toolcall_delta", contentIndex: index, delta, partial: clone(partial) });
    partial.content[index].arguments = clone(block.arguments);
    stream.push({ type: "toolcall_end", contentIndex: index, toolCall: clone(block), partial: clone(partial) });
  }
  if (message.stopReason === "error" || message.stopReason === "aborted") {
    stream.push({ type: "error", reason: message.stopReason, error: message });
    stream.end(message);
    return;
  }
  stream.push({ type: "done", reason: message.stopReason, message });
  stream.end(message);
}

const streamSimple = (model, context, options) => {
  const step = pending.shift();
  const stepIndex = callCount;
  callCount += 1;
  rec({
    op: "stream",
    index: callCount,
    prompt: serializeContext(context),
    messages: context.messages,
    model: { id: model.id, contextWindow: model.contextWindow, maxTokens: model.maxTokens },
    options: { sessionId: options?.sessionId, cacheRetention: options?.cacheRetention },
  });
  const stream = createAssistantMessageEventStream();
  queueMicrotask(() => {
    let message = step
      ? buildMessage(
          step,
          model,
          step.timestampOffset === undefined
            ? SCRIPT_TIMESTAMPS[stepIndex]
            : Date.now() + step.timestampOffset,
        )
      : buildMessage({ stopReason: "error", errorMessage: "No more faux responses queued" }, model);
    message = withUsageEstimate(message, context, options);
    streamWithDeltas(stream, message);
  });
  return stream;
};

export default function (pi) {
  pi.registerProvider("faux", {
    api: "faux",
    baseUrl: "http://localhost:0",
    apiKey: "faux-key",
    models: MODELS,
    streamSimple,
  });

  pi.on("agent_start", () => rec({ op: "agent_start" }));
  pi.on("agent_end", (event) => rec({
    op: "agent_end",
    willRetry: event.willRetry,
    texts: (event.messages ?? []).map(messageText),
  }));
  pi.on("turn_end", (event, ctx) => rec({
    op: "turn_end",
    outcome: event.outcome,
    messageEntryId: event.messageEntryId,
    toolResultEntryIds: event.toolResultEntryIds,
    stopReason: ctx.sessionManager.getEntry(event.messageEntryId)?.message?.stopReason,
  }));
  pi.on("compaction_start", (event) => rec({ op: "compaction_start", reason: event.reason }));
  pi.on("compaction_end", (event) => rec({ op: "compaction_end", reason: event.reason, aborted: event.aborted, result: event.result ?? null }));
  pi.on("auto_retry_start", (event) => rec({ op: "auto_retry_start", attempt: event.attempt, errorMessage: event.errorMessage }));
  pi.on("auto_retry_end", (event) => rec({ op: "auto_retry_end", success: event.success, attempt: event.attempt, finalError: event.finalError }));
  pi.on("agent_settled", (_event, ctx) => rec({
    op: "settled",
    idle: ctx.isIdle(),
    pending: ctx.hasPendingMessages(),
    usage: ctx.getContextUsage() ?? null,
    projectionTexts: ctx.sessionManager.buildSessionProjection().messages.map(messageText),
  }));

  // __HOOKS__
}
'''


def iso(offset_seconds: float) -> str:
    import datetime

    base = datetime.datetime(2026, 1, 1, tzinfo=datetime.timezone.utc)
    return (base + datetime.timedelta(seconds=offset_seconds)).isoformat().replace("+00:00", "Z")


def usage(input_tokens: int = 0, output: int = 0, total: int | None = None) -> dict:
    total = input_tokens + output if total is None else total
    return {
        "input": input_tokens,
        "output": output,
        "cacheRead": 0,
        "cacheWrite": 0,
        "totalTokens": total,
        "cost": {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0, "total": 0},
    }


def msg_entry(entry_id: str, parent_id: str | None, role: str, content, ts: int) -> dict:
    return {
        "type": "message",
        "id": entry_id,
        "parentId": parent_id,
        "timestamp": iso(ts / 1000.0),
        "message": {"role": role, "content": content, "timestamp": ts},
    }


def assistant_entry(entry_id: str, parent_id: str | None, text: str, ts: int,
                    usage_obj: dict | None = None, stop: str = "stop") -> dict:
    message = {
        "role": "assistant",
        "content": [] if text == "" else [{"type": "text", "text": text}],
        "api": "faux",
        "provider": "faux",
        "model": "faux-1",
        "usage": usage_obj or usage(),
        "stopReason": stop,
        "timestamp": ts,
    }
    return {"type": "message", "id": entry_id, "parentId": parent_id,
            "timestamp": iso(ts / 1000.0), "message": message}


def compaction_entry(entry_id: str, parent_id: str | None, summary: str, first_kept: str,
                     tokens_before: int, ts: int) -> dict:
    return {
        "type": "compaction",
        "id": entry_id,
        "parentId": parent_id,
        "timestamp": iso(ts / 1000.0),
        "summary": summary,
        "firstKeptEntryId": first_kept,
        "tokensBefore": tokens_before,
    }


def context_edit_entry(entry_id: str, parent_id: str | None, target: str, replacement, ts: int) -> dict:
    return {
        "type": "context_edit",
        "id": entry_id,
        "parentId": parent_id,
        "timestamp": iso(ts / 1000.0),
        "targetId": target,
        "replacement": replacement,
    }


def text_blocks(text: str):
    return [{"type": "text", "text": text}]


class Case:
    def __init__(self, line: int, title: str, *, scripts, hooks="", model=None, settings=None,
                 seed_entries=None, prompt=None, generated=False, check=None, blocked_reason=None,
                 note=None):
        self.line = line
        self.title = title
        self.scripts = scripts
        self.hooks = hooks
        self.model = model or {"id": "faux-1", "contextWindow": 128000, "maxTokens": 16384}
        self.settings = settings
        self.seed_entries = seed_entries
        self.prompt = prompt
        self.generated = generated
        self.check = check or (lambda obs: [])
        self.blocked_reason = blocked_reason
        self.note = note


def streams(obs):
    return [row for row in obs["log"] if row.get("op") == "stream"]


def logops(obs, op):
    return [row for row in obs["log"] if row.get("op") == op]


def events(obs, kind=None):
    return [e for e in obs["events"] if kind is None or e.get("type") == kind]


def types(obs):
    return [e.get("type") for e in obs["events"]]


def entries(obs):
    return obs["entries"]


def entry_types(obs):
    return [e.get("type") for e in entries(obs)]


def messages(obs):
    return obs["messages"]


def projection_texts(obs):
    return [message_text(m) for m in messages(obs)]


def message_text(message) -> str:
    content = message.get("content")
    if isinstance(content, str):
        return content
    if not isinstance(content, list):
        return ""
    parts = []
    for block in content:
        if block.get("type") == "text":
            parts.append(block.get("text", ""))
    return "\n".join(parts)


def request_prompt(obs, index):
    return streams(obs)[index]["prompt"]


def calls(obs):
    return len(streams(obs))


def assistant_entries(obs):
    return [e for e in entries(obs)
            if e.get("type") == "message" and e.get("message", {}).get("role") == "assistant"]


def context_edits(obs):
    return [e for e in entries(obs) if e.get("type") == "context_edit"]


def custom_entries(obs, custom_type):
    return [e for e in entries(obs)
            if e.get("type") in ("custom", "custom_message") and e.get("customType") == custom_type]


def compactions(obs):
    return [e for e in entries(obs) if e.get("type") == "compaction"]


def context_usage(obs):
    return (obs.get("stats") or {}).get("contextUsage")


def expect(condition, message):
    if not condition:
        raise AssertionError(message)


def expect_eq(actual, expected, message):
    if actual != expected:
        raise AssertionError(f"{message}: expected {expected!r}, got {actual!r}")


def all_text(entry) -> str:
    if entry.get("type") != "message":
        return ""
    return message_text(entry["message"])


def signature(obs):
    by_id = {entry.get("id"): entry for entry in entries(obs)}
    def edit_shape(entry):
        target = by_id.get(entry.get("targetId")) or {}
        return (target.get("type"), entry.get("replacement"))
    return {
        "events": [t for t in types(obs) if t not in (
            "message_update", "message_start", "message_end", "turn_start",
            "session_info_changed")],
        "calls": calls(obs),
        "request_user_texts": [
            [message_text(m) for m in row["messages"] if m.get("role") == "user"]
            for row in streams(obs)
        ],
        "assistant_texts": [all_text(e) for e in assistant_entries(obs)],
        "assistant_stops": [e["message"].get("stopReason") for e in assistant_entries(obs)],
        "entry_types": entry_types(obs),
        "customs": [(e.get("type"), e.get("customType")) for e in entries(obs)
                    if e.get("type") in ("custom", "custom_message")],
        "compaction_summaries": [e.get("summary") for e in compactions(obs)],
        "edits": [edit_shape(e) for e in context_edits(obs)],
        "projection_texts": projection_texts(obs),
        "usage_null": (context_usage(obs) or {}).get("tokens") is None,
        "pending": (obs.get("state") or {}).get("pendingMessageCount"),
        "turn_outcomes": [row.get("outcome") for row in logops(obs, "turn_end")],
        "settled_idle": [row.get("idle") for row in logops(obs, "settled")],
    }


# ---------------------------------------------------------------- cases


def turn_end_user_edit_hook(instruction: str) -> str:
    return f'''
  let handled = false;
  pi.on("turn_end", (event, ctx) => {{
    if (handled) return;
    handled = true;
    const user = [...ctx.sessionManager.getBranch()].reverse()
      .find((entry) => entry.type === "message" && entry.message.role === "user");
    if (!user) throw new Error("missing user entry");
    return {{ entries: [
      {{ type: "context_edit", targetId: user.id, replacement: {{ content: {json.dumps(instruction)} }} }},
      {{ type: "context_edit", targetId: event.messageEntryId, replacement: null }},
      {{ type: "custom", customType: "bookkeeping", data: {{ source: "test" }} }},
    ], continue: true }};
  }});
  pi.on("session_before_compact", (event) => ({{
    compaction: {{
      summary: "older history summary",
      firstKeptEntryId: event.preparation.firstKeptEntryId,
      tokensBefore: event.preparation.tokensBefore,
    }},
  }}));
'''


def check_case_1(obs):
    expect_eq(calls(obs), 2, "provider calls")
    second = request_prompt(obs, 1)
    expect("exact handoff" in second, "continuation request carries compaction summary")
    expect("discarded prompt" not in second, "discarded prompt omitted")
    expect("discarded response" not in second, "discarded response omitted")
    found = compactions(obs)
    expect_eq(len(found), 1, "one compaction entry")
    expect_eq(found[0].get("summary"), "exact handoff", "compaction summary")
    expect_eq(found[0].get("firstKeptEntryId"), found[0].get("id"), "retain-none keeps compaction id")
    expect_eq(len(logops(obs, "turn_end")), 2, "two turn_end boundaries")
    expect_eq(len(events(obs, "agent_settled")), 1, "single settlement")


def make_case_2(kind):
    hooks = f'''
  let handled = false;
  pi.on("turn_end", () => {{
    if (handled) return;
    handled = true;
    if ({json.dumps(kind)} === "steering" || {json.dumps(kind)} === "both") pi.sendUserMessage("queued steering", {{ deliverAs: "steer" }});
    if ({json.dumps(kind)} === "follow-up" || {json.dumps(kind)} === "both") pi.sendUserMessage("queued follow-up", {{ deliverAs: "followUp" }});
    return {{ entries: [{{ type: "compaction", summary: "exact handoff", firstKeptEntryId: null }}], continue: true }};
  }});
'''

    def check(obs):
        second = request_prompt(obs, 1)
        expect("exact handoff" in second, "continuation request carries handoff")
        if kind in ("steering", "both"):
            expect("queued steering" in second, "steering scheduled into continuation")
            expect("queued follow-up" not in second, "follow-up not in first continuation")
        if kind == "follow-up":
            expect("queued follow-up" in second, "follow-up scheduled into continuation")
        if kind == "both":
            expect_eq(calls(obs), 3, "both call count")
            expect("queued follow-up" in request_prompt(obs, 2), "follow-up in second continuation")
        else:
            expect_eq(calls(obs), 2, f"{kind} call count")

    return hooks, check


def make_case_3_check():
    instruction = "EXACT-REPLACEMENT-INSTRUCTION"

    def check(obs):
        expect_eq(calls(obs), 2, "provider calls")
        expect(events(obs, "compaction_start"), "compaction started")
        expect(instruction in request_prompt(obs, 1), "boundary replacement reaches the continuation request")

    return check


def check_case_4(obs):
    expect_eq(calls(obs), 2, "provider calls")
    expect(events(obs, "compaction_start"), "compaction started")
    expect("EXACT-UNSENT-INSTRUCTION" in request_prompt(obs, 1),
           "boundary input survives threshold compaction")


def check_case_6(obs):
    expect("continue now" in request_prompt(obs, 1), "continuation request carries boundary message")
    found = custom_entries(obs, "test-continuation")
    expect_eq(len(found), 1, "custom message entry")
    expect_eq(found[0].get("display"), False, "custom message display flag")
    expect_eq(len(events(obs, "agent_start")), 2, "two agent_start events")
    expect_eq(len(events(obs, "agent_settled")), 1, "one settlement")


def check_case_7(obs):
    expect("queued after agent end" in request_prompt(obs, 1), "queued custom context reaches continuation")
    expect_eq(len(custom_entries(obs, "agent-end-context")), 1, "queued message persisted")
    contexts = logops(obs, "before_settle_context")
    expect(contexts, "pre-settlement hook observed")
    expect(all("queued after agent end" not in text for text in contexts[0].get("projectionTexts") or []),
           "queued message not yet in the pre-settlement context projection")


def check_case_8(obs):
    expect_eq(calls(obs), 3, "call count")
    expect("boundary context" in request_prompt(obs, 1), "boundary context in continuation")
    expect("queued follow-up" not in request_prompt(obs, 1), "follow-up deferred past continuation")
    expect("queued follow-up" in request_prompt(obs, 2), "follow-up consumed after continuation")


def check_case_9(obs):
    expect_eq(calls(obs), 2, "two runs")
    expect_eq(len(events(obs, "agent_start")), 2, "two agent_start events")
    expect_eq(len(events(obs, "agent_settled")), 2, "two settlements")
    first = logops(obs, "case_settled")
    expect_eq([row.get("order") for row in first], ["first", "second", "first", "second"],
              "settled handler order per settlement")
    expect(all(row.get("idle") is True for row in first), "idle during every settled handler")
    starts = logops(obs, "case_start")
    expect_eq(len(starts), 2, "two case start events")


def check_case_10(obs):
    expect_eq(calls(obs), 2, "natural tool continuation consumed two responses")
    expect_eq(len(logops(obs, "exec")), 1, "tool executed")
    stops = [e["message"].get("stopReason") for e in assistant_entries(obs)]
    expect("toolUse" in stops, "toolUse assistant persisted")


def check_case_11(obs):
    expect_eq(len(logops(obs, "turn_end")), 1, "synthetic failure turn_end count")
    expect_eq(logops(obs, "turn_end")[0].get("outcome"), "error", "synthetic failure outcome")
    expect_eq(len(custom_entries(obs, "failure-boundary")), 1, "failure boundary entry persisted")


def check_case_12(obs):
    expect_eq(events(obs, "compaction_start"), [], "no threshold compaction")
    tokens = (context_usage(obs) or {}).get("tokens")
    expect(tokens is not None and tokens < 2000, f"post-omission usage below threshold (got {tokens})")


def check_case_13(obs):
    expect_eq(events(obs, "compaction_start"), [], "no overflow compaction")
    tokens = (context_usage(obs) or {}).get("tokens")
    expect(tokens is not None and tokens < 2000, f"post-omission usage below threshold (got {tokens})")


def check_case_14(obs):
    expect_eq(events(obs, "compaction_start"), [], "no threshold compaction from stale usage")
    expect_eq(calls(obs), 1, "single provider call")


def check_case_15(obs):
    value = context_usage(obs)
    expect(value is not None, "context usage reported")
    expect_eq(value.get("tokens"), None, "retained pre-compaction usage is not post-compaction usage")


def check_case_16(obs):
    expect_eq(calls(obs), 2, "call count")
    expect("persist before continue" in request_prompt(obs, 1), "custom message in continuation request")
    expect_eq(len(custom_entries(obs, "pending-boundary")), 1, "custom message persisted")


def check_case_17(obs):
    expect_eq(calls(obs), 1, "continuation suppressed when only system context remains")
    expect_eq((obs.get("state") or {}).get("pendingMessageCount"), 1, "follow-up remains queued")


def check_case_18(obs):
    expect_eq(calls(obs), 1, "aborted draft does not continue")
    expect_eq(len(custom_entries(obs, "committed-after-abort")), 1, "draft committed after abort")
    expect_eq(len(events(obs, "agent_settled")), 1, "single settlement")


def check_case_19(obs):
    expect_eq(logops(obs, "exec"), [], "truncated tool must not execute")
    expect_eq(calls(obs), 2, "natural continuation")
    expect("may be truncated" in request_prompt(obs, 1), "truncated attempt kept in context")
    expect_eq(context_edits(obs), [], "no recovery edits for manual retry")


def check_case_20(obs):
    length_entries = [e for e in assistant_entries(obs) if e["message"].get("stopReason") == "length"]
    expect_eq(len(length_entries), 2, "two truncated responses")
    omitted = [e.get("targetId") for e in context_edits(obs)]
    for entry in length_entries:
        expect(entry["id"] in omitted, f"truncated entry {entry['id']} omitted")
    expect_eq(calls(obs), 3, "call count")


def check_case_21(obs):
    length_entries = [e for e in assistant_entries(obs) if e["message"].get("stopReason") == "length"]
    expect_eq(len(length_entries), 2, "two truncated responses")
    omitted = [e.get("targetId") for e in context_edits(obs)]
    for entry in length_entries:
        expect(entry["id"] in omitted, f"truncated entry {entry['id']} omitted")
    expect_eq(calls(obs), 4, "call count")


def check_case_22(obs):
    expect_eq(calls(obs), 2, "retry call count")
    ends = events(obs, "auto_retry_end")
    expect(ends, "auto_retry_end emitted")
    last = ends[-1]
    expect_eq(last.get("success"), False, "retry failed")
    expect_eq(last.get("attempt"), 1, "attempt number")
    expect_eq(last.get("finalError"), "invalid_api_key", "final error")


def check_case_23(obs):
    edits = [e for e in context_edits(obs) if e.get("targetId") == "a1"]
    expect(edits, "recoverable projection edit appended")
    expect_eq(edits[-1].get("replacement"), None, "last edit for source entry is an omission")
    expect(all("edited partial" not in text for text in projection_texts(obs)),
           "edited partial removed from projection")
    expect_eq(calls(obs), 1, "single provider call")


def check_case_24(obs):
    expect_eq(calls(obs), 2, "error then recovered call")
    overflows = logops(obs, "overflow")
    expect(overflows, "turn_end error carried a message entry id")
    overflow_id = overflows[0].get("id")
    edits = [e for e in context_edits(obs) if e.get("targetId") == overflow_id]
    expect(edits, "overflow entry edited")
    expect_eq(edits[-1].get("replacement"), None, "overflow entry finally omitted")


def check_case_25(obs):
    expect_eq(calls(obs), 3, "retry then follow-up call count")
    expect("queued follow-up" not in request_prompt(obs, 1), "follow-up held during retry")
    expect("queued follow-up" in request_prompt(obs, 2), "follow-up runs after successful retry")
    lifecycle = [t for t in types(obs) if t in ("agent_end", "auto_retry_start")]
    expect_eq(lifecycle[:2], ["agent_end", "auto_retry_start"], "agent_end precedes retry start")


def check_case_26(obs):
    agent_ends = events(obs, "agent_end")
    expect_eq([e.get("willRetry") for e in agent_ends], [True, False], "willRetry sequence")
    ends = events(obs, "auto_retry_end")
    expect(ends, "auto_retry_end emitted")
    expect_eq(ends[-1].get("success"), False, "retry exhausted")
    expect_eq(ends[-1].get("attempt"), 1, "attempt number")


def check_case_27(obs):
    expect_eq(calls(obs), 2, "recovery compaction failure stops the run")
    expect(context_edits(obs), "omission retained")
    expect_eq(compactions(obs), [], "no compaction entry after failed summary")
    expect(any(all_text(e) == "partial response" for e in assistant_entries(obs)),
           "truncated message retained in session")
    expect(all("partial response" not in text for text in projection_texts(obs)),
           "truncated message omitted from projection")


def build_cases():
    cases = []

    cases.append(Case(
        line=22,
        title="commits a retain-none turn_end compaction and explicitly continues once",
        scripts=[{"text": "discarded response"}, {"text": "continued from handoff"}],
        hooks='''
  let handled = false;
  pi.on("turn_end", () => {
    if (handled) return;
    handled = true;
    return {
      entries: [{ type: "compaction", summary: "exact handoff", firstKeptEntryId: null, details: { source: "test" } }],
      continue: true,
    };
  });
''',
        prompt="discarded prompt",
        check=check_case_1,
    ))

    for kind in ("steering", "follow-up", "both"):
        hooks, check = make_case_2(kind)
        cases.append(Case(
            line=71,
            title=f"preserves {kind} queue scheduling around a turn_end handoff",
            scripts=[{"text": "first"}, {"text": "second"}, {"text": "third"}],
            hooks=hooks,
            prompt="start",
            check=check,
            generated=True,
        ))

    cases.append(Case(
        line=128,
        title="keeps a boundary replacement verbatim through threshold compaction",
        scripts=[{"text": "answered original input"}, {"text": "answered replacement"}],
        hooks=turn_end_user_edit_hook("EXACT-REPLACEMENT-INSTRUCTION " * 100),
        model={"id": "faux-1", "contextWindow": 2000, "maxTokens": 100},
        settings={"compaction": {"enabled": True, "keepRecentTokens": 1, "reserveTokens": 0}},
        seed_entries=[
            msg_entry("s1", None, "user", "older input", 1000),
            assistant_entry("s2", "s1", "older answer", 2000),
        ],
        prompt="original input",
        check=make_case_3_check(),
    ))

    cases.append(Case(
        line=182,
        title="keeps boundary input verbatim through threshold compaction when metadata follows it",
        scripts=[{"text": "first"}, {"text": "second"}],
        hooks=f'''
  let handled = false;
  pi.on("turn_end", () => {{
    if (handled) return;
    handled = true;
    return {{ entries: [
      {{ type: "custom_message", customType: "next-work", content: {json.dumps("EXACT-UNSENT-INSTRUCTION " * 100)}, display: false }},
      {{ type: "custom", customType: "bookkeeping", data: {{ source: "test" }} }},
    ], continue: true }};
  }});
  pi.on("session_before_compact", (event) => ({{
    compaction: {{
      summary: "older history summary",
      firstKeptEntryId: event.preparation.firstKeptEntryId,
      tokensBefore: event.preparation.tokensBefore,
    }},
  }}));
''',
        model={"id": "faux-1", "contextWindow": 2000, "maxTokens": 100},
        settings={"compaction": {"enabled": True, "keepRecentTokens": 1, "reserveTokens": 0}},
        prompt="old input " * 500,
        check=check_case_4,
    ))

    cases.append(Case(
        line=233,
        title="refreshes canonical context before publishing boundary entry notifications",
        scripts=[{"text": "done"}],
        prompt="start",
        blocked_reason="entry_appended subscriber snapshots of session.messages are synchronous in-process state; "
                       "RPC entry notifications carry no canonical-context snapshot, so the timing cannot be "
                       "observed by either binary through the public protocol",
    ))

    cases.append(Case(
        line=269,
        title="continues from an agent_before_settle custom message before final settlement",
        scripts=[{"text": "first"}, {"text": "second"}],
        hooks='''
  let requested = false;
  pi.on("agent_before_settle", () => {
    if (requested) return;
    requested = true;
    return { entries: [{ type: "custom_message", customType: "test-continuation", content: "continue now", display: false }], continue: true };
  });
''',
        prompt="start",
        check=check_case_6,
    ))

    cases.append(Case(
        line=312,
        title="persists custom context queued by agent_end before pre-settlement continuation",
        scripts=[{"text": "first"}, {"text": "second"}],
        hooks='''
  let firstRun = true;
  let continued = false;
  pi.on("agent_end", () => {
    if (!firstRun) return;
    firstRun = false;
    pi.sendMessage({ customType: "agent-end-context", content: "queued after agent end", display: false }, { triggerTurn: false });
  });
  pi.on("agent_before_settle", (_event, ctx) => {
    if (continued) return;
    continued = true;
    rec({ op: "before_settle_context", pending: ctx.hasPendingMessages(),
          projectionTexts: ctx.sessionManager.buildSessionProjection().messages.map(messageText) });
    return { continue: true };
  });
''',
        prompt="start",
        check=check_case_7,
    ))

    cases.append(Case(
        line=354,
        title="keeps a pre-settlement follow-up deferred until the explicit continuation would stop",
        scripts=[{"text": "first"}, {"text": "second"}, {"text": "follow-up response"}],
        hooks='''
  let handled = false;
  pi.on("agent_before_settle", () => {
    if (handled) return;
    handled = true;
    pi.sendUserMessage("queued follow-up", { deliverAs: "followUp" });
    return { entries: [{ type: "custom_message", customType: "boundary", content: "boundary context", display: false }], continue: true };
  });
''',
        prompt="start",
        check=check_case_8,
    ))

    cases.append(Case(
        line=400,
        title="defers runs started by agent_settled handlers until every settled handler completes",
        scripts=[{"text": "first"}, {"text": "second"}],
        hooks='''
  let triggered = false;
  pi.on("agent_start", () => { rec({ op: "case_start" }); });
  pi.on("agent_settled", (_event, ctx) => {
    rec({ op: "case_settled", order: "first", idle: ctx.isIdle() });
    if (triggered) return;
    triggered = true;
    pi.sendMessage({ customType: "settled-trigger", content: "start later", display: false }, { triggerTurn: true });
  });
  pi.on("agent_settled", (_event, ctx) => {
    rec({ op: "case_settled", order: "second", idle: ctx.isIdle() });
  });
''',
        prompt="start",
        check=check_case_9,
    ))

    cases.append(Case(
        line=439,
        title="does not let an invalid explicit continuation suppress natural tool continuation",
        scripts=[
            {"stopReason": "toolUse", "blocks": [{"type": "toolCall", "id": "call-1", "name": "noop", "arguments": {}}]},
            {"text": "must not run"},
        ],
        hooks='''
  pi.registerTool({
    name: "noop", label: "Noop", description: "Noop",
    parameters: { type: "object", properties: {} },
    async execute() { rec({ op: "exec", name: "noop" }); return { content: [{ type: "text", text: "done" }], details: {} }; },
  });
  pi.on("turn_end", (event, ctx) => {
    const user = [...ctx.sessionManager.getBranch()].reverse()
      .find((entry) => entry.type === "message" && entry.message.role === "user");
    if (!user) throw new Error("missing user entry");
    return {
      entries: [user.id, event.messageEntryId, ...event.toolResultEntryIds].map((targetId) => ({
        type: "context_edit", targetId, replacement: null,
      })),
      continue: true,
    };
  });
''',
        prompt="start",
        check=check_case_10,
    ))

    cases.append(Case(
        line=479,
        title="dispatches actionable turn_end for synthetic run failures",
        scripts=[],
        prompt="start",
        blocked_reason="the upstream test monkeypatches agent.prepareRequest to throw before any provider call; "
                       "that in-process failure injection has no RPC or extension equivalent (a throwing "
                       "before_agent_start handler is swallowed by the public host and the run still reaches "
                       "the provider), so neither binary can reproduce the pre-provider synthetic failure",
    ))

    cases.append(Case(
        line=506,
        title="does not compact from usage belonging to a boundary-omitted assistant",
        scripts=[{"text": "short response"}],
        hooks='''
  let handled = false;
  pi.on("message_end", (event) => {
    if (event.message.role !== "assistant") return;
    return { message: { ...event.message, usage: { ...event.message.usage, input: 9800, output: 1, totalTokens: 9801 } } };
  });
  pi.on("turn_end", (event) => {
    if (handled) return;
    handled = true;
    return { entries: [{ type: "context_edit", targetId: event.messageEntryId, replacement: null }] };
  });
''',
        model={"id": "faux-1", "contextWindow": 10000, "maxTokens": 100},
        settings={"compaction": {"enabled": True, "keepRecentTokens": 1, "reserveTokens": 300}},
        prompt="small prompt",
        check=check_case_12,
    ))

    cases.append(Case(
        line=541,
        title="does not trigger successful-response overflow from usage captured before a boundary edit",
        scripts=[{"text": "done"}],
        hooks='''
  let handled = false;
  pi.on("message_end", (event) => {
    if (event.message.role !== "assistant") return;
    return { message: { ...event.message, usage: { ...event.message.usage, input: 5100, output: 1, totalTokens: 5101 } } };
  });
  pi.on("turn_end", (_event, ctx) => {
    if (handled) return;
    handled = true;
    const user = [...ctx.sessionManager.getBranch()].reverse()
      .find((entry) => entry.type === "message" && entry.message.role === "user");
    if (!user) throw new Error("missing user entry");
    return { entries: [{ type: "context_edit", targetId: user.id, replacement: null }] };
  });
''',
        model={"id": "faux-1", "contextWindow": 5000, "maxTokens": 100},
        settings={"compaction": {"enabled": True, "keepRecentTokens": 1, "reserveTokens": 0}},
        prompt="large input that is later omitted",
        check=check_case_13,
    ))

    cases.append(Case(
        line=578,
        title="does not trigger threshold compaction from post-edit usage captured before a later compaction",
        scripts=[{"stopReason": "error", "text": "", "errorMessage": "invalid_api_key"}],
        model={"id": "faux-1", "contextWindow": 10000, "maxTokens": 100},
        settings={"compaction": {"enabled": True, "keepRecentTokens": 1, "reserveTokens": 0}},
        seed_entries=[
            msg_entry("u1", None, "user", "small input", 1000),
            context_edit_entry("e1", "u1", "u1", {"content": "edited input"}, 1500),
            assistant_entry("a1", "e1", "answer", 2000, usage(50000, 1, 50001)),
            compaction_entry("c1", "a1", "small summary", "u1", 50001, 2500),
        ],
        prompt="next",
        check=check_case_14,
        note="upstream calls _checkCompaction directly; RPC drives the same decision through a prompt whose response "
             "is an error message, so the assertion is that no compaction starts",
    ))

    cases.append(Case(
        line=617,
        title="does not treat retained pre-compaction assistant usage as post-compaction usage",
        scripts=[],
        model={"id": "faux-1", "contextWindow": 128000, "maxTokens": 16384},
        seed_entries=[
            assistant_entry("r1", None, "retained", 1000, usage(10000, 1, 10001)),
            compaction_entry("c1", "r1", "summary", "r1", 10001, 2000),
        ],
        prompt=None,
        check=check_case_15,
    ))

    cases.append(Case(
        line=629,
        title="persists custom context sent during pre-settlement before continuing",
        scripts=[{"text": "first"}, {"text": "second"}],
        hooks='''
  let handled = false;
  pi.on("agent_before_settle", () => {
    if (handled) return;
    handled = true;
    pi.sendMessage({ customType: "pending-boundary", content: "persist before continue", display: false }, { triggerTurn: false });
    return { continue: true };
  });
''',
        prompt="start",
        check=check_case_16,
    ))

    cases.append(Case(
        line=665,
        title="does not consume queued input when pre-settlement drafts leave system-only context",
        scripts=[{"text": "first"}, {"text": "must not run"}],
        hooks='''
  let handled = false;
  pi.on("agent_before_settle", (_event, ctx) => {
    if (handled) return;
    handled = true;
    pi.sendUserMessage("still queued", { deliverAs: "followUp" });
    const targets = ctx.sessionManager.getBranch().flatMap((entry) =>
      entry.type === "message" && (entry.message.role === "user" || entry.message.role === "assistant" || entry.message.role === "toolResult")
        ? [entry.id] : []);
    return { entries: targets.map((targetId) => ({ type: "context_edit", targetId, replacement: null })), continue: true };
  });
''',
        prompt="start",
        check=check_case_17,
    ))

    cases.append(Case(
        line=705,
        title="commits pre-settlement drafts but suppresses continuation when aborted during the hook",
        scripts=[{"text": "first"}, {"text": "must not run"}],
        hooks='''
  pi.on("agent_before_settle", async (_event, ctx) => {
    await ctx.ui.confirm("release", "release the pre-settlement hook");
    return { entries: [{ type: "custom", customType: "committed-after-abort", data: true }], continue: true };
  });
''',
        prompt="start",
        check=check_case_18,
    ))

    return cases


def build_durable_cases():
    cases = []

    cases.append(Case(
        line=746,
        title="keeps truncated tool attempts in context for the natural next turn",
        scripts=[
            {"stopReason": "length", "blocks": [{"type": "toolCall", "id": "call-1", "name": "unsafe_truncated_tool", "arguments": {"value": "partial"}}]},
            {"text": "completed natural continuation"},
        ],
        hooks='''
  pi.registerTool({
    name: "unsafe_truncated_tool", label: "Unsafe truncated tool", description: "Must not execute from a length response",
    parameters: { type: "object", properties: { value: { type: "string" } }, required: ["value"] },
    async execute() { rec({ op: "exec", name: "unsafe_truncated_tool" }); return { content: [{ type: "text", text: "executed" }], details: {} }; },
  });
''',
        prompt="start",
        check=check_case_19,
    ))

    cases.append(Case(
        line=779,
        title="resets length recovery after a successful intermediate assistant turn",
        scripts=[
            {"text": "first partial", "stopReason": "length"},
            {"stopReason": "toolUse", "blocks": [{"type": "toolCall", "id": "call-1", "name": "noop", "arguments": {}}]},
            {"text": "second partial", "stopReason": "length", "timestampOffset": 1000},
            {"text": "completed second recovery", "timestampOffset": 2000},
        ],
        hooks='''
  pi.registerTool({
    name: "noop", label: "Noop", description: "Noop",
    parameters: { type: "object", properties: {} },
    async execute() { rec({ op: "exec", name: "noop" }); return { content: [{ type: "text", text: "done" }], details: {} }; },
  });
  pi.on("session_before_compact", (event) => ({
    compaction: {
      summary: "recovered input",
      firstKeptEntryId: event.preparation.firstKeptEntryId,
      tokensBefore: event.preparation.tokensBefore,
    },
  }));
''',
        model={"id": "faux-1", "contextWindow": 1000, "maxTokens": 100},
        settings={"compaction": {"keepRecentTokens": 1, "reserveTokens": 0}},
        prompt="x" * 5000,
        check=check_case_20,
    ))

    cases.append(Case(
        line=828,
        title="gives a distinct queued follow-up its own length-recovery budget",
        scripts=[
            {"text": "first partial", "stopReason": "length"},
            {"text": "first recovered"},
            {"text": "follow-up partial", "stopReason": "length", "timestampOffset": 1000},
            {"text": "follow-up recovered", "timestampOffset": 2000},
        ],
        hooks='''
  let queued = false;
  pi.on("session_before_compact", (event) => ({
    compaction: {
      summary: "recovered input",
      firstKeptEntryId: event.preparation.firstKeptEntryId,
      tokensBefore: event.preparation.tokensBefore,
    },
  }));
  pi.on("agent_end", (event) => {
    if (queued || !(event.messages ?? []).some((message) => messageText(message) === "first recovered")) return;
    queued = true;
    pi.sendUserMessage("distinct follow-up", { deliverAs: "followUp" });
  });
''',
        model={"id": "faux-1", "contextWindow": 1000, "maxTokens": 100},
        settings={"compaction": {"keepRecentTokens": 1, "reserveTokens": 0}},
        prompt="x" * 5000,
        check=check_case_21,
    ))

    cases.append(Case(
        line=876,
        title="finishes retry bookkeeping when a retry receives a nonretryable error",
        scripts=[
            {"stopReason": "error", "text": "", "errorMessage": "overloaded_error"},
            {"stopReason": "error", "text": "", "errorMessage": "invalid_api_key"},
        ],
        settings={"retry": {"enabled": True, "maxRetries": 2, "baseDelayMs": 1}},
        prompt="start",
        check=check_case_22,
    ))

    cases.append(Case(
        line=894,
        title="omits a recoverable projected replacement by its source entry ID",
        scripts=[{"text": "new answer"}],
        hooks='''
  pi.on("session_before_compact", () => ({ cancel: true }));
''',
        model={"id": "faux-1", "contextWindow": 1000, "maxTokens": 100},
        settings={"compaction": {"enabled": True, "keepRecentTokens": 1, "reserveTokens": 0}},
        seed_entries=[
            msg_entry("u1", None, "user", "x" * 5000, 1000),
            assistant_entry("a1", "u1", "original partial", 2000, stop="length"),
            context_edit_entry("e1", "a1", "a1", {"content": text_blocks("edited partial")}, 2500),
        ],
        prompt="next prompt",
        check=check_case_23,
    ))

    cases.append(Case(
        line=928,
        title="recovers an explicit overflow error after a retained boundary replacement",
        scripts=[
            {"text": "retained error", "stopReason": "error", "errorMessage": "prompt is too long"},
            {"text": "recovered"},
        ],
        hooks='''
  let replaced = false;
  pi.on("turn_end", (event) => {
    if (replaced || event.outcome !== "error") return;
    replaced = true;
    rec({ op: "overflow", id: event.messageEntryId });
    return { entries: [{ type: "context_edit", targetId: event.messageEntryId,
      replacement: { content: [{ type: "text", text: "retained error" }] } }] };
  });
  pi.on("session_before_compact", (event) => ({
    compaction: {
      summary: "recovered overflow",
      firstKeptEntryId: event.preparation.firstKeptEntryId,
      tokensBefore: event.preparation.tokensBefore,
    },
  }));
''',
        model={"id": "faux-1", "contextWindow": 1000, "maxTokens": 100},
        settings={"compaction": {"enabled": True, "keepRecentTokens": 1, "reserveTokens": 0}},
        prompt="x" * 5000,
        check=check_case_24,
    ))

    cases.append(Case(
        line=974,
        title="keeps follow-up work behind an automatic error retry",
        scripts=[
            {"stopReason": "error", "text": "", "errorMessage": "overloaded_error"},
            {"text": "retry recovered"},
            {"text": "follow-up completed"},
        ],
        hooks='''
  let queued = false;
  pi.on("turn_end", (event) => {
    if (queued || event.outcome !== "error") return;
    queued = true;
    pi.sendUserMessage("queued follow-up", { deliverAs: "followUp" });
  });
''',
        settings={"retry": {"enabled": True, "maxRetries": 2, "baseDelayMs": 1}},
        prompt="start",
        check=check_case_25,
    ))

    cases.append(Case(
        line=1014,
        title="marks the exhausted retry run as final",
        scripts=[
            {"stopReason": "error", "text": "", "errorMessage": "overloaded_error"},
            {"stopReason": "error", "text": "", "errorMessage": "overloaded_error"},
        ],
        settings={"retry": {"enabled": True, "maxRetries": 1, "baseDelayMs": 1}},
        prompt="start",
        check=check_case_26,
    ))

    cases.append(Case(
        line=1032,
        title="keeps omissions and does not retry when recovery compaction fails",
        scripts=[
            {"text": "partial response", "stopReason": "length"},
            {"stopReason": "error", "text": "", "errorMessage": "summary failed"},
            {"text": "must not retry"},
        ],
        model={"id": "faux-1", "contextWindow": 1000, "maxTokens": 100},
        settings={"compaction": {"keepRecentTokens": 1, "reserveTokens": 0},
                  "retry": {"enabled": False, "maxRetries": 0, "baseDelayMs": 1}},
        prompt="x" * 5000,
        check=check_case_27,
    ))

    return cases


# ---------------------------------------------------------------- runtime


def write_fixture(root: Path, case: Case) -> Path:
    agent = root / "agent"
    (agent / "extensions").mkdir(parents=True)
    (agent / "models.json").write_text("{}\n")
    (agent / "auth.json").write_text("{}\n")
    (agent / "settings.json").write_text(json.dumps(case.settings or {}) + "\n")
    ext = agent / "extensions" / "boundary.mjs"
    hooks = case.hooks.strip()
    source = PROVIDER_JS.replace("  // __HOOKS__", hooks if hooks else "")
    ext.write_text(source + "\n")
    return ext


def write_seed(root: Path, case: Case) -> Path | None:
    if not case.seed_entries:
        return None
    header = {"type": "session", "version": 3, "id": f"seed-{case.line}",
              "timestamp": iso(0), "cwd": str(root)}
    path = root / "seed.jsonl"
    lines = [json.dumps(header)] + [json.dumps(entry) for entry in case.seed_entries]
    path.write_text("\n".join(lines) + "\n")
    return path


class Rpc:
    def __init__(self, binary: str, root: Path, ext: Path, seed: Path | None,
                 scripts, models):
        self.root = root
        self.log_path = root / "log.jsonl"
        env = {
            "PATH": os.environ["PATH"],
            "HOME": str(root),
            "PWD": str(root),
            "PI_CODING_AGENT_DIR": str(root / "agent"),
            "PI_CODING_AGENT_SESSION_DIR": str(root / "agent" / "sessions"),
            "PI_OFFLINE": "1",
            "PI_SKIP_VERSION_CHECK": "1",
            "BOUNDARY_LOG": str(self.log_path),
            "BOUNDARY_SCRIPT": json.dumps(scripts),
            "BOUNDARY_MODELS": json.dumps(models),
        }
        argv = [binary, "--offline", "--mode", "rpc", "-e", str(ext),
                "--no-context-files", "--no-skills", "--no-prompt-templates",
                "--system-prompt", "You are a coding assistant."]
        if seed is None:
            argv.append("--no-session")
        else:
            argv.extend(["--session", str(seed)])
        self.argv = argv
        self.proc = subprocess.Popen(argv, cwd=root, env=env, stdin=subprocess.PIPE,
                                     stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        self.events = []
        self.stderr = ""
        import threading
        self._lines = queue.Queue()
        self._stderr_thread = threading.Thread(target=self._drain_stderr, daemon=True)
        self._stderr_thread.start()
        self._stdout_thread = threading.Thread(target=self._drain_stdout, daemon=True)
        self._stdout_thread.start()

    def _drain_stderr(self):
        try:
            self.stderr = self.proc.stderr.read() or ""
        except ValueError:
            pass

    def _drain_stdout(self):
        # Blocking line reads avoid select()'s blind spot for data already
        # buffered inside the TextIOWrapper after a very long JSON frame.
        while True:
            try:
                line = self.proc.stdout.readline()
            except (ValueError, OSError):
                break
            if not line:
                break
            self._lines.put(line)

    def send(self, message):
        self.proc.stdin.write(json.dumps(message) + "\n")
        self.proc.stdin.flush()

    def read(self, timeout):
        try:
            line = self._lines.get(timeout=timeout)
        except queue.Empty:
            return None
        line = line.strip()
        if not line:
            return None
        try:
            return json.loads(line)
        except json.JSONDecodeError:
            return None

    def wait_response(self, request_id, timeout=20):
        deadline = time.time() + timeout
        while time.time() < deadline:
            message = self.read(min(0.5, deadline - time.time()))
            if message is None:
                continue
            if message.get("type") == "response" and message.get("id") == request_id:
                return message
            self.events.append(message)
        raise TimeoutError(f"no response for {request_id}: {self.stderr[-2000:]}")

    def wait_settled(self, ui=None, timeout=120):
        deadline = time.time() + timeout
        settled = 0
        last_activity = time.time()
        while time.time() < deadline:
            message = self.read(min(0.3, max(0.0, deadline - time.time())))
            if message is None:
                # Post-run compaction can start after agent_settled; do not stop
                # until the tail is quiet and every started compaction finished.
                inflight = 0
                for event in self.events:
                    if event.get("type") == "compaction_start":
                        inflight += 1
                    elif event.get("type") == "compaction_end" and inflight:
                        inflight -= 1
                if settled >= 1 and inflight == 0 and time.time() - last_activity > 1.5:
                    break
                continue
            last_activity = time.time()
            self.events.append(message)
            if message.get("type") == "agent_settled":
                settled += 1
            elif message.get("type") == "extension_ui_request":
                if ui is None:
                    self.send({"type": "extension_ui_response", "id": message.get("id"), "cancelled": True})
                else:
                    ui(self, message)
        else:
            raise TimeoutError(f"agent did not settle: {self.stderr[-2000:]}")
        if settled == 0:
            raise TimeoutError(f"agent never settled: {self.stderr[-2000:]}")

    def query(self, kind, timeout=20):
        request_id = f"q-{kind}"
        self.send({"type": kind, "id": request_id})
        response = self.wait_response(request_id, timeout)
        if not response.get("success"):
            raise RuntimeError(f"{kind} failed: {response}")
        return response.get("data")

    def close(self):
        try:
            self.proc.stdin.close()
        except Exception:
            pass
        try:
            self.proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait(timeout=5)
        self._stderr_thread.join(timeout=5)
        self._stdout_thread.join(timeout=5)


def case18_ui(rpc, message):
    # The upstream case starts abort() and only then releases the waiting hook.
    # abort() may not resolve until the hook returns, so the UI response must not
    # wait for its acknowledgement first.
    rpc.send({"type": "abort", "id": "abort1"})
    time.sleep(0.2)
    rpc.send({"type": "extension_ui_response", "id": message.get("id"), "confirmed": True})


def run_case(binary: str, case: Case, keep: Path | None = None) -> dict:
    root = Path(tempfile.mkdtemp(prefix=f"boundary-{case.line}-"))
    ext = write_fixture(root, case)
    seed = write_seed(root, case)
    models = [case.model]
    rpc = Rpc(binary, root, ext, seed, case.scripts, models)
    try:
        rpc.send({"type": "set_model", "provider": "faux", "modelId": case.model["id"], "id": "model"})
        response = rpc.wait_response("model")
        if not response.get("success"):
            raise RuntimeError(f"set_model failed: {response}")
        if case.prompt is not None:
            rpc.send({"type": "prompt", "message": case.prompt, "id": "prompt"})
            ui = case18_ui if case.line == 658 else None
            rpc.wait_settled(ui=ui)
        entries = rpc.query("get_entries")
        projected = rpc.query("get_messages")
        stats = rpc.query("get_session_stats")
        state = rpc.query("get_state")
    finally:
        rpc.close()
    log = []
    if rpc.log_path.exists():
        log = [json.loads(line) for line in rpc.log_path.read_text().splitlines() if line.strip()]
    observation = {
        "case": case.line,
        "binary": str(binary),
        "events": rpc.events,
        "log": log,
        "entries": (entries or {}).get("entries", []),
        "messages": (projected or {}).get("messages", []),
        "stats": stats or {},
        "state": state or {},
        "stderr": rpc.stderr,
    }
    if keep is not None:
        keep.mkdir(parents=True, exist_ok=True)
        (keep / f"case-{case.line}-{Path(binary).name}.json").write_text(json.dumps(observation, indent=1))
    return observation


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--upstream", required=True)
    parser.add_argument("--pi", required=True)
    parser.add_argument("--rust", required=True)
    parser.add_argument("--only", action="append", default=[])
    parser.add_argument("--list", action="store_true")
    parser.add_argument("--json-out")
    parser.add_argument("--keep")
    parser.add_argument("--oracle", action="store_true",
                        help="print the pinned suite titles/line numbers from --upstream before running")
    args = parser.parse_args()

    suite_path = Path(args.upstream) / SUITE
    if not suite_path.exists():
        raise SystemExit(f"pinned suite not found: {suite_path}")
    cases = build_cases() + build_durable_cases()
    if args.only:
        cases = [c for c in cases if any(term in c.title for term in args.only)]

    if args.oracle or args.list:
        for case in cases:
            print(f"{case.line}: {case.title}")
        if args.list:
            return 0

    keep = Path(args.keep) if args.keep else None
    results = []
    failures = []
    for case in cases:
        if case.blocked_reason:
            results.append({"line": case.line, "title": case.title, "status": "blocked",
                            "reason": case.blocked_reason})
            print(f"BLOCKED  {case.title}: {case.blocked_reason}")
            continue
        entry = {"line": case.line, "title": case.title}
        try:
            try:
                pi_obs = run_case(args.pi, case, keep)
            except Exception as error:
                raise AssertionError(f"pi: {type(error).__name__}: {error}") from error
            try:
                case.check(pi_obs)
            except Exception as error:
                raise AssertionError(f"pi: {error}") from error
            try:
                rust_obs = run_case(args.rust, case, keep)
            except Exception as error:
                raise AssertionError(f"rust: {type(error).__name__}: {error}") from error
            try:
                case.check(rust_obs)
            except Exception as error:
                raise AssertionError(f"rust: {error}") from error
            sig_pi = signature(pi_obs)
            sig_rust = signature(rust_obs)
            if sig_pi != sig_rust:
                diffs = []
                for key in sig_pi:
                    if sig_pi[key] != sig_rust[key]:
                        diffs.append(f"{key}: pi={sig_pi[key]!r} rust={sig_rust[key]!r}")
                raise AssertionError("Pi/Rust observation mismatch; " + "; ".join(diffs))
            entry["status"] = "verified"
            print(f"PASS     {case.line}: {case.title}")
            results.append(entry)
        except Exception as error:
            entry["status"] = "divergent"
            reason = f"{type(error).__name__}: {error}"
            entry["reason"] = reason
            failures.append((case, reason))
            print(f"FAIL     {case.line}: {case.title}: {reason}")
            results.append(entry)
    if args.json_out:
        Path(args.json_out).write_text(json.dumps(results, indent=2) + "\n")
    if failures:
        print("\nFailures:")
        for case, error in failures:
            print(f"- {case.line} {case.title}: {error}")
        return 1
    blocked = sum(row["status"] == "blocked" for row in results)
    print(f"\n{len(results) - blocked} cases matched; {blocked} blocked.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
