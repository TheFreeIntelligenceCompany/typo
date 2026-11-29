#!/usr/bin/env node
/**
 * Example 07: Drive Typo in `--mode rpc --subagents` from Node.js and receive
 * live streamed nested subagent progress (`tool_execution_update`,
 * `subagent_update`, `agent_message`).
 *
 * Offline by default (starts an in-process loopback OpenAI-compatible mock
 * server). Pass `--live` with OPENROUTER_API_KEY set to run against real
 * OpenRouter (`deepseek/deepseek-chat`).
 */

import http from "node:http";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import readline from "node:readline";
import { spawn } from "node:child_process";

const args = process.argv.slice(2);
const liveMode = args.includes("--live");
const binArg = args.find((a) => !a.startsWith("-"));
const repoRoot = path.resolve(path.dirname(new URL(import.meta.url).pathname), "..");
const typoBin = binArg
  ? path.resolve(binArg)
  : fs.existsSync(path.join(repoRoot, "target/release/typo"))
    ? path.join(repoRoot, "target/release/typo")
    : path.join(repoRoot, "target/debug/typo");

function startMockServer() {
  let reqCount = 0;
  return new Promise((resolve) => {
    const server = http.createServer((req, res) => {
      let raw = "";
      req.on("data", (c) => (raw += c));
      req.on("end", () => {
        reqCount++;
        const body = JSON.parse(raw || "{}");
        const messages = body.messages || [];
        const system = messages[0]?.content || "";
        const last = messages[messages.length - 1] || {};
        const isChild = system.includes("You are subagent '");

        res.writeHead(200, { "Content-Type": "text/event-stream" });
        const sendChunk = (delta, finish = null) => {
          const payload = {
            id: `chatcmpl-${reqCount}`,
            object: "chat.completion.chunk",
            model: "mock-subagent",
            choices: [{ index: 0, delta, finish_reason: finish }],
          };
          res.write(`data: ${JSON.stringify(payload)}\n\n`);
        };

        const sawPing = messages.some((m) =>
          JSON.stringify(m.content || "").includes("BUS_PING_FROM_RESEARCHER_1"),
        );

        if (!isChild && last.role === "user" && !sawPing) {
          // Parent coordinator dispatches 2 parallel read-only subagents!
          sendChunk({
            role: "assistant",
            tool_calls: [
              {
                index: 0,
                id: "call_sa_1",
                type: "function",
                function: {
                  name: "subagent",
                  arguments: JSON.stringify({
                    handle: "researcher-1",
                    role: "File Inspector",
                    mode: "read_only",
                    task: "Read notes.txt and message coordinator with what you found.",
                  }),
                },
              },
              {
                index: 1,
                id: "call_sa_2",
                type: "function",
                function: {
                  name: "subagent",
                  arguments: JSON.stringify({
                    handle: "reviewer-1",
                    role: "Summary Reviewer",
                    mode: "read_only",
                    task: "Inspect workspace peers and return REVIEW_READY.",
                  }),
                },
              },
            ],
          });
          sendChunk({}, "tool_calls");
        } else if (isChild && last.role === "user" && system.includes("'researcher-1'")) {
          // Child 1 sends an authenticated message to coordinator over the Tree Bus
          sendChunk({
            role: "assistant",
            tool_calls: [
              {
                index: 0,
                id: "call_msg_1",
                type: "function",
                function: {
                  name: "send_message",
                  arguments: JSON.stringify({
                    to: "coordinator",
                    topic: "finding",
                    message: "BUS_PING_FROM_RESEARCHER_1",
                  }),
                },
              },
            ],
          });
          sendChunk({}, "tool_calls");
        } else if (isChild && last.role === "tool") {
          sendChunk({ role: "assistant", content: "RESEARCHER_DONE: sent finding over bus." });
          sendChunk({}, "stop");
        } else if (isChild) {
          sendChunk({ role: "assistant", content: "REVIEWER_DONE: workspace checked." });
          sendChunk({}, "stop");
        } else {
          // Coordinator final synthesis after both parallel subagents finish
          sendChunk({
            role: "assistant",
            content: "SYNTHESIS_OK: both parallel subagents completed and bus message received.",
          });
          sendChunk({}, "stop");
        }
        res.write("data: [DONE]\n\n");
        res.end();
      });
    });
    server.listen(0, "127.0.0.1", () => {
      const addr = server.address();
      resolve({ server, url: `http://127.0.0.1:${addr.port}/v1` });
    });
  });
}

async function main() {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "typo-ex07-"));
  const agentDir = path.join(tmp, "agent");
  const workDir = path.join(tmp, "work");
  fs.mkdirSync(agentDir, { recursive: true });
  fs.mkdirSync(workDir, { recursive: true });
  fs.writeFileSync(path.join(workDir, "notes.txt"), "Typo subagent demo note.\n");

  let mock = null;
  let provider = "openrouter";
  let model = "deepseek/deepseek-chat";
  const env = { ...process.env, TYPO_AGENT_DIR: agentDir };

  if (!liveMode) {
    mock = await startMockServer();
    provider = "localmock";
    model = "mock-subagent";
    fs.writeFileSync(
      path.join(agentDir, "models.json"),
      JSON.stringify({
        providers: {
          localmock: {
            baseUrl: mock.url,
            api: "openai-completions",
            apiKey: "test-key",
            models: [{ id: model, name: model, contextWindow: 64000, maxTokens: 4096 }],
          },
        },
      }),
    );
  }

  const child = spawn(
    typoBin,
    [
      "--mode",
      "rpc",
      "--subagents",
      "--no-extensions",
      "--no-session",
      "--offline",
      "--provider",
      provider,
      "--model",
      model,
    ],
    { cwd: workDir, env, stdio: ["pipe", "pipe", "pipe"] },
  );

  let stderr = "";
  child.stderr.on("data", (d) => (stderr += d.toString()));

  const rl = readline.createInterface({ input: child.stdout });
  let subagentUpdates = 0;
  let toolUpdates = 0;
  let agentMessages = 0;
  let sawHandles = new Set();
  let finalAssistant = "";
  let listSubagentsResp = null;

  const send = (obj) => child.stdin.write(JSON.stringify(obj) + "\n");

  const done = new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`Timed out waiting for RPC completion. stderr=${stderr}`)), 45000);
    rl.on("line", (line) => {
      if (!line.trim()) return;
      let ev;
      try {
        ev = JSON.parse(line);
      } catch {
        return;
      }
      if (ev.type === "tool_execution_update" && ev.toolName === "subagent") {
        toolUpdates++;
        const h = ev.partialResult?.details?.handle;
        if (h) sawHandles.add(h);
      } else if (ev.type === "subagent_update") {
        subagentUpdates++;
        const h = ev.subagent?.handle;
        if (h) sawHandles.add(h);
      } else if (ev.type === "agent_message") {
        agentMessages++;
      } else if (ev.type === "agent_end") {
        for (const m of (ev.messages || []).slice().reverse()) {
          if (m.role === "assistant") {
            const parts = Array.isArray(m.content)
              ? m.content.filter((b) => b.type === "text").map((b) => b.text).join("")
              : String(m.content || "");
            if (parts) {
              finalAssistant = parts;
              break;
            }
          }
        }
        send({ id: "list-1", type: "list_subagents" });
      } else if (ev.type === "response" && ev.id === "list-1") {
        listSubagentsResp = ev;
        clearTimeout(timer);
        child.stdin.end();
        resolve();
      }
    });
    child.on("exit", (code) => {
      if (code !== 0 && !listSubagentsResp) {
        clearTimeout(timer);
        reject(new Error(`typo exited with code ${code}: ${stderr}`));
      }
    });
  });

  const promptText = liveMode
    ? "Spawn two read_only subagents in parallel (handles researcher-1 and reviewer-1): researcher-1 reads notes.txt and calls send_message to coordinator; reviewer-1 calls list_peers and reports back. Then summarize both."
    : "Dispatch two parallel subagents and combine their findings.";

  send({ id: "p1", type: "prompt", message: promptText });

  try {
    await done;
    await new Promise((r) => child.on("close", r));
    const listed = listSubagentsResp?.data?.subagents || [];
    if (listed.length < 2) {
      throw new Error(`Expected >= 2 subagents, got ${listed.length}`);
    }
    if (toolUpdates + subagentUpdates < 2) {
      throw new Error(`Expected live streaming updates, got tool=${toolUpdates}, subagent=${subagentUpdates}`);
    }
    if (!liveMode && agentMessages < 1) {
      throw new Error(`Expected >= 1 bus agent_message event, got ${agentMessages}`);
    }
    console.log(
      `07_subagents_streaming: OK (${listed.length} parallel subagents [${[...sawHandles].join(",")}], ${toolUpdates} tool_updates, ${subagentUpdates} subagent_updates, ${agentMessages} bus_msgs)`,
    );
  } finally {
    if (mock) mock.server.close();
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}

main().catch((err) => {
  console.error(err.stack || String(err));
  process.exit(1);
});
