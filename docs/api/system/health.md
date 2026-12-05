---
method: "GET"
path: "/health"
group: "System"
category: "system"
summary: "Whether the Engine is up; the only route that is always open"
params: []
response: |
  {
    "channel": "alpha",
    "chat_queued": 0,
    "embedding_queue": "idle",
    "engine": "Cluaiz Engine",
    "message": "Cluaiz Engine is alive and operational.",
    "status": "alive",
    "version": "0.2.0"
  }
errors:
---

# System Health API

`GET /health`

Answers while the Engine is up, with its version and two queues: `chat_queued` is the number of chat
turns waiting for the loaded model (the limit is `serving.max_queued`; past it a chat gets HTTP 429
`busy`), and `embedding_queue` is the state of the background embedding queue (`working`, `idle`,
`waiting` for its per-minute limit, `off`, or `no_model`). Everything else about the system is CEP
`system.*`.

---

## Endpoint Information

* **HTTP Method:** `GET`
* **Path:** `/health`

---

## Code Examples

### 1. cURL
```bash
curl -X GET http://127.0.0.1:8000/health
```

### 2. Python
```python
import requests

response = requests.get("http://127.0.0.1:8000/health")
print(response.json())
```

### 3. JavaScript / Node.js
```javascript
const response = await fetch("http://127.0.0.1:8000/health");
const data = await response.json();
console.log(data);
```

### 4. Rust
```rust
let res = reqwest::get("http://127.0.0.1:8000/health").await?;
println!("{:#?}", res.json::<serde_json::Value>().await?);
```

---

## Response Format

```json
{
  "channel": "alpha",
  "chat_queued": 0,
  "embedding_queue": "idle",
  "engine": "Cluaiz Engine",
  "message": "Cluaiz Engine is alive and operational.",
  "status": "alive",
  "version": "0.2.0"
}
```
