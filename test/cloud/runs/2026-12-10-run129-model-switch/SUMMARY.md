# Run 129: model switch in the middle of a chat (beta freeze item 11, plan A4)

Date: 2026-12-10. Machine: the owner's Windows laptop (RTX GPU, about 2.3 GB usable VRAM), debug build
of `cluaiz-keys` (6853c78b, then 419c4cf1 for the second half). Isolated `CLUAIZ_HOME`, port 8011.

Models: `qwen3-1.7b-iq4xs` (Qwen3 1.7B IQ4_XS, local), `granite31-3b-a800m-iq4xs` (Granite 3.1 3B-A800M
MoE IQ4_XS, local), `gem/gemini-2.5-flash` (Gemini through its OpenAI-compatible URL, free key from an
env var). Local context: 16,384 tokens (Auto). Every turn uses `history: "engine"` in one session, so
the Engine carries the conversation across the switch.

## What was tested

1. **All 6 switch pairs in one session** (`scripts/a4.py`): order Qwen, Gemini, Granite, Qwen, Granite,
   Gemini, Qwen. Each turn adds a fact and asks for the one before; the last turn asks for all six.
2. **Provider to Granite, repeated** (`scripts/a4b.py`, temperature 0, 3 sessions each): Gemini then
   Granite; Qwen then Granite; Granite then Granite (control).
3. **Granite with a tool call in the history, no switch** (`scripts/a4c.py`, client history).
4. **Long provider history into a small local context** (`scripts/a4d.py`): a 40k-token Gemini turn, a
   fact, then Qwen, Granite, Gemini.
5. **Messages over 8 KB in engine history** (`scripts/blob.py`, `scripts/blob_client.py`).

## Results

| Test | Result |
|---|---|
| 1. six pairs | 6 / 7 turns right. Qwen to Gemini, Granite to Qwen, Qwen to Granite, Granite to Gemini, Gemini to Qwen: right fact; last turn listed all six facts. Gemini to Granite: empty answer |
| 2. before Granite | Gemini first: 0 / 3 right (Granite wrote `<tool_response>` text or nothing). Qwen first: 0 / 3 (Granite repeated the user's sentence). Granite first: 3 / 3 |
| 3. tool call in client history | 2 / 2 right; same without the tool call 2 / 2 |
| 4. 40k history to 16k local | Qwen: "Dropped the 2 oldest messages (38,378 tokens)", prompt 607, fact right. Granite: dropped 39,760, empty answer. Back on Gemini: full history again (prompt 40,291), both the fact and a detail of the long message right |
| 5. over 8 KB | **Bug found and fixed (419c4cf1).** Before: a 9-10 KB first message was missing on the next turn (prompt 435 tokens, "There was no secret number"). After: 4.5 / 10.3 / 34.5 KB messages, next prompt 2,188 / 4,460 / 14,230 tokens, number answered each time; client-mode resend logged no edit |

## What the results mean

- Switching keeps the conversation: facts written with one model are read by the next, local to
  provider and back, and a provider's long history is cut to the oldest-turns-dropped form when the next
  model has a smaller context, then comes back whole on the big-context model.
- The Granite failures follow earlier tool steps, not the switch itself: Granite's template has no tool
  role and llama.cpp gives it no native tool format, so the Engine shows earlier tool steps as
  `<tool_call>` text and `<tool_response>` user messages, and this 3B MoE copies that text or stops at
  once. With the same steps as OpenAI `tool` messages (test 3) it answers right. Qwen and Gemini read
  the same history fine.

## What this run does not prove

- Only three models, one machine, one provider. Anthropic-format providers, vision models and MTP
  models were not switched.
- Compaction (summary) before dropping turns did not run here: the 40k message alone was larger than the
  16k context, so the planner dropped it.
- The Granite case is not fixed (Pending row in `api/src/handlers/chat/README.md`).

## Rerun

Build `cargo build -p cmd`, make an isolated home with `config/model_registry.json` pointing at the two
GGUF files and `config/providers.json` with a `gem` provider (`api_key_env`), set `CLUAIZ_HOME`,
`CLUAIZ_PORT=8011`, the key env var, run `cluaiz serve`, then `python -I scripts/<name>.py`. Engine lines
of both server runs: `results/engine_context_lines.log`.
