---
method: "storage.usage"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Disk space and Engine storage use by kind; counts in the background and never waits"
scope: "read"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: true
params:
  - name: "kind"
    type: "\"models\" | \"downloads\" | \"engine\" | \"backups\" | \"chats\" | \"artifacts\" | \"projects\" | \"media\" | \"tools\" | \"other\" | null"
    req: false
    desc: "Storage kind to include the 20 largest items for"
    example: "models"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "storage.usage",
    "params": {
      "kind": "models"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "counted_at": "2026-12-29T10:00:00Z",
      "counting": false,
      "disk": {
        "free_bytes": 120000000000,
        "name": "C:",
        "total_bytes": 512000000000
      },
      "kinds": [
        {
          "bytes": 1000,
          "count": 1,
          "kind": "models"
        }
      ],
      "largest": [
        {
          "bytes": 1000,
          "id": "m1",
          "name": "Model 1"
        }
      ],
      "used_bytes": 1000
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "`kind` is not one of the ten storage kinds"
  - code: -32002
    type: "forbidden"
    when: "Only the Engine's own user may call this (`data.needs: \"owner\"`)"
---

# storage.usage

Returns the disk space of the drive that holds the Engine's home folder, plus how many bytes each of the ten storage kinds uses. The count runs in the background so a call never waits for a disk walk.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; logical method `storage.usage` |
| Execution | Synchronous cached snapshot; starts at most one background scan when needed |
| Required scope | `read` (`owner_only: true`) |
| MCP facade | Not exposed |
| Side effects | Read-only; never changes or removes files |

Send the owner's Bearer token when API authentication is enabled. A caller that is not the Engine's own user receives `-32002` (`forbidden`, `data.needs: "owner"`). See [the common CEP contract](../../README.md).

## Storage kinds

Every file inside the Engine's home folder counts in exactly one kind, and the sum of all kinds equals `used_bytes`:

- `models`: installed models listed in the registry. The `id` in `largest` is what `models.delete` takes.
- `downloads`: leftover folders and `.part` files from stopped downloads. When `.download.json` is present, `id` is the original download id that `models.discard` takes; otherwise it falls back to `<category>/<folder>`.
- `engine`: Engine binaries in the `bin` folder (`count` is `null`).
- `backups`: backup archives inside `ops.backup_dir` (or `<home>/backups`).
- `chats`: saved chat session folders in `memory/sessions`.
- `artifacts`: saved artifact folders inside workspaces and user folders.
- `projects`: workspace project folders, excluding linked external paths.
- `media`: temporary cached media in `temp_media`.
- `tools`: installed skills, plugins, and MCP servers in `tools`.
- `other`: logs, settings, and anything else inside the Engine's home (`count` is `null`).

Symbolic links and Windows junctions are never followed. Files that vanish or cannot be read during a scan are skipped without aborting the count.

## Parameters and caching

| Parameter | Type | Required | Meaning |
|---|---|---|---|
| `kind` | one of the 10 kinds above | No | When sent, includes `largest`: up to 20 largest items for that kind, largest first. Omitted when absent. |

While the first scan is running, `counting` is `true`, `counted_at` is `null`, `used_bytes` is `0`, and `kinds` is `[]`. A second call during a running scan never starts another scan. After a model is downloaded, deleted, or discarded, after `storage.clean`, or after `system.backup`, the cache is marked stale so the next call refreshes in the background.

## Related operations

- [`storage.status`](storage.status.md): temporary media count only.
- [`storage.clean`](storage.clean.md): clears temporary media.
- [`models.delete`](../../models/models/models.delete.md): removes an installed model (`bin` or `permanent`).
- [`models.discard`](../../models/models/models.discard.md): removes a stopped download permanently.

## Implementation reference

- [api/src/cep/methods/storage.rs](../../../../../api/src/cep/methods/storage.rs)
- [api/src/cep/methods/storage_usage.rs](../../../../../api/src/cep/methods/storage_usage.rs)
- [api/src/cep/methods/storage_cache.rs](../../../../../api/src/cep/methods/storage_cache.rs)
