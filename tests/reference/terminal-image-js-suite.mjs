// Behavioral suite for the vendored JavaScript terminal-image module and the
// Image component exposed through the pi-tui compatibility module.
import assert from "node:assert/strict";
import test from "node:test";

import {
    calculateImageCellSize,
    encodeITerm2,
    encodeKitty,
    getCapabilities,
    getCellDimensions,
    getImageDimensions,
    getKittyImageMetadata,
    getKittyImagePlacement,
    imageFallback,
    isImageLine,
    renderImage,
    resetCapabilitiesCache,
    setCapabilities,
    setCapabilityOverrides,
    setCellDimensions,
    setHostTerminalCapabilities,
    Image,
} from "../../src/extensions/terminal-image.mjs";

const PNG_1X1 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
const SGR = /\x1b\[[0-9;]*m/g;

function environment(overrides) {
    const saved = { ...process.env };
    for (const name of Object.keys(process.env)) {
        if (/^(TERM|TERM_PROGRAM|COLORTERM|KITTY_WINDOW_ID|GHOSTTY_RESOURCES_DIR|WEZTERM_PANE|WARP_|ITERM_|WT_SESSION|TERMINAL_EMULATOR|TMUX|PI_IMAGE_PROTOCOL|PI_TRUE_COLOR|PI_HYPERLINKS)/.test(name)) {
            delete process.env[name];
        }
    }
    Object.assign(process.env, overrides);
    resetCapabilitiesCache();
    setCapabilityOverrides({});
    return () => {
        for (const name of Object.keys(process.env)) delete process.env[name];
        Object.assign(process.env, saved);
        resetCapabilitiesCache();
        setCapabilityOverrides({});
    };
}

function withEnvironment(overrides, body) {
    const restore = environment(overrides);
    try { return body(); } finally { restore(); }
}

test("unknown terminals have no images and no hyperlinks", () => {
    withEnvironment({ TERM: "xterm-256color" }, () => {
        assert.deepEqual(getCapabilities(), { images: null, trueColor: false, hyperlinks: false });
    });
});

test("Kitty and iTerm2 environments negotiate their protocols", () => {
    withEnvironment({ KITTY_WINDOW_ID: "1", TERM: "xterm-kitty" }, () => {
        assert.deepEqual(getCapabilities(), { images: "kitty", trueColor: true, hyperlinks: true });
    });
    withEnvironment({ ITERM_SESSION_ID: "abc", TERM_PROGRAM: "iTerm.app" }, () => {
        assert.deepEqual(getCapabilities(), { images: "iterm2", trueColor: true, hyperlinks: true });
    });
});

test("tmux disables images and asks the client about hyperlinks", () => {
    withEnvironment({ TMUX: "/tmp/tmux", TERM: "tmux-256color", COLORTERM: "truecolor" }, () => {
        assert.deepEqual(getCapabilities(), { images: null, trueColor: true, hyperlinks: false });
    });
});

test("screen disables images and hyperlinks", () => {
    withEnvironment({ TERM: "screen-256color", COLORTERM: "24bit" }, () => {
        assert.deepEqual(getCapabilities(), { images: null, trueColor: true, hyperlinks: false });
    });
});

test("PI_* overrides win over terminal detection", () => {
    withEnvironment({ PI_IMAGE_PROTOCOL: "iterm2", PI_TRUE_COLOR: "0", PI_HYPERLINKS: "0", KITTY_WINDOW_ID: "1" }, () => {
        assert.deepEqual(getCapabilities(), { images: "iterm2", trueColor: false, hyperlinks: false });
    });
});

test("programmatic and host overrides replace the cached snapshot", () => {
    withEnvironment({ KITTY_WINDOW_ID: "1" }, () => {
        setCapabilityOverrides({ images: null, trueColor: false, hyperlinks: false });
        assert.deepEqual(getCapabilities(), { images: null, trueColor: false, hyperlinks: false });
        setCapabilityOverrides({});
        resetCapabilitiesCache();
        assert.deepEqual(getCapabilities(), { images: "kitty", trueColor: true, hyperlinks: true });
        setHostTerminalCapabilities({ images: "iterm2", trueColor: true, hyperlinks: false });
        assert.deepEqual(getCapabilities(), { images: "iterm2", trueColor: true, hyperlinks: false });
        setHostTerminalCapabilities({ images: null, trueColor: false, hyperlinks: false });
        assert.deepEqual(getCapabilities(), { images: null, trueColor: false, hyperlinks: false });
    });
});

test("Kitty encoding chunks payloads and can disable cursor movement", () => {
    assert.equal(encodeKitty("AAAA", { columns: 2, rows: 2, moveCursor: false }),
        "\x1b_Ga=T,f=100,q=2,C=1,c=2,r=2;AAAA\x1b\\");
    const chunked = encodeKitty("A".repeat(5000), { columns: 1, rows: 1 });
    assert.ok(chunked.startsWith("\x1b_Ga=T,f=100,q=2,c=1,r=1,m=1;" + "A".repeat(4096) + "\x1b\\"));
    assert.ok(chunked.endsWith("\x1b_Gm=0;" + "A".repeat(904) + "\x1b\\"));
});

test("iTerm2 encoding includes decoded size, dimensions and inline mode", () => {
    assert.equal(encodeITerm2("AAAA", { width: 2, height: "auto" }),
        "\x1b]1337;File=inline=1;size=3;width=2;height=auto:AAAA\x07");
});

test("PNG dimensions are read from the base64 payload", () => {
    assert.deepEqual(getImageDimensions(PNG_1X1, "image/png"), { widthPx: 1, heightPx: 1 });
});

test("renderImage sizes Kitty cells and registers placement metadata", () => {
    withEnvironment({ KITTY_WINDOW_ID: "1" }, () => {
        setCellDimensions({ widthPx: 10, heightPx: 10 });
        const rendered = renderImage(PNG_1X1, { widthPx: 20, heightPx: 20 }, { maxWidthCells: 2, imageId: 42 });
        assert.equal(rendered.columns, 2);
        assert.equal(rendered.rows, 2);
        assert.match(rendered.sequence, /^\x1b_Ga=T,f=100,q=2,c=2,r=2,i=42;/);
        assert.deepEqual(getKittyImageMetadata(rendered.sequence), {
            imageId: 42, columns: 2, rows: 2, widthPx: 20, heightPx: 20,
        });
        const placement = getKittyImagePlacement(rendered.sequence);
        assert.equal(placement.imageId, 42);
        assert.equal(placement.sequence, "\x1b_Ga=p,q=2,c=2,r=2,i=42\x1b\\");
    });
});

test("renderImage sizes iTerm2 cells without Kitty distortion compensation", () => {
    withEnvironment({ ITERM_SESSION_ID: "abc" }, () => {
        setCellDimensions({ widthPx: 14, heightPx: 28 });
        const rendered = renderImage(PNG_1X1, { widthPx: 400, heightPx: 900 },
            { maxWidthCells: 30, maxHeightCells: 15 });
        assert.equal(rendered.columns, 14);
        assert.equal(rendered.rows, 15);
        assert.match(rendered.sequence, /^\x1b\]1337;File=inline=1;size=68;width=14;height=auto:/);
    });
});

test("Image reserves rows and uses C=1 for Kitty", () => {
    withEnvironment({ KITTY_WINDOW_ID: "1" }, () => {
        setCellDimensions({ widthPx: 10, heightPx: 10 });
        const image = new Image(PNG_1X1, "image/png", { fallbackColor: text => text },
            { maxWidthCells: 2 });
        const lines = image.render(4);
        assert.equal(lines.length, 2);
        assert.match(lines[0], /^\x1b_Ga=T,f=100,q=2,C=1,c=2,r=2,i=\d+;/);
        assert.equal(lines[1], "");
    });
});

test("Image emits the cursor-up prefix on the last iTerm2 row", () => {
    withEnvironment({ ITERM_SESSION_ID: "abc" }, () => {
        setCellDimensions({ widthPx: 9, heightPx: 18 });
        const image = new Image(PNG_1X1, "image/png", { fallbackColor: text => text },
            { maxWidthCells: 60 }, { widthPx: 615, heightPx: 86 });
        const lines = image.render(62);
        assert.deepEqual(lines, ["", "", "", "", "\x1b[4A\x1b]1337;File=inline=1;size=68;width=60;height=auto:" + PNG_1X1 + "\x07"]);
    });
});

test("Image falls back to a truncated textual indicator without a protocol", () => {
    withEnvironment({ TERM: "xterm-256color" }, () => {
        setCellDimensions({ widthPx: 9, heightPx: 18 });
        const image = new Image(PNG_1X1, "image/png", { fallbackColor: text => `\x1b[2m${text}\x1b[0m` },
            { maxWidthCells: 60 });
        const lines = image.render(40);
        assert.equal(lines.length, 1);
        assert.equal(lines[0].replace(SGR, ""), "[Image: [image/png] 1x1]");
        assert.ok(lines[0].length < 60);
    });
});

test("imageFallback links absolute paths only when OSC 8 is available", () => {
    withEnvironment({ TERM_PROGRAM: "ghostty" }, () => {
        const linked = imageFallback("image/png", { widthPx: 10, heightPx: 10 }, "/Users/me/shot.png");
        assert.match(linked, /^\[Image: \x1b\]8;;file:\/\/\/Users\/me\/shot\.png\x1b\\\/Users\/me\/shot\.png\x1b\]8;;\x1b\\ \[image\/png\] 10x10\]$/);
    });
    withEnvironment({ TERM: "xterm-256color" }, () => {
        assert.equal(imageFallback("image/png", { widthPx: 10, heightPx: 10 }, "/Users/me/shot.png"),
            "[Image: /Users/me/shot.png [image/png] 10x10]");
        assert.equal(imageFallback("image/png", undefined, "shot.png"), "[Image: shot.png [image/png]]");
    });
});

test("isImageLine recognizes both protocols anywhere in a line", () => {
    assert.equal(isImageLine("\x1b_Ga=T,f=100;AAAA\x1b\\"), true);
    assert.equal(isImageLine("before \x1b]1337;File=inline=1:AAAA\x07 after"), true);
    assert.equal(isImageLine("\x1b[31mplain\x1b[0m"), false);
});

test("calculateImageCellSize keeps thin images at one row and column", () => {
    setCellDimensions({ widthPx: 9, heightPx: 18 });
    const size = calculateImageCellSize({ widthPx: 1200, heightPx: 12 }, 60, undefined,
        { widthPx: 9, heightPx: 18 });
    assert.deepEqual(size, { columns: 60, rows: 1 });
});
