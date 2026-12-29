# Website

Published to GitHub Pages by `.github/workflows/pages.yml`. No dependencies are
needed to build it.

```sh
python3 site/build.py
python3 -m http.server -d site/dist 8000
```

| Path | Contents |
|---|---|
| `pages/` | Page layout, plus the overview, scale and vision pages |
| `pages/llms.txt` | Install steps for a coding agent, published at the site's root; the home page's "Paste this into your coding agent" box points to it |
| `docs/` | Documentation pages (a small Markdown subset) |
| `data/` | Measured comparison numbers; charts are generated from them |
| `shots/` | A terminal screenshot as HTML, captured from the real binary |
| `tools/capture.py` | Regenerates `shots/` (needs `pyte` and a model API key) |
| `tools/benchmark.py` | Regenerates `data/benchmark.json` from release binaries (macOS) |

Update the pages and `llms.txt` when commands, defaults or requirements change.

## Writing pages

The site has two columns: a sidebar listed in `NAV` in `build.py`, and the page.
Put optional detail in a closed block:

```text
:::more Title
Markdown shown when opened.
:::
```

Never type a comparison number into a page. Use the `{{stats}}`, `{{charts:...}}`,
`{{fleet:...}}` and `{{scaletable}}` markers so the numbers come from the data.
