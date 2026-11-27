import {existsSync, writeFileSync} from "node:fs";

const wait = ms => new Promise(resolve => setTimeout(resolve, ms));

function aborted(signal) {
  return new Promise((_, reject) => {
    if (signal.aborted) reject(Error("stress aborted"));
    else signal.addEventListener("abort", () => reject(Error("stress aborted")), {once: true});
  });
}

async function waitForFile(path, signal) {
  const deadline = Date.now() + 10000;
  while (!existsSync(path)) {
    if (signal.aborted) throw Error("stress aborted");
    if (Date.now() >= deadline) throw Error("stress barrier timed out: " + path);
    await wait(10);
  }
}

async function waitForFiles(paths, signal) {
  const deadline = Date.now() + 10000;
  while (!paths.every(path => existsSync(path))) {
    if (signal.aborted) throw Error("stress aborted");
    if (Date.now() >= deadline) throw Error("stress barrier timed out");
    await wait(10);
  }
}

export default pi => {
  pi.on("tool_call", async event => {
    const marker = event.input?.prep;
    if (!marker) return;
    writeFileSync(marker, "");
    await wait(600);
  });

  pi.registerTool({
    name: "stress",
    label: "Scheduler stress",
    description: "Deterministic barrier-driven scheduler stress fixture",
    parameters: {
      type: "object",
      properties: {
        label: {type: "string"},
        ready: {type: "string"},
        release: {type: "string"},
        waitFor: {type: "array", items: {type: "string"}},
        releases: {type: "array", items: {type: "string"}},
        mode: {type: "string"},
        delay: {type: "number"},
        gatePauseMs: {type: "number"},
        settleMs: {type: "number"},
        holdAbort: {type: "boolean"},
        announceStart: {type: "boolean"},
        prep: {type: "string"},
      },
      required: ["label"],
    },
    async execute(id, args, signal, update) {
      if (signal.aborted) throw Error("stress aborted");

      if (args.label === "gate") {
        await waitForFiles(args.waitFor || [], signal);
        for (const path of args.releases || []) {
          writeFileSync(path, "");
          if (args.gatePauseMs) await wait(args.gatePauseMs);
          if (signal.aborted) throw Error("stress aborted");
        }
        if (args.settleMs) await wait(args.settleMs);
        if (args.holdAbort) await aborted(signal);
        return {content: [{type: "text", text: "gate"}], details: {}};
      }

      if (args.ready) writeFileSync(args.ready, "");
      if (args.announceStart !== false) {
        await update({content: [{type: "text", text: "started:" + args.label}]});
      }
      if (args.release) {
        await waitForFile(args.release, signal);
        await update({content: [{type: "text", text: "unlocked:" + args.label}]});
        if (args.delay) await wait(args.delay);
        if (signal.aborted) throw Error("stress aborted");
      } else {
        await aborted(signal);
      }
      if (args.mode === "error") throw Error("stress failure: " + args.label);
      return {content: [{type: "text", text: "done:" + args.label}], details: {}};
    },
  });
};
