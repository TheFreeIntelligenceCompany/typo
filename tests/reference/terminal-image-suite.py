#!/usr/bin/env python3
"""Replay packages/tui/test/terminal-image.test.ts on Pi, then on the Rust port.

The upstream suite runs unchanged: it imports terminal-image.ts, components/image.ts
and utils.ts, and tests/reference/terminal-image-suite.mjs swaps those modules for a
shim whose results come from src/terminal_image.rs. The same node:test process runs
twice - once with Pi's TypeScript (recording every call) and once with the recorded
Rust answers - so the original assertions decide each case.
"""
import argparse
import json
import pathlib
import re
import runpy
import subprocess
import time

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SUITE = "packages/tui/test/terminal-image.test.ts"
SHIM = "tests/reference/terminal-image-suite.mjs"
ADAPTER = "terminal_image::tests::upstream_suite_adapter"
EVIDENCE = "src/terminal_image.rs::upstream_suite_adapter"
ARGV = [
    "node", "tests/reference/run-node-suite.mjs", "{suite}",
    "--shim", SHIM,
    "--", "{rust_tests}", ADAPTER, "--ignored", "--exact",
]
PRODUCTION_PATH = (
    "src/terminal_image.rs::render_image_in / encode_kitty / encode_iterm2 / image_fallback "
    "drive the same Kitty and iTerm2 escape sequences, cell sizing and OSC 8 links that "
    "Pi's TUI uses through src/terminal_image.rs; the Image component in the same module "
    "wraps them the way src/components/image.ts does"
)

# One honest check per literal case: the inputs and the value the assertion pins.
CHECKS = {
    "should detect iTerm2 image escape sequence at start of line":
        "is_image_line(\"\\x1b]1337;File=size=100,100;inline=1:base64encodeddata==\\x07\") is true",
    "should detect iTerm2 image escape sequence with text before it":
        "is_image_line(\"Some text \\x1b]1337;File=size=100,100;inline=1:base64data==\\x07 more text\") is true",
    "should detect iTerm2 image escape sequence in middle of long line":
        "is_image_line of a long line with an inline OSC 1337 payload in the middle is true",
    "should detect iTerm2 image escape sequence at end of line":
        "is_image_line(\"Regular text ending with \\x1b]1337;File=inline=1:base64data==\\x07\") is true",
    "should detect minimal iTerm2 image escape sequence":
        "is_image_line(\"\\x1b]1337;File=:\\x07\") is true, so an empty parameter list still detects",
    "should detect Kitty image escape sequence at start of line":
        "is_image_line of a transmission plus placement Kitty pair at column 0 is true",
    "should detect Kitty image escape sequence with text before it":
        "is_image_line(\"Output: \\x1b_Ga=T,f=100;data...\\x1b\\\\\\x1b_Gm=i=1;\\x1b\\\\\") is true",
    "should detect Kitty image escape sequence with padding":
        "is_image_line of a padded Kitty pair (leading and trailing spaces) is true",
    "should detect image sequences in very long lines (304k+ chars)":
        "is_image_line of a 300k+ character line holding an OSC 1337 payload is true without truncation",
    "should detect image sequences when terminal doesn't support images":
        "is_image_line(\"Read image file [image/jpeg]\\x1b]1337;File=inline=1:base64data==\\x07\") is true",
    "should detect image sequences with ANSI codes before them":
        "is_image_line(\"\\x1b[31mError output \\x1b]1337;File=inline=1:image==\\x07\") is true",
    "should detect image sequences with ANSI codes after them":
        "is_image_line of a Kitty pair followed by \\x1b[0m reset text is true",
    "should not detect images in plain text lines":
        "is_image_line(\"This is just a regular text line without any escape sequences\") is false",
    "should not detect images in lines with only ANSI codes":
        "is_image_line of SGR-coloured text (\\x1b[31m/\\x1b[32m) is false",
    "should not detect images in lines with cursor movement codes":
        "is_image_line(\"\\x1b[1A\\x1b[2KLine cleared and moved up\") is false",
    "should not detect images in lines with partial iTerm2 sequences":
        "is_image_line(\"Some text with ]1337;File but missing ESC at start\") is false",
    "should not detect images in lines with partial Kitty sequences":
        "is_image_line(\"Some text with _G but missing ESC at start\") is false",
    "should not detect images in empty lines": "is_image_line(\"\") is false",
    "should not detect images in lines with newlines only":
        "is_image_line(\"\\n\") and is_image_line(\"\\n\\n\") are both false",
    "should detect images when line has both Kitty and iTerm2 sequences":
        "a line holding a Kitty pair and an OSC 1337 payload is true",
    "should detect image in line with multiple text and image segments":
        "a line with two OSC 1337 payloads separated by text is true",
    "should not falsely detect image in line with file path containing keywords":
        "is_image_line(\"/path/to/File_1337_backup/image.jpg\") is false",
    "defaults to hyperlinks: false for unknown terminals":
        "detect_capabilities() with every capability env var unset yields hyperlinks false and images null",
    "applies environment overrides":
        "PI_HYPERLINKS=1/PI_IMAGE_PROTOCOL=kitty/PI_TRUE_COLOR=1 yields {kitty, true, true}; "
        "TERM_PROGRAM=iterm.app with PI_* = 0/none/0 yields {null, false, false}",
    "preserves auto-detection for auto environment overrides":
        "TERM_PROGRAM=ghostty with all three PI_* overrides set to auto still detects {kitty, true, true}",
    "applies and clears programmatic overrides":
        "setCapabilityOverrides({null,false,false}) makes get_capabilities() return that object; "
        "an empty override falls back to the detected {kitty, true, true}",
    "bypasses the tmux probe when hyperlinks are overridden":
        "inside tmux with PI_HYPERLINKS=1 the probe callback is never invoked and caps stay {kitty, true}",
    "enables hyperlinks under tmux when the client forwards them":
        "inside tmux with TERM_PROGRAM=ghostty a probe returning true gives hyperlinks true and images null",
    "disables hyperlinks under tmux when the client does not forward them":
        "the same environment with a probe returning false gives hyperlinks false and images null",
    "checks tmux capability when TERM starts with 'tmux'":
        "TERM=tmux-256color consults the probe: true gives hyperlinks true, false gives hyperlinks false",
    "forces hyperlinks: false when TERM starts with 'screen'":
        "TERM=screen-256color forces hyperlinks false and images null without probing",
    "enables hyperlinks for Ghostty": "TERM_PROGRAM=ghostty alone gives hyperlinks true",
    "does not disable Ghostty images solely because cmux is present":
        "TERM_PROGRAM=ghostty with CMUX_WORKSPACE_ID set keeps images kitty and hyperlinks true",
    "enables hyperlinks for Kitty": "KITTY_WINDOW_ID=1 gives hyperlinks true",
    "enables hyperlinks for WezTerm": "WEZTERM_PANE=0 gives hyperlinks true",
    "enables images and hyperlinks for Warp via TERM_PROGRAM":
        "TERM_PROGRAM=WarpTerminal gives {kitty, trueColor true, hyperlinks true}",
    "enables images and hyperlinks for Warp via WARP_SESSION_ID":
        "WARP_SESSION_ID alone gives {kitty, trueColor true, hyperlinks true}",
    "enables images and hyperlinks for Warp via WARP_TERMINAL_SESSION_UUID":
        "WARP_TERMINAL_SESSION_UUID alone gives {kitty, trueColor true, hyperlinks true}",
    "disables images for Warp inside tmux":
        "Warp inside tmux (TERM=tmux-256color) keeps hyperlinks true but drops images to null",
    "enables hyperlinks for iTerm2": "TERM_PROGRAM=iterm.app gives hyperlinks true",
    "enables hyperlinks for VSCode": "TERM_PROGRAM=vscode gives hyperlinks true",
    "enables Alacritty capabilities for Zed":
        "TERM_PROGRAM=zed yields exactly {images null, trueColor true, hyperlinks true}",
    "enables truecolor and hyperlinks for Windows Terminal outside multiplexers":
        "WT_SESSION with TERM=xterm-256color gives trueColor true, hyperlinks true, images null",
    "enables truecolor without hyperlinks for JetBrains terminal":
        "TERMINAL_EMULATOR=JetBrains-JediTerm gives trueColor true, hyperlinks false, images null",
    "does not inherit Windows Terminal truecolor through tmux":
        "WT_SESSION inside tmux with a false probe gives trueColor false, hyperlinks false, images null",
    "trusts explicit truecolor hints through tmux":
        "COLORTERM=truecolor inside tmux keeps trueColor true while hyperlinks stay false",
    "detects truecolor from direct-color TERM values": "TERM=xterm-direct gives trueColor true",
    "includes the decoded payload size in OSC 1337 metadata":
        "encode_i_term2(\"AAAA\", {width 2, height \"auto\"}) is "
        "\"\\x1b]1337;File=inline=1;size=3;width=2;height=auto:AAAA\\x07\" with the decoded length 3",
    "can request no terminal-side cursor movement":
        "encode_kitty(\"AAAA\", {columns 2, rows 2, moveCursor false}) starts with "
        "\"\\x1b_Ga=T,f=100,q=2,C=1,c=2,r=2;\"",
    "suppresses Kitty replies for delete commands":
        "delete_kitty_image(42) is \"\\x1b_Ga=d,d=I,i=42,q=2\\x1b\\\\\", "
        "delete_all_kitty_images() is \"\\x1b_Ga=d,d=A,q=2\\x1b\\\\\" and "
        "delete_all_kitty_placements() is \"\\x1b_Ga=d,d=a,q=2\\x1b\\\\\"",
    "preserves renderImage's default terminal-side cursor movement":
        "render_image of 20x20 px on 10x10 cells at maxWidthCells 2 gives rows 2 and no \",C=1,\"",
    "can opt renderImage into no terminal-side cursor movement":
        "the same call with moveCursor false gives rows 2 and a sequence containing \",C=1,\"",
    "registers metadata and crops a partially visible placement":
        "render_image 100x100 px, maxWidthCells 3, imageId 42 registers "
        "{imageId 42, columns 3, rows 3, widthPx 100, heightPx 100} and crop(2, 1) contains \"y=66,h=34,r=1\"",
    "creates placement-only commands for uploaded and cropped images":
        "an 8192-byte transmission cropped at row 2 of 3 yields transmissionBytes line.length-10, "
        "estimatedDecodedBytes 40000 and sequence \"\\x1b_Ga=p,q=2,C=1,c=3,i=42,y=66,h=34,r=1\\x1b\\\\\"",
    "honors maxHeightCells by reducing rendered width":
        "render_image 10x100 px with maxHeightCells 5 gives rows 5 and a sequence containing \",c=1,r=5\"",
    "caps Image component height to a square pixel box by default":
        "Image(10x100 px, maxWidthCells 10).render(12) yields 5 lines and \",c=1,r=5\" on the first",
    "places image sequence on first line with empty padding rows":
        "Image(20x20 px, maxWidthCells 2).render(4) starts with \\x1b_G, carries \",C=1,\" and \",i=<allocated id>\", "
        "ends with \\x1b\\\\ and pads with a single empty line",
    "truncates long image fallback lines to render width":
        "a very long home-prefixed filename rendered at width 40 keeps visible width <= 40 and shows both \"...\" and \"~\"",
    "reserves at least one Kitty row for thin images":
        "render_image 1200x12 px at 9x18 cells, maxWidthCells 60 gives rows 1 and \",c=60,r=1;\"",
    "keeps Kitty placement, reserved lines, and cropping metadata consistent across width changes":
        "Image(615x86, maxWidthCells 60, imageId 8938).render(62) reserves 4 lines with \",c=60,r=4,i=8938;\", "
        "registers the 615x86 metadata, crops to \"y=21,h=44,r=2\" and re-renders at 32 as 2 lines of \",c=30,r=2,i=8938;\"",
    "keeps the ceiling placement when rounding down would increase distortion":
        "render_image 615x86 px at 15x28 cells, maxWidthCells 60 keeps the ceiling: rows 5 and \",c=60,r=5;\"",
    "keeps height-limited Kitty columns, reservations, and crop metadata consistent":
        "Image(400x900, maxWidthCells 30, imageId 8938).render(32) gives 15 lines of \",c=13,r=15,i=8938;\", "
        "crops to \"y=60,h=120,r=2\" and re-renders at 22 as 10 lines of \",c=9,r=10,i=8938;\"",
    "chooses thin Kitty widths by proportions while keeping at least one column":
        "at 1x1 cells with maxWidthCells 30 and maxHeightCells 10, widths 1, 140 and 149 give columns 1, 1 and 2 "
        "(always at least one) with rows 10",
    "keeps iTerm2's ceiling width when height-limited":
        "render_image 400x900 px at 14x28 cells, maxWidthCells 30/maxHeightCells 15 gives 14 columns, 15 rows and "
        "\"\\x1b]1337;File=inline=1;size=3;width=14;height=auto:AAAA\\x07\"",
    "keeps iTerm2's ceiling-based reserved lines and cursor offset":
        "Image(615x86, maxWidthCells 60).render(62) is four empty lines followed by "
        "\"\\x1b[4A\\x1b]1337;File=inline=1;size=3;width=60;height=auto:AAAA\\x07\"",
    "shortens home-prefixed absolute paths without hyperlinks":
        "image_fallback(\"image/png\", 1280x720, ~/.pi/agent/shot.png) is "
        "\"[Image: ~/.pi/agent/shot.png [image/png] 1280x720]\"",
    "wraps shortened absolute paths in OSC 8 file links when hyperlinks are enabled":
        "with hyperlinks enabled the 10x10 fallback contains \"\\x1b]8;;file://\" plus the absolute path and its "
        "visible text is \"[Image: ~/.pi/agent/shot.png [image/png] 10x10]\"",
    "leaves bare basenames unchanged and does not hyperlink them":
        "a bare \"clankolas.png\" yields \"[Image: clankolas.png [image/png] 1x1]\" with no \"\\x1b]8;\"",
    "omits filename segment when not provided":
        "image_fallback(\"image/png\", 8x6) is \"[Image: [image/png] 8x6]\"",
    "wraps text in OSC 8 open and close sequences":
        "hyperlink(\"click me\", \"https://example.com\") is "
        "\"\\x1b]8;;https://example.com\\x1b\\\\click me\\x1b]8;;\\x1b\\\\\"",
    "preserves ANSI styling inside the hyperlink":
        "a styled \"click me\" keeps its SGR bytes inside the OSC 8 open/close pair",
    "works with empty text":
        "hyperlink(\"\", \"https://example.com\") is the open sequence followed by the close sequence",
    "works with file:// URIs":
        "hyperlink(\"README.md\", \"file:///home/user/README.md\") contains both the URI and the text",
}


def tap_count(tap, key):
    match = re.search(rf"^# {key} (\d+)$", tap, flags=re.MULTILINE)
    if match is None:
        raise SystemExit(f"oracle TAP has no '{key}' counter:\n{tap}")
    return int(match.group(1))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=pathlib.Path, help="built pinned Pi checkout")
    parser.add_argument("--output", required=True, type=pathlib.Path, help="candidate report path")
    args = parser.parse_args()
    inventory = runpy.run_path(str(HERE / "reconcile_upstream_cases.py"))
    start = time.monotonic()
    upstream = args.upstream.resolve()
    source = (upstream / SUITE).resolve()
    if (not source.is_relative_to(upstream) or source.relative_to(upstream).as_posix() != SUITE
            or not any(SUITE.startswith(f"packages/{tree}/") for tree in inventory["TREES"])):
        parser.error("expected a repository-relative upstream suite path")
    pin = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if pin != inventory["PI_REVISION"]:
        parser.error("expected the pinned Pi checkout")
    subprocess.run(["git", "-C", upstream, "ls-files", "--error-unmatch", "--", SUITE],
                   stdout=subprocess.DEVNULL, check=True)
    subprocess.run(["git", "-C", upstream, "diff", "--quiet", pin, "--", SUITE], check=True)
    if not (ROOT / EVIDENCE.split("::")[0]).is_file():
        parser.error("repository evidence path must exist")

    # 1. Oracle: the untouched upstream suite on Pi's TypeScript.
    oracle = subprocess.run(["node", "--test", "--test-reporter=tap", str(source)],
                            cwd=upstream / "packages/tui", capture_output=True, text=True)
    if oracle.returncode != 0:
        raise SystemExit(f"oracle suite failed:\n{oracle.stdout}{oracle.stderr}")
    tests, passed = tap_count(oracle.stdout, "tests"), tap_count(oracle.stdout, "pass")
    for counter in ("fail", "cancelled", "skipped", "todo"):
        if tap_count(oracle.stdout, counter):
            raise SystemExit(f"oracle suite reported {counter} cases:\n{oracle.stdout}")
    if tests != passed or tests != len(CHECKS):
        raise SystemExit(f"oracle ran {tests} cases, {passed} passed, review memo documents {len(CHECKS)}")
    oracle_seconds = round(time.monotonic() - start, 3)

    # 2. Same suite, same assertions, with Pi's modules replaced by the Rust port.
    setup_start = time.monotonic()
    exe = runpy.run_path(str(HERE / "run-reviewed-suites.py"))["cargo_binary"](["test", "--no-run"])
    setup_seconds = round(time.monotonic() - setup_start, 3)
    command = [part.format(suite=str(source), rust_tests=exe) for part in ARGV]
    result = json.loads(subprocess.check_output(command, cwd=ROOT, text=True))

    # 3. Every literal case must register exactly once, mapped to its source line.
    literal_cases = inventory["extract_cases"](source)
    literals = set(literal_cases)
    registrations = result["registrations"]
    seen = {(row["title"], row["line"]) for row in registrations}
    if len(registrations) != len(seen):
        raise SystemExit("duplicate registrations in the shim replay")
    if seen != literals:
        missing = sorted(literals - seen)
        extra = sorted(seen - literals)
        raise SystemExit(f"registration mismatch; missing={missing} extra={extra}")
    # The runner reports per-case call tallies by full name ("describe > case").
    titles = {row["fullName"]: row["title"] for row in registrations}
    counts = {}
    for full_name, calls in result["cases"]:
        if full_name not in titles:
            raise SystemExit(f"call tally for an unregistered case: {full_name}")
        counts[titles[full_name]] = calls
    unmapped = [title for title, _ in literal_cases if counts.get(title, 0) < 1]
    if unmapped:
        raise SystemExit(f"cases that never reached the adapter: {unmapped}")
    unknown = sorted(set(counts) - {title for title, _ in literal_cases})
    if unknown:
        raise SystemExit(f"adapter calls outside a literal case: {unknown}")

    cases = [{"title": title, "line": line, "status": "verified",
              "evidence": EVIDENCE, "check": CHECKS[title]}
             for title, line in literal_cases]
    report = {
        "suite": SUITE,
        "pin": pin,
        "argv": ARGV,
        "cases": cases,
        "generated_cases": [],
        "runner_milliseconds": result["milliseconds"],
        "seconds": round(time.monotonic() - start, 3),
        "command": " ".join(part.format(upstream=upstream, suite=SUITE, rust_tests="{rust_tests}")
                           for part in ARGV),
        "production_path": PRODUCTION_PATH,
        "skipped": 0,
        "generated": 0,
        "setup_seconds": setup_seconds,
        "oracle_milliseconds": round(oracle_seconds * 1000),
        "notes": [
            "The suite runs unmodified. tests/reference/terminal-image-suite.mjs binds the nineteen "
            "terminal-image.ts exports, the Image component and visibleWidth to "
            "src/terminal_image.rs, so Pi's own assertions decide every case.",
            "Pass 1 runs the suite against Pi's TypeScript and records each call with its environment "
            "snapshot; pass 2 replays the recorded Rust answers through the same assertions. The runner "
            "fails on a skipped test, an empty call list or a case whose call count changes.",
            "detectCapabilities is the only probe-owning API: both passes resolve the injected probe once, "
            "and the adapter independently recomputes whether Pi would invoke it from the recorded "
            "environment, so tmux probing cannot pass by luck.",
            "Kitty image ids are allocated by the adapter, so image placement cases assert the id that "
            "render_image returned rather than a fixed number (the 8938 cases pin an explicit id).",
            f"Oracle: node --test --test-reporter=tap {SUITE} reported {passed}/{tests} passing with no "
            f"skips, todos or failures in {oracle_seconds}s.",
        ],
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n")
    print(f"{len(cases)} verified cases, {sum(counts.values())} adapter calls, "
          f"{result['milliseconds']} ms, report {args.output}")


if __name__ == "__main__":
    main()
