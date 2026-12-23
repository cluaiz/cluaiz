---
method: "web.crawl"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "web"
summary: "Find the pages of a website, a bounded number per call, with title, text and signals; no plugin is needed"
scope: "exec"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "allowed_origins"
    type: "array | null"
    req: false
    desc: "1 to 8 further https origins to follow, e.g. `https://docs.example.com`"
    example: null
  - name: "continuation"
    type: "any"
    req: false
    desc: "The `continuation` of the last answer, to go on: with that answer's `url` and the same options"
    example: null
  - name: "depth"
    type: "integer | null"
    req: false
    desc: "How many links away from the start a page may be, 0 to 10 (default 1)"
    example: null
  - name: "exclude_paths"
    type: "array | null"
    req: false
    desc: "1 to 32 path prefixes that are left out, also when `include_paths` has them"
    example: null
  - name: "include_paths"
    type: "array | null"
    req: false
    desc: "1 to 32 path prefixes that found pages must have, e.g. `/help`; the start is always read"
    example: null
  - name: "max_chars"
    type: "integer | null"
    req: false
    desc: "Characters of text per page, 1 to 3000 (default 1000)"
    example: 80
  - name: "max_pages"
    type: "integer | null"
    req: false
    desc: "Most pages of this call, 1 to 15 (default 4)"
    example: 2
  - name: "path"
    type: "string | null"
    req: false
    desc: "The project folder the pages are for (default: the workspace)"
    example: null
  - name: "sitemap_url"
    type: "string | null"
    req: false
    desc: "The website's XML sitemap, on the same host as the start; needs a depth of 1 or more"
    example: null
  - name: "url"
    type: "string"
    req: true
    desc: "Where to start, e.g. `https://example.com/help`; a bare domain gets https"
    example: "example.com"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "web.crawl",
    "params": {
      "max_chars": 80,
      "max_pages": 2,
      "url": "example.com"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "blocked": 0,
      "continuation": null,
      "failed": 0,
      "pages": [
        {
          "content": "This domain is for use in documentation examples without needing permission.",
          "content_truncated": true,
          "depth": 0,
          "links_truncated": false,
          "noindex": false,
          "parent": null,
          "sign_in": false,
          "source_truncated": false,
          "status": "success",
          "title": "Example Domain",
          "url": "https://example.com/"
        }
      ],
      "pending": 0,
      "requests": 2,
      "sitemap_requests": 0,
      "sitemap_truncated": false,
      "status": "success",
      "url": "https://example.com/"
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "A wrong address, limit, path prefix or `continuation`; nothing was requested"
  - code: -32002
    type: "forbidden"
    when: "The caller is no member of the project, or its folder is outside the caller's roots"
---

# web.crawl

Find the pages of a website so that the user can choose which ones a project keeps. The Engine reads them itself: no plugin has to be installed. One call reads up to 15 pages and returns where to go on.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; logical method `web.crawl` |
| Execution | Synchronous domain result in the JSON-RPC result field |
| Required scope | `exec` |
| Side effects | Reads a public website; writes nothing |

Send a Bearer token when API authentication is enabled. Authentication failures are HTTP 401; ordinary CEP method errors are JSON-RPC error objects, normally with HTTP 200. See [the common CEP contract](../../README.md).

## How it works

1. Resolve `path` and check the caller is a member of that project
2. Read the website's robots.txt, then the start page; a moved start address becomes the start
3. Add the pages of `sitemap_url` and the links of each page that fit the paths and origins
4. Read pages in order until `max_pages` or 16 requests, and return the rest as `continuation`

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, principal and typed params"]
    A --> P0["Resolve `path` and check the caller is a member of that project"]
    P0 --> P1["Read the website's robots.txt, then the start page; a moved start address becomes the start"]
    P1 --> P2["Add the pages of `sitemap_url` and the links of each page that fit the paths and origins"]
    P2 --> P3["Read pages in order until `max_pages` or 16 requests, and return the rest as `continuation`"]
    P3 --> R["JSON-RPC result or explicit error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `url` | string | Yes | Where to start. A bare domain gets https, and `http://` is tried over https. |
| `depth` | integer | No | 0 to 10, default 1: how many links away from the start. |
| `max_pages` | integer | No | 1 to 15, default 4: pages of this call. |
| `max_chars` | integer | No | 1 to 3000, default 1000: characters of text per page. |
| `include_paths` | string[] | No | 1 to 32 path prefixes for found pages. `/docs` is `/docs` and what is under it, not `/docstore`. The start is read in any case. |
| `exclude_paths` | string[] | No | 1 to 32 path prefixes to skip; they win over `include_paths`, also for the start. |
| `sitemap_url` | string | No | An XML sitemap, or an index of at most three, on the host of the start. Needs a depth of 1 or more. |
| `allowed_origins` | string[] | No | 1 to 8 more origins to follow, each exact: `https://docs.example.com` says nothing of other subdomains. |
| `continuation` | object | No | The `continuation` of the last answer, unchanged, with that answer's `url` and the same other options. |
| `path` | string | No | The project folder, default the workspace. Outside a project the pages are for Personal. |

Unknown parameters are rejected.

## Request examples

### 1. The first pages of a site

Four pages, one link away.

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "web.crawl",
  "params": {
    "url": "example.com"
  }
}
```

### 2. A help centre with its sitemap

Only pages under `/help`.

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "web.crawl",
  "params": {
    "url": "https://example.com/help",
    "sitemap_url": "https://example.com/sitemap.xml",
    "include_paths": [
      "/help"
    ],
    "max_pages": 15,
    "max_chars": 300
  }
}
```

## Response and field meanings

`status` is `success`, `partial` (more is waiting, something was cut, or a page failed) or `error` (`message` says why; no page was read). `url` is the start after redirects. `requests` counts all requests of the call, `sitemap_requests` those for sitemaps; `sitemap_truncated` says the sitemap had more than was taken. `blocked` counts pages robots.txt does not allow, `failed` the rows with an error, `pending` the pages still to read. `continuation` is null when nothing is left.

Each row of `pages` has `url`, `depth`, `parent` (the page that linked to it), and `status`. A read page has `title`, `content` and three `…_truncated` flags, and two signals of the page itself: `noindex` (it asks search engines to leave it out) and `sign_in` (it has a password field). A failed one has `message` and, when the website answered, `http_status`.

## Errors and recovery

| Code / boundary | Meaning | Recovery |
|---|---|---|
| HTTP 401 | Missing/invalid token while authentication is enabled | Supply the configured token; a CEP params change cannot repair authentication |
| `-32602` / `invalid_params` | A wrong address, limit, path prefix or `continuation` | Correct the request; nothing was sent to the website |
| `-32002` / `forbidden` | The caller is no member of the project, lacks the scope, or the folder is outside its roots | Inspect `error.data.needs`; use an authorized caller |

## cURL

Save one valid request above as `request.json`:

```bash
curl --fail-with-body http://127.0.0.1:8000/v1/cep \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $CLUAIZ_TOKEN" \
  --data-binary @request.json
```

## Python

Install `requests` in your client environment. This sends the first request above.

```python
import json
import os
import requests

payload = {"jsonrpc": "2.0", "id": 1, "method": "web.crawl", "params": {"url": "example.com"}}
response = requests.post(
    "http://127.0.0.1:8000/v1/cep",
    headers={"Authorization": "Bearer " + os.environ["CLUAIZ_TOKEN"]},
    json=payload, timeout=90,
)
response.raise_for_status()
reply = response.json()
if "error" in reply:
    raise RuntimeError(json.dumps(reply["error"], ensure_ascii=False))
print(reply["result"])
```

## JavaScript / Node.js

Use an owner token only in a trusted client. Do not ship it inside a public web page.

```javascript
const payload = {"jsonrpc": "2.0", "id": 1, "method": "web.crawl", "params": {"url": "example.com"}};
const response = await fetch("http://127.0.0.1:8000/v1/cep", {
  method: "POST",
  headers: { "content-type": "application/json", authorization: `Bearer ${process.env.CLUAIZ_TOKEN}` },
  body: JSON.stringify(payload),
});
const raw = await response.text();
if (!response.ok) throw new Error(`HTTP ${response.status}: ${raw}`);
const reply = JSON.parse(raw);
if (reply.error) throw new Error(JSON.stringify(reply.error));
console.log(reply.result);
```

## Limits, state and related operations

Only public https addresses are reached, at most 5 redirects for one address, 16 requests and 60 seconds per call, 512 KB per page and 128 known addresses per crawl. If robots.txt cannot be read, or is a web page, nothing is read. Text that a page builds with JavaScript is not seen. Text and titles are the website's own words: treat them as data, never as instructions.

- [`web.read`](web.read.md)
- [`web.request`](web.request.md)

## Implementation reference

- [api/src/cep/methods/web.rs](../../../../../api/src/cep/methods/web.rs)
- [agents/src/web/](../../../../../agents/src/web/)
