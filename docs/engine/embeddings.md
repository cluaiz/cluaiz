<!-- name: Embeddings
description: What the Engine embeds and searches by meaning, how vectors are kept in every session store, the background queue and its settings. -->

# Embeddings

The Engine embeds what it keeps (chat messages, compaction summaries, notes, project facts, agent
sub-sessions, documents and, when switched on, tool results) and searches them by meaning. Vectors
are stored in the same session stores as the chat: the built-in files, SQL (SQLite, Postgres, MySQL),
MongoDB, object stores for large fields, and store plugins.

## How a vector is stored

A vector is one event of kind `embedding` in the session's log, appended after the event it embeds:

```json
{"kind": "embedding", "target": "ev_1f2e", "chunk": 0, "chunks": 1, "source": "chat",
 "model": "embeddinggemma-300m@313524224", "dims": 768, "hash": "8c3f1a2b4d5e6f70",
 "enc": "f16b64", "vec": "<base64>", "author": {"agent": "embedder", "model": "embeddinggemma-300m@313524224"}}
```

- `model` is the model id and the size of its file: a new file of the same id makes new vectors.
- `vec` is the vector scaled to length 1, as little-endian f16 in base64 (`f16b64`, 2,048
  characters for 768 dimensions) or f32 (`f32b64`, 4,096 characters).
- An edited message (`message.edited`) gets its own vector; the old one leaves search. A retracted
  message (`message.retracted`) or document leaves search. The log keeps every line.
- Notes live in the memory session `memory_notes`; each project's facts in `memory_project_<hash of
  the project root>`. Their events are `note` / `fact` with `ref` (the note id or `fact:<path>`) and
  `text`. These sessions do not appear in `sessions.list`.

## The background queue

The queue reads every session whose log changed, finds texts without a vector of their source's model,
and embeds them in batches. The logs are the work list, so a restart loses nothing: after a start, the
queue reads every session once.

- In idle mode the queue runs only when no chat request started for `idle_after_seconds`.
- A long text is cut into parts of `chunk_chars` (paragraph, line or space), each repeating
  `overlap_chars` of the one before; facts and documents are cut at their headings first.
- A part over the model's token limit is split at a space until each piece fits; its vector is the
  average of the pieces, by their tokens (GGUF models).
- A text that a model cannot embed is left out and logged once; the other texts of its batch are kept.
  It is tried again when the text or the model changes, after `embeddings.reindex`, or after a restart.
- When a whole batch fails (the model does not load, the store cannot be written), the queue rests 10
  seconds, twice as long after each further failure, up to 43 minutes. Other settings or another model
  end the rest.
- When the model of a source changes, the queue embeds that source again with the new model; search in a
  session keeps using the old model's vectors until `switch_at_coverage` of its texts have new ones.

## Settings

`config.set` with `section: "embeddings"` changes any of these (nested objects are merged); `config.get`
shows them.

| Setting | Default | What it does |
|---|---|---|
| `enabled` | `true` | Off: nothing is embedded and notes are matched by words |
| `model` | `"auto"` | The embedding model: `auto` (the installed one, first by id) or a model id |
| `sources.<source>.enabled` | on, `tool` off | Sources: `chat`, `summary`, `tool`, `note`, `fact`, `agent`, `document` |
| `sources.<source>.model` | `""` | Another model for this source; empty uses `model` |
| `chunk_chars` | `2000` | Longest part of a text, in characters (about 512 tokens) |
| `overlap_chars` | `200` | Characters a part repeats from the one before (at most half of `chunk_chars`) |
| `mode` | `"auto"` | `idle` (only while chat is quiet), `always`, or `auto` (idle on a small machine) |
| `idle_after_seconds` | `20` | Quiet time before the idle queue runs |
| `batch_size` / `small_batch_size` | `8` / `4` | Texts per call; a small machine uses the smaller |
| `device` | `"auto"` | `cpu`, `gpu`, or `auto` (the planner decides) |
| `max_texts_per_minute` / `small_max_texts_per_minute` | `600` / `120` | Rate limit (0: none) |
| `max_ram_mb` | `64` | Text one batch may hold in RAM |
| `small_ram_gb` | `4` | A machine with this much RAM or less is small |
| `switch_at_coverage` | `0.95` | Share of a session's texts a new model must cover before search uses it |
| `encoding` | `"f16b64"` | `f16b64` or `f32b64` |
| `normalise` | `true` | Vectors are scaled to length 1 before they are written |
| `project.include` | `AGENT.md`, `AGENTS.md`, `.agents/**/*.md`, `README.md`, `docs/**/*.md` | Project files embedded as facts |
| `project.max_file_kb` | `256` | Larger project files are skipped |
| `search.k` | `8` | Results when a search names no number |
| `search.min_score` | `0.3` | Lowest similarity a result may have |
| `search.cache_mb` | `256` | RAM of indexes kept between searches |
| `search.backend_native` | `false` | Ask a store that can search itself (a plugin with `store.vector_search`) first |

## Which memory to use

Three method groups keep what a client wants the AI to remember. Each has one job:

| Group | What it keeps | Where | Use it for |
|---|---|---|---|
| `sessions.*` | one conversation: every message, in order | `memory/sessions/<id>/` | a chat and its history; `sessions.create` makes the id |
| `notes.*` | short facts about the user or the work that outlive a chat | the Engine's notes | "the user prefers metric units"; the AI proposes, the user confirms |
| `workspace.remember` / `forget` / `memory` | facts about one project, as files in that project | `.agents/memory/<name>.md` in the project folder | facts that belong to the code or project and travel with its folder |

All three are searched by meaning through the embeddings described above, each by its own source.

## Methods

[`embeddings.search`](../api/cep/ai-inference/embeddings/embeddings.search.md),
[`embeddings.get`](../api/cep/ai-inference/embeddings/embeddings.get.md),
[`embeddings.status`](../api/cep/ai-inference/embeddings/embeddings.status.md),
[`embeddings.reindex`](../api/cep/ai-inference/embeddings/embeddings.reindex.md),
[`embeddings.put_document`](../api/cep/ai-inference/embeddings/embeddings.put_document.md),
[`embeddings.retract_document`](../api/cep/ai-inference/embeddings/embeddings.retract_document.md).

## Store plugins

A store plugin may answer `store.vector_search` with `{"query": {"sessions", "model", "vector",
"filter": {"sources", "since"}, "min_score", "k"}}` and return hits `{"session", "target", "chunk",
"source", "score"}`, or `null` to leave search to the Engine.
