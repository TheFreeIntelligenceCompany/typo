"use strict";
const $ = (selector) => document.querySelector(selector);
const native = window.webkit?.messageHandlers?.typo;
const editor = $("dialog"), field = $("textarea");
const keys = {
    KeyZ: "A", KeyX: "B", Enter: "start", ShiftLeft: "select", ShiftRight: "select",
    ArrowDown: "down", ArrowUp: "up", ArrowLeft: "left", ArrowRight: "right", Escape: "B",
};
const controls = new Map([...document.querySelectorAll("[data-key]")].map(b => [b.dataset.key, b]));
let link, adObserver;

function updateEditor() {
    const length = Array.from(field.value).length;
    $(".counter").textContent = length + " / 2048";
    $("#review").disabled = length > 2048 || !field.value.trim();
}

const host = {
    post(message) { native.postMessage(message); },
    edit(text) {
        if (text === null) {
            editor.close();
            field.value = "";
            return;
        }
        field.value = text;
        updateEditor();
        editor.showModal();
        field.focus();
        field.setSelectionRange(text.length, text.length);
    },
    show(kind, text) {
        $("#kind").textContent = kind;
        $("#copy").textContent = text;
        $("#transcript").hidden = !text;
    },
    ad(message) {
        adObserver?.disconnect();
        adObserver = null;
        const banner = $("#ad");
        banner.textContent = message?.text ? "Ad · " + message.text : "";
        banner.hidden = !banner.textContent;
        if (banner.hidden) return;
        const observer = new IntersectionObserver(entries => {
            if (adObserver !== observer || document.hidden || editor.open) return;
            if (!entries.some(entry => entry.intersectionRatio >= 0.5)) return;
            observer.disconnect();
            adObserver = null;
            host.post({op: "shown", turn: message.turn});
        }, {threshold: 0.5});
        adObserver = observer;
        observer.observe(banner);
    },
};
function recheckAd() {
    if (!adObserver || document.hidden || editor.open) return;
    adObserver.disconnect();
    adObserver.observe($("#ad"));
}
document.addEventListener("visibilitychange", recheckAd);
editor.addEventListener("close", recheckAd);
window.bridgeEvent = (message) => link.receive(message);

function finishEdit(value) {
    host.edit(null);
    link.finishEdit(value);
}
field.addEventListener("input", updateEditor);
editor.addEventListener("cancel", e => { e.preventDefault(); finishEdit(null); });
$("#dismiss").onclick = () => finishEdit(null);
$("#review").onclick = () => finishEdit(field.value);

function reportFailure() {
    $("#error").hidden = false;
    $("#error").textContent = "The cartridge could not run. Reopen Typo Chromatic with its original files.";
    if (native) { host.post({op: "cancelAudio"}); host.post({op: "close"}); }
}
window.addEventListener("error", reportFailure);
window.addEventListener("unhandledrejection", reportFailure);

async function boot() {
    const bytes = base64 => Uint8Array.from(atob(base64), c => c.charCodeAt(0));
    const module = await Binjgb({wasmBinary: bytes(wasmData)});
    const core = createCore(module, bytes(romData));
    if (native) {
        link = createLink(core);
        link.events.addEventListener("post", e => host.post(e.detail));
        link.events.addEventListener("edit", e => host.edit(e.detail));
        link.events.addEventListener("show", e => host.show(e.detail.kind, e.detail.text));
        link.events.addEventListener("ad", e => host.ad(e.detail));
    }
    const context = $("canvas").getContext("2d", {alpha: false});
    const pressed = new Map();
    function tap(name) {
        if (pressed.has(name)) return;
        core.button(name, true);
        pressed.set(name, 4);
        controls.get(name).classList.add("pressed");
    }
    for (const [name, button] of controls) {
        button.onclick = () => { button.blur(); tap(name); };
    }
    document.addEventListener("keydown", event => {
        if (editor.open) {
            if (event.key === "Enter" && event.metaKey && !event.isComposing) $("#review").click();
            return;
        }
        const name = keys[event.code];
        if (!name || event.metaKey || event.altKey || event.ctrlKey || event.isComposing) return;
        if (event.key === "Enter" && event.target instanceof HTMLButtonElement) return;
        event.preventDefault();
        if (!event.repeat) tap(name);
    });
    let last = 0;
    function draw(now) {
        if (now - last >= 15) {
            last = now;
            core.frame();
            // The ROM briefly disables the LCD while uploading new tile data.
            // Keep the last complete frame on screen until the update finishes.
            for (let i = 0; i < 40 && !(core.read(0xff40) & 128); i++) core.frame();
            link?.tick();
            if (core.read(0xff40) & 128) {
                context.putImageData(new ImageData(core.pixels(), 160, 144), 0, 0);
            }
            for (const [name, ticks] of pressed) {
                if (ticks > 1) pressed.set(name, ticks - 1);
                else {
                    core.button(name, false);
                    pressed.delete(name);
                    controls.get(name).classList.remove("pressed");
                }
            }
        }
        requestAnimationFrame(draw);
    }
    requestAnimationFrame(draw);
    window.addEventListener("pagehide", () => core.close(), {once: true});
}
boot().catch(reportFailure);
