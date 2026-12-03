---
method: "memory.get_blob"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "memory"
summary: "Bytes stored for a chat, by reference"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "chat_id"
    type: "string"
    req: true
    desc: "The chat the blob belongs to"
    example: "c1"
  - name: "ref"
    type: "string"
    req: true
    desc: "`sha256:<hex>` from `memory.put_blob` or an event"
    example: "sha256:2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "memory.get_blob",
    "params": {
      "chat_id": "c1",
      "ref": "sha256:2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "base64": "aGVsbG8=",
      "ref": "sha256:2cf2…",
      "size": 5
    }
  }
errors:
  - code: -32004
    type: "blob_not_found"
    when: "No blob with this reference in the chat's store"
---

# memory.get_blob

Returns the bytes behind a blob reference of the chat, base64.
