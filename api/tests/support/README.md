<!-- name: api/tests/support
description: Test helper: one real authenticated loopback HTTP request shared by acceptance tests. -->

# API test transport helper (`api/tests/support/`)

A small test helper: it sends one real HTTP request, with the auth token, to a server started by the test on this machine.

One real authenticated loopback HTTP request helper shared by native/audio and embedding acceptance tests.

## At a glance

- **Platform Support:** OS TCP loopback and Tokio/Reqwest; actual model/platform acceptance is defined by each caller.
- **Reusability Level:** Test-only; not compiled into production API/CLI paths.

## How it works
```mermaid
flowchart LR
    A["Acceptance test"] --> B["OS-assigned loopback listener"]
    B --> C["Actual cloned Axum router"]
    C --> D["Reqwest HTTP request with fixture bearer token"]
    D --> E["Actual status and response body"]
```

## Interface
- **Function:** `post(router, route, body, caller)` returns HTTP status and text body or the actual transport error.
- **Dependencies:** Axum, Tokio, Reqwest, serde_json, anyhow. The caller supplies model assets, isolated home, expected outcomes and fixture configuration.

## File Breakdown and Lifecycle
- **mod.rs:** Starts the test router on an OS-assigned port, sends one request and reads its full response. A local RAII server guard aborts its listener task on return/error. Model owners belong to the supplied router state and remain inspectable between requests.
- **home.rs:** Runs a test in a process of its own with an empty Cluaiz home (`isolated`), and calls CEP methods through the router as the owner or as an API key (`World`). Settings and stores are global to a process, so such tests cannot share one.

## Failure and Recovery
- **Errors:** Listener, request and response failures propagate; no mocked HTTP/model output replaces them. The fixed bearer token is isolated fixture auth data, never a production default.
- **Boundaries:** Does not make a missing model/download succeed, bypass permission gates or establish App UI behavior.
