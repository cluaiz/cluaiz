<!-- name: Docs tooling
description: Scripts that check the Engine docs, draw their images and build the docs index. -->

# Docs tooling (`docs/tools/`)

Checks for the Engine docs. Not shown on the website (only pages listed in `docs/registry.json` are).

| File | What it does |
|---|---|
| [`make_images.py`](make_images.py) | Turns each figure into an HTML page (cards are HTML so text wraps, arrows are SVG), renders it in headless Chrome or Edge through Playwright and saves a PNG into `docs/assets/<topic>/`. Warns when a card's text does not fit (`TEXT OVERFLOWS`). Needs `pip install playwright pillow` and Chrome, Edge or `playwright install chromium` |
| [`figures.py`](figures.py) | Every figure as a layout: cards with an icon, decision diamonds, frames, arrows, header and footer, in CSS pixels on a 1096 px canvas. A new figure is one function added to `FIGURES` |
| [`icons/`](icons/) | The Lucide icons the figures use (ISC licence, `icons/LICENSE`) |
| [`check_docs.py`](check_docs.py) | Every page in `docs/registry.json` exists and slugs are unique; every relative link and `#heading` anchor in `docs/**/*.md`, `README.md` and every folder README (outside build caches, submodules, and separate checkouts in `.claude/worktrees`) resolves; no page links a local machine path; `docs/index.*` is up to date and every page and folder README has its name and description. No network, no dependencies |
| [`check_calls.py`](check_calls.py) | Every CEP method of an earlier release still takes and answers what it did: `test/cep/calls/<version>.json` against `docs/api/cep/openrpc.json`. It names a method, parameter, type, value or answer field that is gone, a parameter that is a must now and a right that is harder to get. Adding is free. No network, no dependencies |
| [`gifs/`](gifs/) | Terminal recordings as [VHS](https://github.com/charmbracelet/vhs) scripts (`.tape`): each writes one GIF into `docs/assets/<topic>/` in black, white and greys. Run `vhs docs/tools/gifs/<name>.tape` from the repository root with `CLUAIZ_HOME` set to a test home that has the model the script names (never your own home). Needs `vhs` and `ttyd` (`winget install charmbracelet.vhs tsl0922.ttyd`) and `ffmpeg`. `gifs/tour/` holds the receipt image and Word file that `tour.tape` uses |
| [`build_index.py`](build_index.py) | Writes [`docs/index.json`](../index.json) and [`docs/index.md`](../index.md): one row per git-tracked docs page and folder README with title, description, kind, path and whether the file has its own metadata (the top comment `<!-- name: ... description: ... -->`; generated CEP pages use their front matter `method`/`summary`). Without metadata it takes the first heading and paragraph. Run it after adding, moving or describing a page; `--check` exits 1 when the files are stale |

Images: `python docs/tools/make_images.py` redraws all of them; `python docs/tools/make_images.py kv-reuse` redraws
the ones whose file name contains that text. Rules: black, white and greys only (the cluaiz.com theme,
2026-11-21): the element a figure is about has a white border, side or idle states are darker; never a colour.
One image only where a picture explains faster than text (a flow, a decision, an order in time, a comparison),
never decoration; every fact in it also in the text next to it, with its source; alt text that says what the
image shows. After a change, open the PNG and look at it: arrows must not cross cards or labels. Each image
is linked with a relative path (`../assets/...`), which GitHub shows and the website serves from
`raw.githubusercontent.com` (`resolveDocSrc` in the website renderer).

Run from the repository root: `python docs/tools/check_docs.py` (exit 1 with one line per problem).
CI: `.github/workflows/docs-check.yml` runs it when `docs/` or any `README.md` changes.
The scanner still checks new folder READMEs before they are staged. Run its scope regression with
`python -m unittest discover -s docs/tools/tests -v` (`test_check_docs.py`; `test_check_calls.py` tests `check_calls.py`). The December 12 run passed the scope regression
and checked 339 pages with no problems.

At each release `python docs/tools/check_calls.py --save` writes the list of that version once; a list that is there is never
written again. CI runs the check with the docs check.

Decisions:
- The saved list holds what a caller depends on (parameters with their types, answer fields, rights), not the whole
  `openrpc.json`: a new description or example text is no change for a caller. The answer fields come from the examples,
  because the methods have no answer schema; a field that no example shows is not checked.
- Compared with the document of 0.3.0, the check names two changes of 0.4.0: `tools.write_file` is only for the owner,
  and `workspace.index` has no `workflows`.
- The index is generated from the files, never hand-written, and the check fails when it is stale, so it cannot drift.
  It lists only git-tracked files, so it is the same on every machine and in CI. Since 2026-11-25 every one of the 274
  files has its name and description, and a file without them fails the check. `registry.json` stays the website navigation; the
  index is the full list for readers, AI agents and a later site map.
- Figures are HTML rendered by a browser, not drawn with Pillow: text wraps and fonts render properly,
  and a figure is a short layout instead of pixel arithmetic. The cost is a browser at build time; the PNGs
  are committed, so readers and the website need nothing.
- Relative `.md` links are the one form that works on both GitHub and cluaiz.com (the website's renderer
  turns them into its routes, `cluaiz.com/src/components/organisms/docs/markdown-renderer.tsx`
  `resolveDocHref`). Website routes such as `/docs/get-started/quickstart` work only on the website.
- Anchors follow GitHub's slugs: a heading's emoji is dropped but leaves a leading dash, so removing an
  emoji from a heading breaks its old `#-name` links. The check catches that.
- External links are not fetched: they break for reasons outside the repo and need a scheduled run with a
  cache (lychee is the usual tool), not a gate on every change.

First run (2026-11-21): 24 problems in 200 pages: 8 anchors still written for old emoji headings, 16 links in
`get-started/welcome.md` and `reference/index.md` that only worked on the website. All fixed.

## Pending

| Item | Why it is open |
|---|---|
| External link check (scheduled, cached) | Needs network and a cache; separate from the per-change gate |
| Prose lint (style, banned hype words) | Rules live in `.agents/skills/human-writing`; not yet machine-checked |
| Running the code examples in the docs | Examples need a server and a model; done by hand per release today |
