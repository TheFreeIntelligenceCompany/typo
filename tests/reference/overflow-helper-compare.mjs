#!/usr/bin/env node
// Compare the vendored pi-ai overflow helper with an upstream built copy.
// Usage:
//   node tests/reference/overflow-helper-compare.mjs \
//     --reference /tmp/pi-v100-tag-current/packages/ai/dist/utils/overflow.js
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const args = process.argv.slice(2);
const value = (name, fallback) => {
  const index = args.indexOf(name);
  return index === -1 ? fallback : args[index + 1];
};
const referencePath = value("--reference");
if (!referencePath) {
  console.error("usage: overflow-helper-compare.mjs --reference <upstream overflow.js> [--report <suite.json>]");
  process.exit(2);
}
const reportPath = value("--report", resolve(here, "upstream-suites/S989840d020.json"));

const reference = await import(pathToFileURL(resolve(referencePath)).href);
const local = await import(pathToFileURL(resolve(here, "../../vendor/pi-ai/overflow.mjs")).href);
const report = JSON.parse(readFileSync(reportPath, "utf8"));

const messages = [];
for (const item of [...report.cases, ...report.generated_cases]) {
  for (const observed of item.observed.pi) {
    messages.push({
      stopReason: observed.stopReason,
      provider: observed.provider,
      errorMessage: observed.errorMessage,
      usage: observed.usage,
      contextWindow: observed.contextWindow,
    });
  }
}
// Boundaries and negative controls that the suite does not spell out.
messages.push(
  { stopReason: "error", provider: "cerebras", errorMessage: "400 status code (no body)", usage: {} },
  { stopReason: "error", provider: "openai", errorMessage: "Throttling error: Too many tokens, please wait.", usage: {} },
  { stopReason: "error", provider: "openai", errorMessage: "rate limit: too many tokens", usage: {} },
  { stopReason: "error", provider: "ollama", errorMessage: "500 model runner crashed", usage: {} },
  { stopReason: "stop", provider: "zai", usage: { input: 1_000_000, output: 1, cacheRead: 0 }, contextWindow: 1_000_000 },
  { stopReason: "stop", provider: "zai", usage: { input: 1_000_001, output: 1, cacheRead: 0 }, contextWindow: 1_000_000 },
  { stopReason: "length", provider: "xiaomi", usage: { input: 1_038_090, output: 0, cacheRead: 0 }, contextWindow: 1_048_576 },
  { stopReason: "length", provider: "xiaomi", usage: { input: 1_038_090, output: 1, cacheRead: 0 }, contextWindow: 1_048_576 },
  { stopReason: "length", provider: "xiaomi", usage: { input: 1, output: 0, cacheRead: 0 }, contextWindow: 1_048_576 },
  { stopReason: "stop", provider: "openai", usage: { input: 1, output: 0, cacheRead: 0 }, contextWindow: 0 },
);

let mismatches = 0;
const fail = (...detail) => {
  mismatches += 1;
  console.error("mismatch", ...detail);
};
for (const message of messages) {
  for (const desired of [0, 1, 100, 128_000]) {
    if (reference.isRecoverableLength(message, desired) !== local.isRecoverableLength(message, desired)) {
      fail("isRecoverableLength", message, desired);
    }
  }
  if (reference.isContextOverflow(message, message.contextWindow) !== local.isContextOverflow(message, message.contextWindow)) {
    fail("isContextOverflow", message);
  }
}
const referencePatterns = reference.getOverflowPatterns().map(String);
const localPatterns = local.getOverflowPatterns().map(String);
if (JSON.stringify(referencePatterns) !== JSON.stringify(localPatterns)) {
  fail("getOverflowPatterns", { referencePatterns, localPatterns });
}
console.log(
  JSON.stringify({
    messages: messages.length,
    patterns: referencePatterns.length,
    mismatches,
  }),
);
process.exit(mismatches === 0 ? 0 : 1);
