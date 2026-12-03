---
method: "sessions.put_blob"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "sessions"
summary: "Stores bytes for a session (an attachment) by content; the same bytes are stored once"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "base64"
    type: "string"
    req: true
    desc: "The bytes, base64"
    example: "aGVsbG8="
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session the blob belongs to (its store keeps the blob)"
    example: "c1"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "sessions.put_blob",
    "params": {
      "base64": "aGVsbG8=",
      "session_id": "c1"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "ref": "sha256:2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
      "size": 5
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "`base64` is not valid base64"
  - code: -32006
    type: "too_large"
    when: "More than 64 MiB"
  - code: -32010
    type: "session_store_unavailable"
    when: "The session's store could not be reached"
---

# sessions.put_blob

Stores bytes for a session (an attachment, a long text) by their sha256. The same bytes are stored once, and the reference `sha256:<hex>` stays valid in every store the session is copied to.
