# AI & Inference Core

<!-- Generated from the CEP registry by api/tests/cep_docs.rs; do not edit. -->

How it works: [`sessions.*` overview](./sessions/README.md), [`context.*` overview](./context/README.md), [`voice.*` overview](./voice/README.md).

| Method | Scope | Runs as | Summary |
|---|---|---|---|
| [`audio.languages`](./audio/audio.languages.md) | read | sync | Languages declared by the selected transcription model |
| [`audio.run`](./audio/audio.run.md) | read | task | Run the existing speech/transcription executor; chunks are task events |
| [`audio.voices`](./audio/audio.voices.md) | read | sync | Voice inventory and speech capabilities without loading weights |
| [`chat.cancel`](./chat/chat.cancel.md) | write | sync | Stops a running chat stream |
| [`chat.set_tools`](./chat/chat.set_tools.md) | write | sync | Attaches, updates or detaches a chat's tools |
| [`chat.skip_reasoning`](./chat/chat.skip_reasoning.md) | write | sync | Ends the model's reasoning; the same stream continues with the answer |
| [`chat.telemetry`](./chat/chat.telemetry.md) | read | sync | How a chat's context is used by its tools, for a model |
| [`chat.tools`](./chat/chat.tools.md) | read | sync | The tools attached to a chat, with their turns left |
| [`context.jobs`](./context/context.jobs.md) | read | sync | The idle-time scheduler's queue, counts and recent results |
| [`context.preview`](./context/context.preview.md) | read | sync | The plan and tool choices a chat request would get, without generating (loads the model for its tokenizer) |
| [`context.report`](./context/context.report.md) | read | sync | One of a chat's last 20 context reports (kept in memory) |
| [`context.reports`](./context/context.reports.md) | read | sync | Ids of a chat's kept context reports, newest last |
| [`embeddings.get`](./embeddings/embeddings.get.md) | read | sync | The vectors kept for one event of a session: model, dimensions, chunk, source and text hash of each, newest per chunk and model |
| [`embeddings.put_document`](./embeddings/embeddings.put_document.md) | write | sync | Keeps a document's text in a session for search (source document): a new `ref` is added, the same `ref` with other text replaces it; the queue embeds it by sections |
| [`embeddings.reindex`](./embeddings/embeddings.reindex.md) | write | sync | The background queue reads these sessions again and embeds every text without a vector of its source's current model (after a model or settings change, nothing is needed: the queue notices) |
| [`embeddings.retract_document`](./embeddings/embeddings.retract_document.md) | write | sync | Takes a document out of search: a `document.retracted` event; the log keeps its text |
| [`embeddings.search`](./embeddings/embeddings.search.md) | read | sync | Sessions, notes, project facts and documents most alike a text, by meaning, best first; only what the caller may open |
| [`embeddings.status`](./embeddings/embeddings.status.md) | read | sync | The embedding settings in use, the model of each source, the background queue's counters, and with `session_id` that session's coverage per source |
| [`kv.clear`](./kv/kv.clear.md) | write | sync | Forgets every session's saved KV |
| [`kv.delete`](./kv/kv.delete.md) | write | sync | Forgets one session's saved KV |
| [`kv.status`](./kv/kv.status.md) | read | sync | Where saved KV caches are kept, the disk they use, and the caller's sessions that have one (most recently used first) |
| [`notes.confirm`](./notes/notes.confirm.md) | write | sync | A proposed note becomes confirmed. A proposed change does its work: it replaces the note it names, or forgets it; in a project, it rewrites or deletes the fact it names. A workspace note of a project becomes a fact of its `.agents/memory/` |
| [`notes.create`](./notes/notes.create.md) | write | sync | A note written by the user, confirmed at once. It replaces only the note named in `replaces`; `similar` lists notes that may be about the same thing |
| [`notes.invalidate`](./notes/notes.invalidate.md) | write | sync | Forgets a note: it leaves the notes (kept out of sight for `notes_history_days`, when set). A proposal is turned down |
| [`notes.list`](./notes/notes.list.md) | read | sync | The caller's notes and those of chats it may open, newest last |
| [`notes.move`](./notes/notes.move.md) | write | sync | A confirmed workspace note, saved before notes of a project became its `.agents/memory/` facts, becomes one now |
| [`notes.pin`](./notes/notes.pin.md) | write | sync | Pins or unpins a note; pinned notes go into the system prompt of new chats |
| [`prompts.get`](./prompts/prompts.get.md) | read | sync | One prompt and the text in use |
| [`prompts.history`](./prompts/prompts.history.md) | read | sync | The texts a prompt had before, newest first (the last 20) |
| [`prompts.list`](./prompts/prompts.list.md) | read | sync | Every prompt the Engine sends to a model: id, description, variables, the text in use, and whether it is the user's text |
| [`prompts.reset`](./prompts/prompts.reset.md) | write | sync | Goes back to the default text; the user's text is kept in the history |
| [`prompts.set`](./prompts/prompts.set.md) | write | sync | Replaces a prompt's text for every later request; the text it replaces is kept in its history |
| [`sessions.create`](./sessions/sessions.create.md) | write | sync | Makes a new session with an id from the Engine (`<where it is made>_<date>_<time>_<4 random>`: `s`, `ps` in a project, `as` with the Assistant, and `os`, `ops`, `ots` of a team, `oas` in an organisation); clients never make session ids |
| [`sessions.delete`](./sessions/sessions.delete.md) | write | sync | Deletes a session's event log, ledger, saved KV, context reports and Chat Map |
| [`sessions.events`](./sessions/sessions.events.md) | read | sync | A session's event log, oldest first |
| [`sessions.export`](./sessions/sessions.export.md) | read | sync | A session's events and cards, for an app's own store |
| [`sessions.files`](./sessions/sessions.files.md) | read | sync | The files the user sent in the chats the caller may open, newest first, in pages: names and places, not their content |
| [`sessions.get_blob`](./sessions/sessions.get_blob.md) | read | sync | Bytes stored for a session, by reference |
| [`sessions.grants`](./sessions/sessions.grants.md) | read | sync | Tools the user allowed for this session, with minutes left |
| [`sessions.header`](./sessions/sessions.header.md) | read | sync | A session's header: title, project, times, last seq and the app's own fields |
| [`sessions.import`](./sessions/sessions.import.md) | write | sync | Gives back a session an app keeps itself (storage external), held in RAM only; allowed tools are not taken over |
| [`sessions.index`](./sessions/sessions.index.md) | read | sync | A session's cards (one per visible message, no text), episodes, tasks and graph |
| [`sessions.item`](./sessions/sessions.item.md) | read | sync | The exact message behind a reference (m:<position>) |
| [`sessions.list`](./sessions/sessions.list.md) | read | sync | Stored sessions (their headers), most recently updated first. One that is locked now has no title of its own but `locked` and `locked_by` (`lock.open`) |
| [`sessions.messages`](./sessions/sessions.messages.md) | read | sync | The app's messages of a session (newest version of each), oldest first; pages count from the end |
| [`sessions.page`](./sessions/sessions.page.md) | read | sync | A page of a session's events from the end, oldest first within the page |
| [`sessions.put_blob`](./sessions/sessions.put_blob.md) | write | sync | Stores bytes for a session (an attachment) by content; the same bytes are stored once |
| [`sessions.put_messages`](./sessions/sessions.put_messages.md) | write | sync | Saves the app's messages of a session: new and changed ones become new events; nothing is rewritten |
| [`sessions.revoke_grants`](./sessions/sessions.revoke_grants.md) | write | sync | Asks again for this session's tools (or one tool) |
| [`sessions.search`](./sessions/sessions.search.md) | read | sync | Messages of a session that fit a query, or text from the other sessions |
| [`sessions.set_header`](./sessions/sessions.set_header.md) | write | sync | Creates or changes a session's header (title, project, the app's own fields) |
| [`voice.change`](./voice/voice.change.md) | exec | sync | Change how the open call talks |
| [`voice.end`](./voice/voice.end.md) | exec | sync | End the call |
| [`voice.events`](./voice/voice.events.md) | read | sync | Wait for what happens in the call: text, state and speech to play |
| [`voice.input`](./voice/voice.input.md) | exec | sync | Send the next packet of microphone audio |
| [`voice.interrupt`](./voice/voice.interrupt.md) | exec | sync | Stop the current turn and listen again |
| [`voice.pause`](./voice/voice.pause.md) | exec | sync | Stop the microphone and the current turn |
| [`voice.played`](./voice/voice.played.md) | exec | sync | Report how much of a chunk was heard |
| [`voice.resume`](./voice/voice.resume.md) | exec | sync | Listen again after a pause |
| [`voice.start`](./voice/voice.start.md) | exec | sync | Start a push-to-talk call on a chat, with installed speech models |

All categories: [CEP reference](../README.md). Folder: `docs/api/cep/ai-inference/`.
