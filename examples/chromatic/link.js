// Each page fits the 18 x 11 text area. Preserve the original Unicode string
// for editing and submission; the cartridge has a printable ASCII typeface.
function pagesFor(text) {
    const lines = [];
    for (let line of text.replace(/\r\n?/g, "\n").split("\n")) {
        line = line.replace(/\t/g, "  ").replace(/[^ -~]/gu, "?");
        while (line.length > 18) {
            const space = line.lastIndexOf(" ", 18);
            const cut = space > 0 ? space : 18;
            lines.push(line.slice(0, cut).padEnd(18));
            line = line.slice(space > 0 ? cut + 1 : cut);
        }
        lines.push(line.padEnd(18));
    }
    const pages = [];
    for (let i = 0; i < lines.length; i += 11) {
        if (pages.length === 254 && i + 11 < lines.length) {
            pages.push("See full answer".padEnd(18) + "on the Mac.");
            break;
        }
        pages.push(lines.slice(i, i + 11).join(""));
    }
    return pages;
}

function createLink(core) {
    // Matches Mailbox in rom.c. Commands travel out; events travel in.
    const base = 0xc800, request = base + 4, event = base + 5;
    const { read, write } = core;
    let attached = false, signedIn = false, draft = "", operation = "";
    let pages = [], page = 0, pageType = 0, clearQR = false;
    const pending = [];
    const events = new EventTarget();
    const emit = (name, detail) => events.dispatchEvent(new CustomEvent(name, { detail }));
    const post = (op, fields) => emit("post", { op, ...fields });

    function notify(type, text = "", tiles = null) {
        pending.push({ type, text, tiles });
    }

    function display(type, text) {
        pages = pagesFor(text);
        page = 0;
        pageType = type;
        emit("show", {kind: type === 4 ? "Draft" : type === 5 ? "Reply" : "Notice", text});
        notify(type, pages[0]);
    }

    function resume() {
        operation = "";
        if (draft) display(4, draft);
        else {
            pages = [];
            page = pageType = 0;
            emit("show", {kind: "", text: ""});
            notify(7);
        }
    }

    function edit(text) {
        operation = "edit";
        emit("edit", text);
    }

    function finishEdit(text) {
        if (operation !== "edit") return;
        if (text !== null) draft = text.trim();
        resume();
    }

    function closeSession() {
        signedIn = false;
        post("close");
        emit("ad", null);
    }

    function handle(command) {
        switch (command) {
        case 1:
            operation = "connect";
            post("connect", {consent: "4"});
            break;
        case 2:
            operation = "record";
            emit("show", {kind: "", text: ""});
            post("record");
            break;
        case 3: post("stop"); break;
        case 4: edit(draft); break;
        case 5:
            if (!signedIn || !draft) { resume(); break; }
            operation = "ask";
            emit("ad", null);
            post("ask", {text: draft, confirmCredits: true});
            break;
        case 6:
            if (operation === "record") post("cancelAudio");
            else if (operation === "edit") emit("edit", null);
            else draft = "";
            pending.length = 0;
            resume();
            break;
        case 7: case 8:
            page = Math.max(0, Math.min(pages.length - 1, page + (command === 7 ? -1 : 1)));
            notify(pageType, pages[page]);
            break;
        case 9: closeSession(); draft = ""; resume(); break;
        case 10: resume(); break;
        case 11: case 12:
            operation = command === 11 ? "terms" : "privacy";
            post(operation);
            break;
        case 13: operation = ""; pending.length = 0; break;
        case 14:
            // The user cancelled the visible sign-in or send screen. A late
            // approval may have already cleared operation. Keep the draft.
            closeSession();
            pending.length = 0;
            resume();
            break;
        }
    }

    function receive(message) {
        switch (message.type) {
        case "qr":
            if (operation === "connect") notify(1, message.code, message.tiles);
            break;
        case "terms": case "privacy":
            if (operation !== message.type) return;
            notify(9, message.type === "terms" ? "Terms" : "Privacy", message.tiles);
            break;
        case "online":
            if (operation !== "connect") return;
            signedIn = true;
            resume();
            break;
        case "listening": if (operation === "record") notify(3); break;
        case "processing": if (operation === "record") notify(8); break;
        case "dictated":
            if (operation !== "record") return;
            if (Array.from(message.text).length > 2048) { edit(message.text); break; }
            draft = message.text.trim();
            resume();
            break;
        case "answer":
            if (operation !== "ask") return;
            operation = "";
            draft = "";
            display(5, message.text);
            break;
        case "ad": emit("ad", message); break;
        case "offline":
            signedIn = false;
            emit("ad", null);
            // An idle worker may have exited while a local draft is being edited.
            if (operation === "record" || operation === "edit") return;
            operation = "";
            display(6, message.text);
            break;
        case "error":
            operation = "";
            display(6, message.text);
            break;
        }
    }

    function tick() {
        if (!attached) {
            if (![84, 89, 80, 1].every((b, i) => read(base + i) === b)) return;
            write(base + 6, 1);
            attached = true;
            return;
        }
        if (read(event)) return;
        if (clearQR) {
            for (let i = 0; i < 1152; i++) write(0xc900 + i, 0);
            for (let i = 0; i < 10; i++) write(0xc810 + i, 0);
            clearQR = false;
        }
        const command = read(request);
        if (command) {
            write(request, 0);
            handle(command);
        }
        write(base + 10, +signedIn);
        write(base + 11, +!!draft);
        if (!pending.length) return;
        const {type, text, tiles} = pending.shift();
        write(base + 8, page + 1);
        write(base + 9, pages.length);
        for (let i = 0; i < 198; i++) write(0xc810 + i, text.charCodeAt(i) || 0);
        if (tiles) {
            const bytes = atob(tiles);
            if (bytes.length !== 1152) throw new Error("Bad QR size");
            for (let i = 0; i < bytes.length; i++) write(0xc900 + i, bytes.charCodeAt(i));
            clearQR = true;
        }
        write(event, type);
    }
    return { tick, receive, finishEdit, events };
}

if (typeof module !== "undefined") module.exports = { createLink, pagesFor };
