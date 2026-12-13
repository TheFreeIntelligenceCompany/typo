// Runs the cartridge in GB Studio's actual Binjgb engine, without a browser or a login.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { execFileSync } = require("node:child_process");
const { createLink } = require("./link.js");
const dir = path.resolve("target/chromatic");
const rom = fs.readFileSync(path.join(dir, "Typo.gbc"));
assert.equal(rom.length, 32768);
assert.equal(rom[0x143], 0xc0, "Game Boy Color header");
assert.equal(rom[0x147], 0, "ROM only, no battery saves");
let header = 0, checksum = 0;
rom.forEach((byte, i) => {
    if (i >= 0x134 && i <= 0x14c) header = (header - byte - 1) & 255;
    if (i !== 0x14e && i !== 0x14f) checksum = (checksum + byte) & 65535;
});
assert.equal(header, rom[0x14d]);
assert.equal(checksum, rom.readUInt16BE(0x14e));
const { createCore } = require("./core.js");
const Binjgb = require(path.join(dir, "binjgb.js"));

async function run() {
    const wasmBinary = fs.readFileSync(path.join(dir, "binjgb.wasm"));
    const core = createCore(await Binjgb({ wasmBinary }), rom);
    let link;
    const advance = (n) => {
        while (n--) {
            core.frame();
            link?.tick();
        }
    };
    function tap(key) {
        core.button(key, true);
        advance(5);
        core.button(key, false);
        advance(32);
    }
    function screen(id, name) {
        assert.equal(core.read(0xc807), id, name);
        fs.writeFileSync(path.join(dir, name + ".rgba"), core.pixels());
    }
    try {
        advance(120);
        assert.deepEqual([0, 1, 2, 3].map(i => core.read(0xc800 + i)), [84, 89, 80, 1]);
        screen(0, "home");
        tap("start");
        screen(1, "phone");
        tap("B");
        screen(0, "back");
        tap("A");
        screen(2, "help");
        tap("B");
        assert.equal(core.read(0xc807), 0);
        console.log("ROM headers, checksums, boot, phone QR, help and back passed");

        // Run the actual companion protocol without starting a sign-in.
        const commands = [], edits = [];
        link = createLink(core);
        link.events.addEventListener("post", e => commands.push(e.detail));
        link.events.addEventListener("edit", e => edits.push(e.detail));
        advance(32);
        screen(0, "attached");
        tap("B");
        assert.equal(edits.shift(), "");
        const draft = "Review this.\n".repeat(11) + "Last line: π.";
        link.finishEdit(draft);
        advance(32);
        screen(10, "review");
        assert.equal(core.read(0xc809), 2);
        tap("right");
        assert.equal(core.read(0xc808), 2);
        assert.equal(core.read(0xc810), "L".charCodeAt(0));
        tap("A");
        screen(17, "cost");
        tap("A");
        assert.equal(core.read(0xc807), 17, "Repeated A must not authorize a send");
        tap("B");
        assert.equal(core.read(0xc807), 10);
        tap("A");
        tap("start");
        screen(3, "consent");
        for (const [button, op] of [["left", "terms"], ["right", "privacy"]]) {
            tap(button);
            assert.deepEqual(commands.shift(), { op });
            const event = execFileSync(path.join(dir, "check-media"), [op]);
            link.receive(JSON.parse(event));
            advance(40);
            screen(15, op);
            for (let i = 0; i < 1152; i++) assert.equal(core.read(0xc900 + i), 0);
            tap("B");
            assert.equal(core.read(0xc807), 3);
        }
        tap("B");
        assert.equal(core.read(0xc807), 10);
        tap("B");
        assert.equal(edits.shift(), draft);
        link.finishEdit(null);
        advance(32);
        tap("select");
        assert.equal(core.read(0xc807), 0);
        assert.equal(core.read(0xc80b), 0);
        assert.deepEqual(commands, [], "No sign-in or prompt before explicit consent");
        console.log("Editing, paging, credit disclosure, native QR transfer, consent refusal and discard passed");

        // Feed actual recorded speech through the native decoder. This checks
        // review and cancellation without opening anyone's live microphone.
        if (process.argv.length === 5) {
            tap("A");
            assert.deepEqual(commands.shift(), {op: "record"});
            const speech = JSON.parse(execFileSync(path.join(dir, "check-media"), process.argv.slice(2)));
            link.receive(speech);
            advance(40);
            screen(10, "voice");
            tap("B");
            assert.equal(edits.shift(), speech.text);
            link.finishEdit(null);
            advance(32);
            tap("select");
            tap("A");
            assert.deepEqual(commands.shift(), {op: "record"});
            tap("B");
            assert.deepEqual(commands.shift(), {op: "cancelAudio"});
            link.receive(speech);
            advance(32);
            assert.equal(core.read(0xc807), 0, "Cancelled speech stays discarded");
            assert.deepEqual(commands, [], "Voice review never auto-sends");
            console.log("Whisper recording reached the cartridge, remained editable and was cancellable");
        }
    } finally {
        core.close();
    }
}
run().catch(err => { console.error(err); process.exitCode = 1; });
