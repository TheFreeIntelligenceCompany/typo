import {appendFileSync, existsSync, readFileSync, writeFileSync} from "node:fs";

const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
const log = process.env.MUTATION_HOOK_LOG
  ? line => appendFileSync(process.env.MUTATION_HOOK_LOG, line + "\n")
  : () => {};

function aborted(signal) {
  return new Promise((_, reject) => {
    if (signal.aborted) reject(Error("probe aborted"));
    else signal.addEventListener("abort", () => reject(Error("probe aborted")), {once: true});
  });
}

async function waitForFiles(paths, signal) {
  const deadline = Date.now() + 10000;
  while (!paths.every(path => existsSync(path))) {
    if (signal.aborted) throw Error("probe aborted");
    if (Date.now() >= deadline) throw Error("probe barrier timed out");
    await wait(10);
  }
}

async function waitForText(waits, signal) {
  const deadline = Date.now() + 10000;
  while (!waits.every(({path, text}) => existsSync(path) && readFileSync(path, "utf8").includes(text))) {
    if (signal.aborted) throw Error("probe aborted");
    if (Date.now() >= deadline) throw Error("probe text barrier timed out");
    await wait(10);
  }
}

export default pi => {
  // Hooks change when tool_execution_end is emitted (it follows the result
  // hook), so install them only for the scenarios that compare hook order.
  if (process.env.MUTATION_PREP_HOOK) {
    pi.on("tool_call", async event => {
      log("prepare:" + event.toolCallId);
      if (process.env.MUTATION_BLOCK && event.input?.block) {
        return {block: true, reason: "blocked by fixture"};
      }
      const marker = event.input?.prep;
      if (!marker) return;
      writeFileSync(marker, "");
      await wait(600);
    });
  }
  if (process.env.MUTATION_HOOK_LOG) {
    pi.on("tool_execution_start", event => log("start:" + event.toolCallId));
    pi.on("tool_execution_end", event => log("end:" + event.toolCallId));
    pi.on("tool_result", event => {
      log("result:" + event.toolCallId);
      if (process.env.MUTATION_HOOK_REWRITE) {
        return {content: [{type: "text", text: "hooked:" + event.content[0].text}]};
      }
    });
  }

  pi.registerTool({
    name: "probe",
    label: "Mutation queue probe",
    description: "Barrier-driven sibling for mutation queue comparisons",
    parameters: {
      type: "object",
      properties: {
        ready: {type: "string"},
        waitFor: {type: "array", items: {type: "string"}},
        waitForText: {
          type: "array",
          items: {type: "object", properties: {path: {type: "string"}, text: {type: "string"}}},
        },
        observe: {type: "string"},
        block: {type: "string"},
        holdAbort: {type: "boolean"},
        delay: {type: "number"},
        prep: {type: "string"},
      },
    },
    async execute(id, args, signal, update) {
      if (signal.aborted) throw Error("probe aborted");
      if (args.ready) writeFileSync(args.ready, "");
      await update({content: [{type: "text", text: "started:" + id}]});
      if (args.waitFor) await waitForFiles(args.waitFor, signal);
      if (args.waitForText) await waitForText(args.waitForText, signal);
      if (args.delay) await wait(args.delay);
      if (args.holdAbort) await aborted(signal);
      const text = args.observe ? readFileSync(args.observe, "utf8") : "probe";
      return {content: [{type: "text", text}], details: {}};
    },
  });
};
