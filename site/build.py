#!/usr/bin/env python3
"""Build the Typo website into `site/dist/` (standard library only).

    python3 site/build.py
    python3 -m http.server -d site/dist 8000
"""
from __future__ import annotations

import html
import json
import re
import shutil
from pathlib import Path

SITE = Path(__file__).resolve().parent
ROOT = SITE.parent
DIST = SITE / "dist"
REPO = "https://github.com/TheFreeIntelligenceCompany/typo"
URL = "https://thefreeintelligencecompany.github.io/typo"

# Sidebar: groups of (output path without ".html", title). Sources live in
# `pages/` for the top group and `docs/` for the documentation.
NAV = [
    ("Typo", [("index", "Overview"), ("scale", "Many agents"), ("vision", "Vision")]),
    ("Docs", [("docs/index", "Get started"), ("docs/using", "Using Typo"), ("docs/models", "Models"),
              ("docs/automation", "Scripts and editors")]),
]
BENCH = json.loads((SITE / "data" / "benchmark.json").read_text(encoding="utf-8"))
NAMES = {"typo": "Typo", "pi": "Pi", "opencode": "OpenCode"}
# metric: (title, unit)
METRICS = {
    "rss_mib": ("Memory per idle agent", "MiB"),
    "ready_ms": ("Time until ready", "ms"),
    "binary_mb": ("Size of the program", "MB"),
    "fleet_20.rss_mib": ("Memory for 20 idle agents", "MiB"),
    "fleet_20.ready_seconds": ("Time until all 20 are ready", "s"),
}


def inline(text: str) -> str:
    codes: list[str] = []

    def stash(match: re.Match) -> str:
        codes.append(f"<code>{html.escape(match.group(1))}</code>")
        return f"\x00{len(codes) - 1}\x00"

    text = re.sub(r"`([^`]+)`", stash, text)
    text = html.escape(text, quote=False)
    text = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)", lambda m: f'<a href="{m.group(2)}">{m.group(1)}</a>', text)
    text = re.sub(r"\*\*([^*]+)\*\*", r"<strong>\1</strong>", text)
    return re.sub(r"\x00(\d+)\x00", lambda m: codes[int(m.group(1))], text)


def slug(text: str) -> str:
    return re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-")


def code_block(source: str, language: str) -> str:
    return (f'<div class="code"><div class="head"><span>{html.escape(language)}</span>'
            '<button class="copy" type="button">Copy</button></div>'
            f"<pre><code>{html.escape(source)}</code></pre></div>")


def markdown(source: str) -> str:
    """Convert the small Markdown subset used by the docs pages."""
    lines, out, i = source.split("\n"), [], 0
    special = re.compile(r"^(```|:::|#{1,3} |\||- |\d+\. |> )")
    while i < len(lines):
        line = lines[i]
        if line.startswith(":::more "):
            # Optional detail stays closed until the reader asks for it.
            body, i = [], i + 1
            while lines[i] != ":::":
                body.append(lines[i])
                i += 1
            out.append(f"<details><summary>{inline(line[8:])}</summary>{markdown(chr(10).join(body))}</details>")
            i += 1
        elif line.startswith("```"):
            body, i = [], i + 1
            while not lines[i].startswith("```"):
                body.append(lines[i])
                i += 1
            out.append(code_block("\n".join(body), line[3:].strip()))
            i += 1
        elif m := re.match(r"^(#{1,3}) (.*)", line):
            level, text = len(m.group(1)), m.group(2)
            out.append(f'<h{level} id="{slug(text)}">{inline(text)}</h{level}>')
            i += 1
        elif line.startswith("|"):
            rows = []
            while i < len(lines) and lines[i].startswith("|"):
                rows.append([c.strip() for c in re.split(r"(?<!\\)\|", lines[i].strip()[1:-1])])
                i += 1
            cells = lambda row, tag: "".join(f"<{tag}>{inline(c.replace(chr(92) + '|', '|'))}</{tag}>" for c in row)
            body = "".join(f"<tr>{cells(r, 'td')}</tr>" for r in rows[2:])
            out.append(f'<div class="table"><table><thead><tr>{cells(rows[0], "th")}</tr></thead><tbody>{body}</tbody></table></div>')
        elif m := re.match(r"^(- |\d+\. )", line):
            tag, marker = ("ul", r"^- ") if line.startswith("- ") else ("ol", r"^\d+\. ")
            items = []
            while i < len(lines) and re.match(marker, lines[i]):
                item = re.sub(marker, "", lines[i])
                i += 1
                while i < len(lines) and lines[i].startswith("  "):
                    item += " " + lines[i].strip()
                    i += 1
                items.append(f"<li>{inline(item)}</li>")
            out.append(f"<{tag}>{''.join(items)}</{tag}>")
        elif line.startswith("> "):
            quote = []
            while i < len(lines) and lines[i].startswith("> "):
                quote.append(lines[i][2:])
                i += 1
            out.append(f"<blockquote>{inline(' '.join(quote))}</blockquote>")
        elif not line.strip():
            i += 1
        else:
            paragraph = [line]
            i += 1
            while i < len(lines) and lines[i].strip() and not special.match(lines[i]):
                paragraph.append(lines[i])
                i += 1
            out.append(f"<p>{inline(' '.join(paragraph))}</p>")
    return "\n".join(out)


def console(name: str, title: str) -> str:
    screen = (SITE / "shots" / f"{name}.html").read_text(encoding="utf-8").rstrip("\n")
    return (f'<figure class="console"><figcaption><i></i><i></i><i></i><span>{html.escape(title)}</span></figcaption>'
            f'<div class="screen"><pre>{screen}</pre></div></figure>')


def value(tool: str, metric: str) -> float:
    found = BENCH["tools"][tool]
    for key in metric.split("."):
        found = found[key]
    return found


def amount(number: float, unit: str) -> str:
    if unit == "s":
        return f"{number:.1f} s"
    if unit == "MiB" and number >= 1024:
        return f"{number / 1024:.1f} GiB"
    return f"{number:,.0f} {unit}"


def stats() -> str:
    """The three headline numbers, with how many times larger the others are."""
    tiles = []
    for metric, label, word in (("rss_mib", "memory per agent", "less than"), ("ready_ms", "to be ready", "faster than"),
                                ("binary_mb", "program size", "smaller than")):
        mine = value("typo", metric)
        others = " · ".join(f"<b>{value(t, metric) / mine:.0f}×</b> {word} {NAMES[t]}" for t in ("pi", "opencode"))
        tiles.append(f'<div class="stat"><strong>{amount(mine, METRICS[metric][1])}</strong><span>{label}</span><small>{others}</small></div>')
    return f'<div class="stats">{"".join(tiles)}</div>'


def chart(metric: str) -> str:
    """Horizontal bars: Typo in the accent colour, the others in grey, every bar labelled."""
    title, unit = METRICS[metric]
    largest = max(value(t, metric) for t in NAMES)
    rows = []
    for tool, name in NAMES.items():
        number = value(tool, metric)
        label = amount(number, unit)
        rows.append(f'<div class="bar {tool}" title="{name} {BENCH["tools"][tool]["version"]}: {label}">'
                    f'<span>{name}</span><i><b style="width:{max(number / largest * 100, 0.6):.2f}%"></b></i><em>{label}</em></div>')
    return f'<figure class="chart"><figcaption>{title} <small>shorter is better</small></figcaption>{"".join(rows)}</figure>'


def method() -> str:
    versions = ", ".join(f'{NAMES[t]} {BENCH["tools"][t]["version"]}' for t in NAMES)
    script = f"{REPO}/blob/main/site/tools/benchmark.py"
    data = f"{REPO}/blob/main/site/data/benchmark.json"
    return markdown(f""":::more How we measured
{versions}: official release builds on an {BENCH["machine"]} with {BENCH["memory_gib"]} GiB, {BENCH["os"]}, {BENCH["date"]}. No model was called.

Each ran headless (`--mode rpc` for Typo and Pi, `serve` for OpenCode, which starts a web server and so does somewhat different work) with an empty home folder and no extensions installed. JavaScript extensions and MCP tools make Typo start Node.js, which adds memory. Memory is resident memory three seconds after the agent was ready. Ready time is the median of 5 starts. Program size is the main executable. Results will differ on other machines. [Script]({script}) · [Raw results]({data})
:::""")


def scale_table() -> str:
    rows = "\n".join(
        f'| {value("typo", f"fleet_{n}.agents"):.0f} | {amount(value("typo", f"fleet_{n}.rss_mib"), "MiB")} | {value("typo", f"fleet_{n}.ready_seconds"):.1f} s |'
        for n in (20, 100, 300))
    return markdown(f"| Idle Typo agents | Memory | All ready in |\n|---|---|---|\n{rows}")


def ask_agent() -> str:
    """The box whose text installs Typo from inside another coding agent."""
    prompt = f"Install Typo on this computer. Read {URL}/llms.txt and follow it, then show me how to start."
    return ('<div class="code ask"><div class="head"><strong>Paste this into your coding agent</strong>'
            '<button class="copy" type="button">Copy</button></div>'
            f"<pre><code>{html.escape(prompt)}</code></pre>"
            "<p>Works in Claude Code, Codex, Cursor or any agent that can run commands.</p></div>")


def expand(text: str) -> str:
    """Replace `{{...}}` markers in rendered pages with screenshots and measured numbers."""
    makers = {
        "shot": lambda a: console(*a.split("|", 1)),
        "stats": lambda a: stats(),
        "charts": lambda a: f'<div class="charts">{"".join(chart(m) for m in a.split(","))}</div>',
        "method": lambda a: method(),
        "askagent": lambda a: ask_agent(),
        "scaletable": lambda a: scale_table(),
        "fleet": lambda a: amount(value(a.split(":")[0], f"fleet_{a.split(':')[1]}.rss_mib"), "MiB"),
    }
    # A marker on its own line becomes a block, so drop the paragraph around it.
    text = re.sub(r"<p>(\{\{[a-z]+(?::[^}]*)?\}\})</p>", r"\1", text)
    return re.sub(r"\{\{([a-z]+)(?::([^}]*))?\}\}", lambda m: makers[m.group(1)](m.group(2) or ""), text)


def page(title: str, body: str, root: str) -> str:
    template = (SITE / "pages" / "layout.html").read_text(encoding="utf-8")
    description = "Typo is a small, fast coding agent built to run by the hundred."
    values = {"title": title, "body": body, "root": root, "description": description, "repo": REPO}
    return re.sub(r"\{\{(title|body|root|description|repo)\}\}", lambda m: values[m.group(1)], template)


def sidebar(current: str, root: str) -> str:
    groups = []
    for heading, entries in NAV:
        links = "".join(
            f'<a href="{root}{path}.html"{" aria-current=page" if path == current else ""}>{label}</a>'
            for path, label in entries)
        groups.append(f"<div><p>{heading}</p>{links}</div>")
    return f'<nav class="side" aria-label="Site">{"".join(groups)}</nav>'


def main() -> None:
    shutil.rmtree(DIST, ignore_errors=True)
    shutil.copytree(SITE / "assets", DIST / "assets")
    (DIST / "docs").mkdir()
    (DIST / ".nojekyll").touch()
    shutil.copy(SITE / "pages" / "llms.txt", DIST / "llms.txt")
    order = [entry for _, entries in NAV for entry in entries]
    for index, (path, title) in enumerate(order):
        source = SITE / (f"{path}.md" if path.startswith("docs/") else f"pages/{path}.md")
        root = "../" if "/" in path else "./"
        following = ""
        if index + 1 < len(order):
            target, label = order[index + 1]
            following = f'<p class="next"><a href="{root}{target}.html">Next: {label} →</a></p>'
        article = expand(markdown(source.read_text(encoding="utf-8")))
        body = f'<div class="layout">{sidebar(path, root)}<article>{article}{following}</article></div>'
        name = "Typo: a coding agent small enough to run by the hundred" if path == "index" else f"{title} · Typo"
        (DIST / f"{path}.html").write_text(page(name, body, root), encoding="utf-8")
    print(f"built {DIST}")


if __name__ == "__main__":
    main()
