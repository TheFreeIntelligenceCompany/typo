// Node hosts WebAssembly. Only the QuickJS guest evaluates model-authored code.
const fs = require("node:fs");
function readBytes(size) {
    const bytes = Buffer.alloc(size);
    for (let offset = 0; offset < size;) {
        const n = fs.readSync(0, bytes, offset, size - offset);
        if (!n) throw Error("Code Mode input closed");
        offset += n;
    }
    return bytes;
}
function frame() { return readBytes(readBytes(4).readUInt32BE()); }
function send(message) { fs.writeFileSync(1, JSON.stringify(message) + "\n"); }
// A script that never calls out would never notice that Typo was killed, and spin forever.
new (require("node:worker_threads").Worker)(`setInterval(() => {
    try { if (process.ppid === ${process.ppid}) return process.kill(process.ppid, 0); } catch {}
    process.kill(process.pid, "SIGKILL");
}, 500);`, { eval: true, stdout: true, stderr: true }).unref();
async function main() {
    const library = { exports: {} };
    Function("module", "exports", frame().toString())(library, library.exports);
    const vm = await library.exports.QuickJS.create({ wasm: frame(), memoryLimit: 256 * 1024 * 1024 });
    const guest = frame().toString();
    const request = JSON.parse(frame());
    const inFlight = new Set();
    let done = false;
    const bridge = vm.newFunction("bridge", (kind, a, b, c) => {
        switch (kind.toString()) {
            case "call":
            case "global": {
                const id = a.toNumber();
                inFlight.add(id);
                send({ method: kind.toString(), id, name: b.toString(),
                    args: c.typeof === "undefined" ? {} : JSON.parse(c.toString()) });
                break;
            }
            case "output":
                if (a.toString() === "image") send({ method: "image", data: b.toString(), mimeType: c.toString() });
                else send({ method: "text", text: b.toString() });
                break;
            case "done":
                done = true;
                if (vm.dump(a)) {
                    if (b.typeof !== "undefined") {
                        const value = JSON.parse(b.toString());
                        send({ method: "text", text: typeof value === "string" ? value : JSON.stringify(value) });
                    }
                    const set = Object.create(null), deleted = [];
                    const { entries, saves } = JSON.parse(c.toString());
                    for (const [key, value] of entries) {
                        if (value === undefined) deleted.push(key);
                        else set[key] = JSON.parse(value);
                    }
                    send({ method: "done", writes: {set, delete: deleted, saves} });
                } else {
                    const error = JSON.parse(b.toString());
                    send({ method: "error", error: error.stack ?? ((error.name ?? "Error") + ": " + error.message) });
                }
                break;
        }
        return vm.undefined;
    });
    const prelude = vm.evalCode(guest, "codemode-prelude.js");
    const globals = ["searchTools", "describeTool", "describeNamespace",
        "models.getModelsOfType", "models.getAvailableOfType", "models.getModelOfType", "models.classify", "models.generateImages"].map(name => ({ name, spread: true }));
    const api = vm.callFunction(prelude, vm.undefined, bridge,
        vm.newString(JSON.stringify(request.tools)), vm.newString(JSON.stringify(globals)),
        vm.newString(JSON.stringify(request.store ?? {})));
    let fn;
    try {
        fn = vm.evalCode("(async (tools, console) => {\n" + request.code + "\n})", "codemode.js");
    } catch (error) {
        send({ method: "error", error: [error.name + ": " + error.message, error.stack].filter(Boolean).join("\n") });
        return;
    }
    vm.callFunction(api.getProp("run"), api, fn).dispose();
    const settle = api.getProp("settle");
    while (!done) {
        vm.executePendingJobs();
        if (done) break;
        if (!inFlight.size) {
            vm.callFunction(api.getProp("stalled"), api).dispose();
            break;
        }
        const reply = JSON.parse(frame());
        if (!inFlight.delete(reply.id)) throw Error("Unexpected Code Mode reply ID");
        const ok = reply.error === undefined;
        const payload = ok ? JSON.stringify(reply.value) : reply.error;
        vm.callFunction(settle, api, vm.newNumber(reply.id), ok ? vm.true : vm.false,
            payload === undefined ? vm.undefined : vm.newString(payload)).dispose();
    }
}
main().catch(error => send({ method: "error", error: "Script sandbox failed: " + error.message }));
