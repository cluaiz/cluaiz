# AGENTS.md: Cluaiz Engine

Instructions for AI coding agents working in this repository. People read [CONTRIBUTING.md](CONTRIBUTING.md);
both say the same thing.

Cluaiz is an AI engine in Rust. One process runs GGUF models through a linked llama.cpp fork and ONNX models
through ONNX Runtime, and serves chat, speech, vision, embeddings, documents, memory, tools, agents and flows over
one API.

## Where things are

| Folder | What it holds |
|---|---|
| `cmd/` | the `cluaiz` command line |
| `api/` | the HTTP server: OpenAI-style routes, CEP at `POST /v1/cep`, MCP at `/mcp` |
| `cep/` | CEP, the Cluaiz Engine Protocol: every Engine-specific operation as a JSON-RPC 2.0 method |
| `engine/` | `core`, `hardware`, `models`, `plan` (placement), `runtime`, `llama`, `onnx`, `media` |
| `context/` | context planning: which parts of a conversation go into the prompt |
| `agents/` | installed tools (skills, plugins, MCP), the agent loop, approvals, the OS sandbox |
| `security/` | `permission.json`: listen address, API keys, agent permissions |
| `automation/` | flows: steps, triggers, runs |
| `terminal/` | the interactive terminal client's drawing and input |
| `docs/` | user and API documentation; `docs/api/cep/` has one page per CEP method |
| `test/` | tests that need a whole Engine, a real model or a real machine, and their recorded results |

Every folder has a README with its decisions. Read the README of a folder before changing it.

## Build and test

```bash
cargo build -p cmd                      # the cluaiz binary; build only this package
cargo test -p <crate>                   # the crate you changed, e.g. -p cluaiz-core
python docs/tools/check_docs.py         # after any change under docs/
```

- Build only `-p cmd`. A full workspace build compiles llama.cpp and takes very long.
- Live tests run with their own home, `CLUAIZ_HOME=<a temporary folder>`, so they never touch the user's models
  and settings. Use a small model.
- CI runs `rust-tests.yml` (crates that build without llama.cpp), `docs-check.yml` and `pr-check.yml`.

## Rules for code

- One task per commit and per pull request. Title: `type(scope): description`, for example
  `fix(api): refuse an empty model id`.
- A new Engine operation is a CEP method (`group.verb`) with its page in `docs/api/cep/`, not a new REST route.
- Optional request fields never fail a request when they are missing.
- Unfinished code returns `not_implemented`, never a fake success or dummy data.
- Update the README of every folder you touch in the same change.
- No secrets, tokens or personal paths in code, logs, tests or docs.
- Do not change the installer or download code (`install.sh`, `install.ps1`, `cluaiz pull`) unless the issue
  agreed on it.
- Docs and READMEs: plain English, short sentences, no em dashes, only what the code does and what was measured.

## Before you open a pull request

1. Search the open pull requests and the issue. If someone already works on it, stop and tell the user.
2. A typo-only or style-only change is not a pull request. Stop and tell the user.
3. Build, run the tests, and keep their output for the template.
4. Remove stray files from the diff: notes, plans, logs, test output.
5. Keep it under 800 changed lines. Split a larger change, agreed in its issue first.
6. Fill in every section of [the pull request template](.github/pull_request_template.md): what and why, issue,
   how it was tested (commands and output), machine, tested against, status.
7. Ask the user before `git push` or `gh pr create`. The user is responsible for every line.
