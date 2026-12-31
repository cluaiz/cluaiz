<!-- name: engine/models/src/types
description: Shared model data types, and the streaming filter that separates thinking from the answer for every caller. -->

# Model data types (`engine/models/src/types/`)

The shared data shapes of `cluaiz-models`: a model's manifest and registry entry, its slot, chat entity types,
and `StructuralDNA` with the streaming reasoning filter that separates thinking from the answer for every
caller (API chat, terminal, providers).

## At a glance

- **Platform Support:** Any.
- **Reusability Level:** Imported across the Engine (`cluaiz_models::*`).

## How it works

```mermaid
flowchart LR
    MAN["manifest.rs<br/>ModelManifest · ModelRegistryEntry"]
    SLOT["slot.rs<br/>SlotType"]
    ENT["entities.rs<br/>ChatMessage · ChatRequest"]
    DNA["dna.rs<br/>StructuralDNA · StreamingReasoningFilter"]
    REG["registry/ · fetcher/"]
    CHAT["API chat · terminal · providers"]

    MAN --> REG
    SLOT --> MAN
    ENT --> CHAT
    DNA --> CHAT
```

## Interface
- **`manifest.rs`:** `ModelManifest`, `ModelAsset`, `InstallationModel`, `InstallationFile`,
  `ModelRegistry` / `ModelRegistryEntry` (`primary_path`, `size_bytes`, `find(query)`), serde
  defaults (`default_bit_depth`, `default_context`, `default_category`).
- **`slot.rs`:** `SlotType` (chat, ingest, embedding, TTS, STT): `as_str`, `from_category`,
  `supported_inputs`, `supported_outputs`.
- **`entities.rs`:** `MessageRole`, `ChatMessage`, `ChatRequest`, `ChatResponse`,
  `ChatSession`, `SlotTypeTasksExt`.
- **`dna.rs`:** `StructuralDNA` (thinking tags read from the model, `separate_reasoning`,
  `parse_context_string`, `requires_fp16_kv`, `supports_flash_attention`, `calc_safe_hold_len`),
  `KernelSignature`, `StreamingReasoningFilter::{new, reset_turn, process_token, flush_final}`.
- **Export Type:** Public Rust API.

## Files
- `manifest.rs`:
  - **Logic:** A manifest lists a model's files; the weight file to load is the one marked
    primary, else the first listed file that exists. `ModelRegistry::find(query)` gives the exact
    id (ignoring case, `- _ . :` and spaces) when there is one, else every id containing the
    query, sorted; more than one means the name is ambiguous.
- `slot.rs`: the five slots and the inputs and outputs each takes (text, image, audio).
- `entities.rs`: plain chat message and request shapes.
- `dna.rs`:
  - **Logic:** `separate_reasoning(text, start, end)` splits a finished answer into thinking and
    answer with the model's own tags. `StreamingReasoningFilter` does the same on a token stream:
    it buffers only as much text as could be the start of a tag (`calc_safe_hold_len`, on UTF-8
    character boundaries), sends thinking and answer apart, and `flush_final` empties the buffer
    at the end.
  - **Flow:** `new(start_tag, end_tag, prompt_starts_in_think, disabled)`: with `disabled` it
    passes everything as answer (a model with no thinking tags); a prompt that already opened
    the block starts inside it; without known tags it recognises a leading `<tag>` / `[tag]`,
    but never `<tool_call>`: a tool call is not thinking.

## Failure and recovery
- **Primary file missing:** `primary_path()` is `None`; the registry drops or refuses the entry.
- **Thinking left open at the end:** `flush_final` returns what was buffered; the engine closes
  the block once so the model answers outside it.
- **A tag split across tokens:** held back until it is whole or proven not to be a tag.

## Decisions

| Decision | Why | Alternative not taken |
|---|---|---|
| `dna.rs`: `separate_reasoning(text, start, end)` splits a finished answer into thinking and answer with the model's own tags | One filter for every path, so thinking never leaks into the answer in one place and not in another. | not recorded |
| `dna.rs`: a leading `<tool_call>` is answer text, also when the model has no known thinking tags | Qwen3-VL 8B answered a question about a picture with a call of `read_item`. Taken as thinking, the call was not run and the answer came back empty. | leaving the generic rule as it was and cutting the call out at each place that reads an answer |

## Tests

Part of `cargo test -p cluaiz-models` (2026-11-21 (Windows 11): 50 passed, 8 ignored). Pending items: [`models/README.md`](../../README.md#pending).
