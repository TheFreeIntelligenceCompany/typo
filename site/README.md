# Website

Published to GitHub Pages by `.github/workflows/pages.yml`. No dependencies are
needed to build it.

```sh
python3 site/build.py
python3 -m http.server -d site/dist 8000
```

| Path | Contents |
|---|---|
| `pages/` | Page layout and landing page |
| `docs/` | Documentation pages (a small Markdown subset) |
| `shots/` | A terminal screenshot as HTML, captured from the real binary |
| `tools/capture.py` | Regenerates `shots/` (needs `pyte` and a model API key) |

Update the pages when commands, defaults or requirements change.

## Keep it small

The landing page is one column: headline, install command, one screenshot, three
points. There are four docs pages. Put optional detail in a closed block:

```text
:::more Title
Markdown shown when opened.
:::
```
