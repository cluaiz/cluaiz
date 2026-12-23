<!-- name: agents/src/web
description: Reading websites, built into the Engine: finding the pages of a site within limits, and one page as Markdown or text with conditional refresh. -->

# Reading websites (`agents/src/web/`)

Finds the pages of a website and reads one page, so that a project can keep them as sources
(`../workspace/sources.rs`). It is part of the Engine: no plugin has to be installed. The CEP methods
`web.crawl` and `web.read` are thin callers of the two functions here.

```rust
web::crawl(&json!({ "url": "example.com", "max_pages": 6 })) // Result<Value, String>
web::read(&json!({ "url": "https://example.com/", "refresh": {} }))
```

`Err` is wrong input, found before any request. What a website did wrong (HTTP 404, robots.txt, not a web
page) is an answer with `status: "error"`. Both functions block; call them on a blocking thread.

## Files

| File | What it does |
|---|---|
| `mod.rs` | the two functions, the `Http` trait and the request count |
| `crawl.rs` | one bounded walk: start page, sitemap, links; rows of pages; `continuation` |
| `frontier.rs` | the continuation: pages read and waiting, every address checked again when it comes back |
| `origins.rs`, `paths.rs` | which hosts and path prefixes a walk keeps to |
| `sitemap.rs` | robots.txt matching; a sitemap, or an index of at most three |
| `discovery.rs` | address checks, single requests, robots.txt, links of a page |
| `read.rs` | one page, and the `refresh` object (ETag, Last-Modified) |
| `page.rs` | title, description, `noindex`, `sign_in`, and which elements are not the page's own text |
| `text.rs`, `writer.rs` | the text, block by block, as Markdown or plain lines |
| `plain.rs` | plain text, Markdown, JSON and XML as harmless Markdown |

## Who owns this code

This folder does, from now on. It started as the crawler and reader of the `web-search` plugin 1.4.0
(`cluaiz-tools/plugins/web-search`), ported with its tests. The plugin keeps `web_search`, which needs a
search service and its settings. Its `web_crawl`, and `web_fetch` where it reads whole pages, are now a
second copy: they should be dropped there once the chat tools use this folder. Until then a fix here is
not a fix there.

## Decisions

| Decision | Why | Not taken |
|---|---|---|
| Every request goes through `plugins::net::NetAccess::for_reader` | one door checks https, public addresses, size, time and 16 requests per call for plugins and Engine alike | a client of its own |
| A redirect is returned, not followed | the reader first asks the robots.txt of the place it leads to, then sends a new, checked request; at most 5 | letting `net.rs` follow it, which would skip that robots.txt |
| A moved start address becomes the start (`url` in the answer) | `example.com` very often leads to `www.example.com`; the plugin stopped there | an error the user has to solve |
| Unclear robots.txt stops the walk | only rules, or 404 / 410 for "no rules", are an answer | reading on when it fails |
| Text is taken block by block | many pages have no `<p>`; text in `<div>` and tables stays | a list of tags, as in the plugin, which left tables out and stopped at 100 parts |
| Text of a page is escaped in Markdown (`\<b>`, `\*`) | a page can show text that looks like a link, an image or HTML; in the copy it stays text | leaving it to whoever shows the copy |
| Only structure decides what is left out | `nav`, and `header` / `footer` outside an article or section (the HTML standard's rule), work in every language | words or class names |
| `noindex` and `sign_in` are signals, nothing is hidden | the user chooses; the App can leave such a page unticked | dropping the pages here |
| The page is given to the parser in pieces of 256 bytes, and the tree built so far is measured after each: at most 5,000 deep, 500,000 nodes and 100 million steps through open elements, and 10 seconds for anything these do not see | the parser's time grows by the square of the depth, and it opens formatting elements again in each paragraph; 2 MB of `<div></x>` took minutes before and end in seconds now, also in a debug build (`a_hostile_page_ends_soon`) | counting tags in the text, which end tags that fit nothing lead astray |
| The text is walked in a loop | a recursive walk of a deep page would overflow the stack of the Engine | recursion with a small depth limit |
| A body that is not HTML is made harmless too (`plain.rs`): plain text escaped, images and HTML of a Markdown file as text, JSON and XML as a block of code | an image in a copy is loaded by whoever shows it and tells the website | leaving Markdown as it is; dropping its images |

## Limits

16 requests and 60 seconds per call (`net.rs`), 15 pages per call, 128 addresses per crawl, 512 KB per
page while crawling, 2 MB and 200,000 characters for a page that is kept. The caller chooses depth, pages
and characters within them; `continuation` goes on where a call stopped.

## Failure and recovery

A failed page is a row with `status: "error"`; the walk goes on. When requests run out, the page goes back
to the waiting list. A refresh that fails, or a page that is too long, returns no content, so the caller
keeps the copy it has. A `refresh` object belongs to one address, format and `max_chars`.

## Tested

`cargo test -p cluaiz-agents --lib web::` runs without a network, on pretended websites. On 2026-12-23, on
Windows 11, the same two functions read example.com, rust-lang.org (its `www` address moves there),
docs.python.org, react.dev, news.ycombinator.com, cluaiz.com and github.com/login (`sign_in` true) through
the real network checks; example.com, rust-lang.org and github.com answered the second read with 304.

## Pending

| Item | Today |
|---|---|
| Pages whose text is made by JavaScript | only the HTML the server sends is read; the content is then short or empty |
| Pages in another encoding than UTF-8 | refused by `net.rs` (`invalid_encoding`) |
| `X-Robots-Tag` header | only `<meta name="robots">` sets `noindex` |
| robots.txt that answers with a web page | the walk stops |
