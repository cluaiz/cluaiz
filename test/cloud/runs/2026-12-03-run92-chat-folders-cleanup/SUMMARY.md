# Run 92: every chat folder complete and named the same way

Date: 2026-12-03. Same machine and real home (`~/.cluaiz`, port 8000) as run 91, debug build of
this commit. Models: Qwen3 4B Q4_K_M (chat, agent edit), LFM2 8B-A1B (agent default).

## What was wrong after run 91

A look at every folder in `memory/chats/` (89 folders):

- 43 agent conversations were named `agent-<id>-<hash>`, not like the App's chats.
- 18 chats had only `chat.json`, no messages: the App's old list (`sessions_index.json`) named them,
  but their messages were in no folder on the disk (searched the home, the App data folders and
  the backup). The import still made a chat for each.
- `chat_20261203_deletetest` (deleted in run 91) was back with one event: a card made for it in the
  background was written after the delete.

## Changes

- Agent conversations get chat ids like the App's: `chat_<date>_<time>_<hash of the folder>`, with
  `source: "cli"` in the header. Folders named `agent-…` are renamed (folder, ids in the events,
  header) the first time the agent saves or lists conversations.
- `chat.import_app` does not import a chat without messages (`skipped: no messages found`);
  imported chats carry `source: "app"`.
- A card or episode summary made in the background is dropped when its chat was deleted meanwhile.
- The 18 empty folders and the delete-test folder were moved to the owner's backup folder
  (`Documents/cluaiz-chat-backup-2026-12-03/empty-chats-removed-from-engine/`); the 22 imported App
  chats got `source: "app"` in their header.

## Results (real home)

| Check | Result |
|---|---|
| Old `agent-…` folders renamed | 43 of 43; 0 left; `--continue` in the test folder answered from the earlier request |
| New agent conversation (Qwen3 4B, `-y`) | `chat_20261203_093116_fea3/`: 6 messages (request, 2 tool calls, 2 tool results, answer) and `checkpoints/1/` with the file before the change |
| New chat through `/v1/chat/completions` (2 turns) | `chat.json`, `events.jsonl`, `ledger.json`, `kv/memory.kv` (122 MB); turn 2 first token 158 ms (turn 1: 1184 ms) |
| Delete | `saved_kv: true`, `folder_removed: true`; folder still gone after 120 s |
| Import again from the backup | 26 `skipped: already in the Engine`, 18 `skipped: no messages found`, 0 mismatches |
| Every folder (73) has `chat.json`, `events.jsonl` and at least one message | yes (`chats-report.md`) |

`chats-report.md` lists every chat (titles left out here; the copy in the home has them): source, messages, tool steps, cards, ledger, KV size,
checkpoints, blobs. `scripts/chats_report.py <chats folder> <out.md>` makes it again.

## Not checked

- The race of run 91 (a card finishing right after a delete) was not made to happen again: in this
  run the deleted chat's card was never queued. The new check is in the code path that wrote it.
- Agent conversations keep only the App view (`app.message`), not `message`/`tool_call` events, so
  the Chat Map and recall do not index them yet.
- The checkpoints of the 5 old agent conversations (October/November) were removed by the 30-day
  checkpoint rule; the copies are in the backup folder.
