#!/usr/bin/env python3
"""Build the Typo website into `site/dist/` (standard library only).

    python3 site/build.py
    python3 -m http.server -d site/dist 8000
"""
from __future__ import annotations

import html
import re
import shutil
from pathlib import Path

SITE = Path(__file__).resolve().parent
ROOT = SITE.parent
DIST = SITE / "dist"
REPO = "https://github.com/TheFreeIntelligenceCompany/typo"

# Documentation order: (source name, sidebar title).
DOCS = [
    ("index", "Get started"),
    ("using", "Using Typo"),
    ("models", "Models"),
    ("automation", "Scripts and editors"),
]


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


def expand(text: str) -> str:
    """Replace `{{shot:name|title}}` and `{{code:lang}}...{{/code}}` markers."""
    text = re.sub(r"\{\{shot:([\w-]+)\|([^}]*)\}\}", lambda m: console(m.group(1), m.group(2)), text)
    return re.sub(r"\{\{code:(\w*)\}\}\n(.*?)\n\{\{/code\}\}", lambda m: code_block(m.group(2), m.group(1)), text, flags=re.S)


def page(title: str, body: str, root: str, kind: str, description: str) -> str:
    template = (SITE / "pages" / "layout.html").read_text(encoding="utf-8")
    values = {"title": title, "body": body, "root": root, "kind": kind, "description": description, "repo": REPO}
    return re.sub(r"\{\{(title|body|root|kind|description|repo)\}\}", lambda m: values[m.group(1)], template)


def main() -> None:
    shutil.rmtree(DIST, ignore_errors=True)
    shutil.copytree(SITE / "assets", DIST / "assets")
    (DIST / ".nojekyll").touch()
    description = "Typo is a fast, lightweight coding agent for your terminal, in one native binary."

    home = expand((SITE / "pages" / "home.html").read_text(encoding="utf-8"))
    (DIST / "index.html").write_text(page("Typo: a small, fast coding agent", home, "./", "home", description), encoding="utf-8")

    (DIST / "docs").mkdir()
    for index, (name, title) in enumerate(DOCS):
        nav = "".join(
            f'<a href="{other}.html"{" aria-current=page" if other == name else ""}>{label}</a>' for other, label in DOCS)
        following = ""
        if index + 1 < len(DOCS):
            following = f'<p class="next"><a href="{DOCS[index + 1][0]}.html">Next: {DOCS[index + 1][1]} →</a></p>'
        article = expand(markdown((SITE / "docs" / f"{name}.md").read_text(encoding="utf-8")))
        body = (f'<div class="docs"><nav class="side" aria-label="Documentation">{nav}</nav>'
                f"<article>{article}{following}</article></div>")
        (DIST / "docs" / f"{name}.html").write_text(page(f"{title} · Typo", body, "../", "doc", description), encoding="utf-8")

    print(f"built {DIST}")


if __name__ == "__main__":
    main()
