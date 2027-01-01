<!-- name: api/src/handlers/chat
description: The chat pipeline behind POST /v1/chat/completions and the CEP chat, sessions, context and approvals methods: memory, project files, tools, context plan, the model, the agent loop with approvals, and the answer. -->

# Chat pipeline (`api/src/handlers/chat/`)

Every chat request to the Engine goes through this folder: `POST /v1/chat/completions` (OpenAI-compatible,
streaming or not) and the CEP `chat.*`, `sessions.*`, `context.*` and `approvals.*` methods. It prepares the
prompt, runs the model and its tool steps, and returns the answer with thinking kept apart.

User-facing reference: [chat_completions.md](../../../../docs/api/inference/chat_completions.md).

Note recall reads the configured primary. A note-store error stops preparation
with `notes_unavailable`; remember/forget tools return their storage failure.
The line that says to call `remember` first is sent also beside a suggested tool. Without it a
30B model kept 6 of 24 "remember this" requests, and 0 of 16 when a tool was suggested; with it 22 of 24.
Rerun the prompt part with `cargo test -p cluaiz-api --test remember_line_contract`.
The existing application-user and scope filters still select visible notes.
The `agent_run` schema reads direct agent definitions from their primary. Read
failures stop preparation with `agents_unavailable`; a tool call reports its store
error instead of treating an unavailable definition as absent.
Project selection reads primary metadata. A store failure returns
`project_unavailable` instead of selecting the open workspace.
Project-memory reads also use their primary. A failure stops preparation with
`project_memory_unavailable`; the embedding index skips that failed project
instead of retracting its facts from an empty scan.

## How one request flows

![One chat request: the request, preflight (model, memory, project files, tools, context plan), dispatch, the agent turn, the approval gate for each tool call, then the answer with its context report](../../../../docs/assets/api/chat-pipeline.png)

1. `mod.rs` refuses a `session_id` the Engine did not make (404 `session_not_found`, before anything is written; ids come from CEP `sessions.create`), applies `storage` and `history`, rejects empty `messages`.
2. `preflight/` does everything before the first token (model, memory, project files, tools, context plan).
3. `agent_loop.rs` (stream) or `non_streaming.rs` (one JSON) runs the turn through `api_turn.rs`.
4. Each tool call passes the approval gate (`authorize.rs`); `tool_turns.rs` adds the step and generation goes on.
5. The answer: `content`, `reasoning_content`, tool events, `context_report`.
   Usage and the remaining answer budget read the report from this request. Preflight reuses one installed-model snapshot for lookup and metadata. When idle, `background.rs`
   enriches the chat's cards.

## Files

| File | What it does |
|---|---|
| `mod.rs` | entry `chat_completions` (registered in `routes.rs`); `unknown_session` refuses a session id with no header and no events (temporary chats and `storage: "none"` are not checked); `request_project` finds the request's project (`project_id`, else the project its chat was last used in, `memory/routes.json`) and records a new one in the chat's header; the whole request runs in that project (`ToolsEngine::in_project`; streamed answers through `InProject`, the progress stream's own task gets the same project), so tools run in its folder and its `.agents/` files go into the prompt; `engine_history` applies `storage` (`engine`, `external`, `none`) and `history` (`client`, `engine`) |
| `types.rs` | the request (`ExternalChatRequest`, OpenAI fields plus the Engine's own; `turn`, set only inside the Engine, says whether a call, a chat or a job asks), field checks, the live stream registry `ACTIVE_STREAMS` |
| `processing.rs` | with `stream` and `return_progress`: progress events from before preflight, so file decoding and model load are visible |
| `preflight/mod.rs` | `PreparedChatContext::prepare` and `dispatch`. `prepare` runs three step files in order, then plans the context and builds the request |
| `preflight/model.rs` | step 1, `resolve_model`: the slot, a provider or local model, load, settings, chat template, the context limit |
| `preflight/history.rs` | step 2, `prepare_history`: `max_tokens` check, the ledger, the rendered history, memory notes and project files |
| `preflight/tools.rs` | step 3, `choose_tools`: the tool choice, the tools offered (Engine, memory, extension, client, template) and the tool budget |
| `preflight/turn_parts.rs` | Split from `preflight` unchanged, its public items re-exported there: `TurnMemory`, the final-answer step without tools, `media_continuation`, `context_report`, `tool_event`, `record_turn` |
| `admission.rs` | who generates next on the loaded model: as many turns at once as `serving.slots` (default 1, one turn at a time; with more the turns share the model's steps, `engine/runtime/src/batch_host.rs`), a queue per organisation served round robin, HTTP 429 `busy` with Retry-After when the queue is full (`serving.max_queued`, `per_org_max_queued`) or the wait passed `serving.queue_timeout_seconds`. Turns of one model share the slots; a turn for another model (its `model`, else the chat slot's) starts only when no turn runs, and later turns wait behind it, so a switch never unloads a model a turn still uses (run 118: 10/10 switches failed with "No model loaded in EngineHost"). Held in `PreparedChatContext.admission` until the answer ends; an agent run inside a turn (`within_turn`) and a provider's model do not queue. Why: before, every request waited on the model's lock with no limit and no order between users (alternative not taken: one llama.cpp context per user, which costs the model's KV once per user). A queued turn is a `Waiting` guard: dropped before its grant (client gone, a timeout around the request) it leaves the queue; dropped after its slot was given but before it took it, it gives the slot back and the next waiting turn starts; a grant that comes in the same moment as the queue timeout is taken. Grants are sent under the queue lock and the guard checks under the same lock, so a slot is counted back exactly once. Why: before, a slot given to a request that was dropped right then stayed counted as running, and with one slot every later chat answered `busy` until a restart (alternative not taken: a tokio `Semaphore`, which is cancel-safe but cannot hold the per-organisation round robin and the one-model-at-a-time rule). Tests: `another_org_goes_next_even_behind_many_turns`, `a_full_queue_and_a_long_wait_are_busy`, `an_org_limit_leaves_room_for_others`, `as_many_turns_run_as_the_model_has_slots`, `a_turn_for_another_model_waits_for_the_running_turns_and_the_rest_wait_behind_it`, `turns_of_the_same_model_share_the_slots`, `a_slot_given_to_a_turn_that_went_away_goes_to_the_next`, `a_turn_dropped_while_queued_leaves_the_queue`, `a_grant_that_comes_with_the_timeout_is_counted_once`, `many_turns_that_time_out_or_go_away_never_lose_or_exceed_a_slot` (600 turns, 2 slots, 4 threads, a third aborted; ends with 0 running and 0 queued) |
| `agent_loop.rs` | the SSE stream: content and `reasoning_content` deltas, tool events, permission requests, the context report, `[DONE]` |
| `non_streaming.rs` | the same turn as one JSON; `separate_reasoning`; `finish_reason`. For a spoken turn (`turn_text`, set only inside the Engine) the reply and the chat log hold the text that `listener.rs` gave out; when the turn is stopped, only what the voice handed on of it (`given.rs`) |
| `listener.rs` | the answer as a spoken turn hears it while the model writes: without thinking, also with unknown marks or a second block, and without tool calls. Text chats do not use it |
| `stoppable.rs` | waiting that ends when the chat is stopped: for an approval, and for a tool, which runs in a task of its own. A command or script is ended with all it started (`cluaiz_agents::execution::until_stopped`). Everything else goes on and its result goes nowhere, because breaking off a request to a server or a write leaves half of it behind. Engine functions (tool search, memory) take milliseconds and are waited for. An agent the model asked gets the same stop flag (`agent_tool.rs`). Tests: `a_stop_ends_the_program_of_a_call_at_once`, `other_work_goes_on_and_a_call_nobody_stops_gives_its_result`. Not chosen: dropping the tool's future, which leaves its program running |
| `given.rs` | what a spoken turn gave out of an answer. The voice hands on whole sentences and may be stopped in one; the chat asks here before it writes its log. Text chats do not use it |
| `api_turn.rs` | the API side of an agent turn (`cluaiz_agents::turn`): thinking filter, calls found only in the answer, tools run through the approval gate. A call of a loaded skill is answered at once with `tools.guidance_only`: the model has its instructions, so nobody is asked and nothing runs (`api/tests/skill_call_contract.rs`). A skill whose package has a function named like the skill (`speech`) is that function's call: it goes through the approval gate and runs (same test) |
| `tool_parser.rs` | `extract_tool_call`: a `<tool_call>` block, also inside markdown fences or with nested JSON |
| `tool_turns.rs` | each tool step adds one assistant and one tool message and re-renders, so the unchanged start keeps its KV cache; `final_answer`; `media_pivot` (image and audio steps) |
| `authorize.rs` | `assess`, `request`, `wait`: the approval gate under the request's `approval_mode` |
| `tool_budget.rs` | small models (under 2 billion weights, llama.cpp's count) get only client tools, bound tools and tool search (`small_model_tools`) |
| `agent_tool.rs` | `agent_run`: offered when the chat's session has agents; runs one through `agents.run` (boxed future, since the agent's turn goes through this pipeline again), question authored by the asking agent, at most four agents deep |
| `automations.rs` | saved automations of the current project (`automation.<name>`) offered like tools when they fit |
| `project.rs` | `~/.cluaiz/CLUAIZ.md`, the project's `AGENTS.md`, `.agents/` rules, skills and facts, and its sources (saved websites and APIs, only for a caller who may read them: `reader`), within a share of the context |
| `written_calls.rs` | in a spoken turn, a line in which the model writes a call as text (`call web-search`) is neither spoken nor logged. It is known by the exact name of a function or tool with `-` or `_` in it at the start of the line, so no word list is kept; a sentence about a tool stays. In a voice call a written `start_job` is made like a proper call, with the same approval, so the model does not claim work that never started: with some wordings of the instructions Gemma 4 E4B wrote its calls this way in 30 of 73 test answers (2026-12-24). Only in a turn that has made no call yet, once, when it stands alone at the start of a line, its arguments are whole and fit the schema of the function offered in this turn, and the model has not read it: neither its letters nor, in another form (JSON, several lines, other order), a text with both the function's name and the same task. In a block of code (fenced by the Markdown rules, or indented), anywhere below a line that ends with a colon, in quotation marks, a list, a table, a sentence or the task of another call it is not made. The same task under two titles is made once. Tests: `written_calls::tests`, and `hands_written_tests.rs` and `hands_jobs_tests.rs` in `cep/methods/voice` for the whole turn. An example that the model invents and writes alone on a line cannot be told apart; that is why only `start_job` of a call is made, which tells the user what was started and can be stopped. What runs after it is asked for as in every job. Gemini gets the text its page names for a call without a signature (`crate::providers::unsigned_call_data`) |
| `turn_tools.rs` | functions that Engine code gives to one turn (`ExternalChatRequest::turn_tools`): a voice call gets the ones that give out work, a background job the ones that save automations and make agents. Never read from a request body. `check` looks at a call before the user is asked, so a call that cannot be done goes back to the model and nobody confirms it; it also says what the approval shows of a call whose arguments are only an id, and how much an installed model thinks in the next step |
| `ingest_events.rs` | the chat's event log (messages, tool steps, loads, compaction, the answer); an answer without text keeps its place and says why in `no_answer` (`empty`, `only_thought`, `stopped`, `not_told`), and `sessions.messages` leaves it out; a user message names who asked (`author.user`); `log_job` writes the result of a background job, `log_unasked` what a call said by itself (`said`), `add_late_step` puts a call that was made after the answer into the ledger; temporary chats log nothing. Public for the automation host, which reads a chat's history (`history_messages`) and logs a step's tool rounds and final answer (`ingest_turn`). A message over 8 KB is logged as a blob reference; engine-mode history and the client-mode compare read its text back (`with_blob_texts`). A message's media parts are logged as `attachments` (`{name, type, size, part}`; a data URL kept as a session blob up to `media.limits.max_input_bytes`, any other source as `url` without its query string and fragment, which can hold a signed URL's token), so the log keeps what the model saw (`a_message_with_media_logs_its_attachments`) |
| `recall.rs` | auto-recall of earlier messages left out of the prompt; the Chat Map of up to 4 chats in RAM |
| `semantic.rs` | notes and project facts matched by meaning (the `embeddings` settings' model for sources `note` and `fact`); items and vectors live in the memory sessions `memory_notes` and `memory_project_<hash>`; word matching when the source is off or the model is missing or busy |
| `context_plan.rs` | how earlier turns are rendered, ledger compaction, the context report plan; `media_first`; `noted` puts what the caller knows for this one turn (`ExternalChatRequest::turn_note`, set only inside the Engine by voice calls: how far the jobs are) before the words of the user, in the prompt and never in the log; `ask_before` puts a user message (`chat.unasked`) before a message the assistant wrote without being asked, because Anthropic, Gemini and many chat templates want the user first and both in turns (`a_message_nobody_asked_for_gets_a_user_message_before_it`); `append_client_calls` turns the `tool_calls` a client sends back into `<tool_call>` blocks and, for a provider's model, keeps only the fields that provider lists for clients (`Compat::client_call_fields`: Gemini's thought signature; nothing for others), so a chat that moves from Gemini to Groq sends Groq the plain call. The client gets the same fields with the call in `api_turn.rs` (`crate::providers::client_tool_call`). Tests: `a_gemini_signature_the_client_sends_back_goes_to_gemini` (parallel calls, only the first signed), `another_provider_gets_the_plain_calls_even_when_the_client_sends_a_signature`, `only_a_plain_signature_string_is_carried`; the whole path from the recorded Gemini stream is `providers::tests::a_gemini_signature_survives_the_whole_client_round_trip` |
| `live_ledger.rs` | the ledger of a chat without a session id, in memory, so earlier turns render the same and the KV cache is reused (`preflight/history.rs`) |
| `background.rs` | idle-time card enrichment (title, motive, summary, at most 80 tokens, thinking off); stops when a request arrives |

Used by CEP methods: `recall.rs` (`sessions.*`), `authorize.rs` (`approvals.*`), `context_plan.rs`
(`context.*`), `background.rs`, `ACTIVE_STREAMS` (`chat.cancel`, `chat.skip_reasoning`). Usage JSON and SSE
payload: `turn_end.rs` (with `usage.mtp` when the engine drafted).

## Decisions

| Decision | Why (evidence) | Alternative not taken |
|---|---|---|
| Every budget is decided once in preflight, with real token counts, before generation | the context llama.cpp really created is known only after load | estimating before load |
| Function schemas go into the `ChatEnvelope` struct (`tools`), not patched into the prompt JSON | an image or audio request is built from the struct, so it gets the same schemas (run 76: `get_weather` called 9 / 9 on image requests) | patching the JSON after the struct is built |
| At the step or repeat limit, ask once more with no tools and return that as the answer | run 73: the terminal agent at `--max-steps 2` gave a final answer 3 / 3; API final answers 5 / 5; run 79: image request with `max_steps: 1` 3 / 3 | keep the tools and send `tool_choice: "none"` (keeps the KV cache, but the model still sees the functions it looped on); the owner chose removing them |
| A call cut by the token limit is not sent; the reply is the text before it with `finish_reason: "length"` | run 73: cut client calls 0 / 5 sent, `finish_reason` `length` (`engine/llama/README.md`) | sending the half call |
| `max_completion_tokens` (else `max_tokens`) is one budget for the whole turn; `max_completion_tokens` wins when both are sent | before, every tool step got the full limit again (run 78); OpenAI treats `max_tokens` as deprecated | a limit per step |
| Media parts of a user message go in front of its text (`media_first`, each group in the client's order) | run 76, Qwen3.5-0.8B with Engine tools, text then image: 0 / 10 answers about the image before, 10 / 10 after | the client's order |
| `response_format` with callable client tools is not grammar-enforced | one grammar for both let small models write JSON instead of a call; llama-server cannot hold both either; an opt-in grammar for "a call or the schema's JSON" is behind `CLUAIZ_JSON_TOOLS_GRAMMAR=on` (run 80: valid JSON 8 / 10, weather calls 10 / 10) | one grammar for schema and calls |
| `http_request` is offered for the project's saved APIs when the `http-request` plugin is not installed, for their addresses, methods and saved keys only; a write or a call with a key asks first in every approval mode | a saved API must work without an installed plugin; the request, approval and network checks are the plugin's (`plugins::http::call`) | offering it for any address; replacing the installed plugin, which also uploads files |
| `tool_choice` named function keeps only that client function and leaves the Engine's own out | OpenAI's meaning of a named choice | llama-server's way (an object falls back to auto) |
| With `tool_choice` "none" the project part of the system prompt has instructions, always-on rules and memory facts, but no index of rules and skills and no sources; a matched item that does not fit is left out | those lines say "call read_item", which this request does not offer: Qwen3 4B began the answer of an automation's `ask` step with "read_item math" in 3 of 3 runs (2026-12-31) | remove such a line from the answer afterwards: it can be text the user asked for |
| A tool loaded with `load_tool` adds its functions to `tools` for the next steps, on image and audio requests too (`media_pivot` carries them, `media_continuation` and the provider start prompt add them) | run 73: on image requests the loaded functions were missing, so the model called `load_tool` again until the repeat limit (3 / 3); OpenAI and llama-server take `tools` with each request, and OpenAI's `tool_search` makes a loaded function callable in the same turn (developers.openai.com/api/docs/guides/function-calling, read 2026-11-26) | listing every installed tool's functions from the start (too many tokens for small models) |
| A loaded GGUF model under 2 billion weights gets only client tools, bound tools and tool search; `read_item`, memory, notes, `task_update` and flows are left out (`small_model_tools: "lean"`, default; `"full"` turns it off) | run 77 (partial, one pass): Llama 3.2 1B 32 / 40 with client tools only, 6 / 40 with the Engine's context tools (`read_item` on 29 / 40 prompts, 414 steps); Qwen3 0.6B thinking off 27 / 40 to 21 / 40. Not a proven boundary: Llama 3.2 3B looped too, and the setups also differ in route | a fixed tool count for every model; per-model lists |
| `required` holds only for the first answer | otherwise every step is forced to call until `max_steps` | required on every step |
| At the limit, only the text before `<tool_call>` is the answer | a call that is not run is no part of the answer | giving back the text of the call |
| The system prompt stays the same; per-message hints go into the user turn | keeps the KV cache valid across turns | hints in the system prompt |

## Request fields checked here

| Field | Rule | Proof |
|---|---|---|
| `n` > 1, `logprobs: true`, `top_logprobs` > 0 on an installed model | 400 `unsupported_parameter`, `param` = the field, before any model load (SSE error chunk + `[DONE]` when streaming); not checked or forwarded for a provider's model | live 2026-11-22, OLMoE-1B-7B, port 8013 |
| `logit_bias` | token id string -> -100..100, into llama.cpp's logit-bias sampler; a non-id key, a value out of range, an id past the vocabulary, or any map on a non-GGUF model: 400 `invalid_value`. A provider gets the map unchanged | live 2026-11-23, Qwen3.5-0.8B: `{"57590":-100,"11751":-100}` -> `Lyon`; `{"10025":100}` -> `Blue` 12 times; bad maps -> 400 |
| `parallel_tool_calls` | `true`: the template and call grammar allow several calls in one answer (llama.cpp `inputs.parallel_tool_calls`); the answer is read to its end and every call runs, or every client call comes back in one `tool_calls` list (index 0, 1, ...). Missing or `false`: one call per answer, as llama-server. Before 2026-12-07 the flag was dropped and only the first call was read | run 116 |
| `tool_choice` | `"auto"`, `"none"`, `"required"`, `{"type":"function","function":{"name":X}}`; else 400. Image and audio steps drop it after the first answer; with `"none"` a call written anyway comes back as `content` | runs 68, 73 |
| `response_format` without client tools | the Engine's own functions are left out (`schema_alone`), so the schema holds and thinking is kept | run 73 |
| `grammar` with client tools | 400 "Cannot use custom grammar constraints with tools." (llama-server's message, `server-common.cpp:1543-1546`); without client tools the Engine's own functions are left out | llama-server's behaviour |
| `plain_prompt` (only Ollama's `/api/generate`, `/api/chat`; no JSON body can set it) | no notes, no project files, none of the Engine's tools; the client's own functions still go in | run 62 |

## Tested

- 34 unit tests in this folder (`grep -c '#\[test\]'`, 2026-11-26; 3 for loaded functions on media steps: `media_tool_step_tests` in `preflight/mod.rs`); route tests in `api/tests/` (`reasoning_contract.rs`, `media_contract.rs`,
  `processing_contract.rs`, `mtp_contract.rs`). None run since 2026-11-21: the `api` suite builds both
  native backends (`api/README.md`, Tests).
- Live runs, written up in `test/benchmarks/` with raw files in `test/cloud/runs/`: thinking budget (runs 30, 31), KV reuse across turns
  (run 21, `multiturn_cache.py`), tools and schemas (runs 73, 80), final answer at the limit (runs 73, 79), repeat guard (run 81),
  token budget (run 78), media first (run 76).
- Stop during a tool or an open approval, 2026-12-25, Linux, Qwen3 4B, an MCP tool that takes 8 s, `serving.slots` 1 and 2, one run
  each. From `chat.cancel` to the end of the stream: running tool 7.0 s before, 0.02 s now; open approval 119 s before,
  0.02 s now. The five questions after each stop were answered. `api/tests/stop_tools_contract.rs` checks the same with a
  stand-in provider, and that a running command and what it started are ended, that a late approval finds nothing
  (`approval_not_found`), that no result enters the chat and that the chat's next message works.
  It does the same with the command of an agent that the model asked. It passes on Linux and on Windows, where a job object
  ends the command (`agents/src/execution/README.md`, Tested):
  `cargo test -p cluaiz-api --no-default-features --test stop_tools_contract`.
- `work.cancel` in a voice call (same model, 3 slots): the job was over and its approval gone within 0.1 s before and after; the
  call answered the next sentence.
- Not proved: the final no-tools answer with client `tools` at a limit, on an image request, or with inline
  (non-native) tools (Pending).

## Failure and recovery

| Failure | What happens |
|---|---|
| Empty `messages`, unknown model | 400 before any work (also while another request is busy) |
| Model load fails or does not fit | `error_response` with the planner's reason; nothing generated |
| Provider error | the provider's message (`api/src/providers/errors.rs`); in a stream, the last chunk. The tool steps the failed turn finished are kept with its question (`record_interruption`, `turn.interrupted`), so a retry of that question, also with another model, gets them; a call the retry repeats is kept once, compared in its saved, redacted form (`combine_steps`, `a_retry_with_another_model_inherits_the_interrupted_work_once`) |
| Context full | ledger compacted, recall instead of repeating, last resort the engine drops the oldest turns; the context report says what was dropped |
| Tool call needs approval | the turn waits; rejected or timed-out calls go back to the model as a refused result |
| Unreadable call, or answer only in thinking | corrected and asked again, not run (`cluaiz_agents::turn`) |
| Step or repeat limit | one more answer without tools (`prepare_final_answer`, `agents/src/turn.rs`); a call in it is not run, the text before it is the answer |
| Cancel | `chat.cancel` sets the flag of that stream and nothing else; its generation stops and no further tool or step starts. The wait for an approval ends at once and the approval is gone; so does the wait for a tool (`stoppable.rs`). Other chats go on (`test_cancel_stops_only_the_named_stream`) |
| Embedding model missing | word matching for notes |

Cost of the final answer at the limit: the tool schemas leave the prompt, so it is processed again without the
KV cache.

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| Parallel calls the Engine ran in the current turn are written back one call, one result at a time (`tool_turns::step_messages`) | Gemini 3 refuses calls and results interleaved this way (https://aistudio.google.com/docs/thought-signatures?generate-content=true, read 2026-12-23); the client-run path sends them grouped | group a step's parallel calls in one assistant message, then their results |
| A raised `serving.slots` does not start turns that already wait (`admission.rs` starts waiting turns only when a turn ends or a waiting turn leaves) | waiting turns keep waiting until the next turn ends, or time out | call `pass_on` when the capacity grows |
| Admission uses the current `serving.slots` while the loaded model fixed its slots when it loaded (`engine/runtime/src/native_load.rs`: `n_seq_max` from `serving.slots`; `host_load.rs` keeps that count) | after a change without a reload, more turns may be admitted than the model has slots, or fewer | take the capacity from the loaded model |
| Route and unit tests not run since October and not in CI (`logit_bias_takes_token_ids_and_openai_range`, `approval_mode_tightens_and_names_the_field`, `tool_choice_takes_openai_forms`) | the api suite builds both native backends | a CI job with the CPU backend |
| Earlier tool steps confuse a model whose template has no tool role and no native llama.cpp tool format (Granite 3.1 3B-A800M: 0 / 6 right after a Gemini or Qwen turn with a tool call, 3 / 3 without; run 129) | such a model answers empty or copies `<tool_response>` text after a model switch | open. Checked 2026-12-11: Granite already gets native tools (`[NativeTools] Format peg-native` in the log), so earlier steps already go in as `tool` messages; making role-printing templates count as having a tool role changed nothing (Qwen then Granite, max_tokens 1500: 0 / 3, Granite wrote `<tool_response>` text or nothing). Next: read the prompt Granite gets for the earlier turn's `<tool_call>` assistant text |
| A stopped chat does not tell an MCP server that nobody waits for its answer | the server works on until it is done, for nothing | send `notifications/cancelled` with the request's id from `McpClient` |
| `logit_bias` on an ONNX chat model is refused | no ONNX chat sampler takes a bias | an ONNX logit hook |
| `approval_mode` can only tighten the global mode | loosening per chat needs an owner decision (auth on: one token is every caller) | owner decision, then a rule in `cluaiz_security::chat_security_mode` |
| `approval_mode` `sandboxed` under global `full_access` does not re-check flows | a chat reads only the flow's precomputed `confirm` | the flow's `changes` in `OfferedTool` |
| `logprobs` / `top_logprobs` and `n` > 1 on installed models (400 today) | evaluation clients ask for them | logprobs from `llama_get_logits_ith`; one sequence per answer for `n` |
| Live provider coverage for `tool_choice`, `n`, `logprobs` and `top_logprobs` | the OpenAI-compatible request carries these fields; provider behavior varies | Exercise the fields against the configured providers |
| Final no-tools answer not checked with client `tools` at a limit, on an image request, or with inline tools | runs 73 and 79 covered native tools and one image case | a script for each case; a vision model run |
| Automation chat history sends earlier steps' media again (today `chats::history` sends their text only; the media stays in the log as `attachments`) | a later step's model does not see a file an earlier step sent | a model capability check (a text-only model must get text only, not fail with "does not support image/png input"), a decoded-size budget kept apart from the step's own files with real sizes for URL sources, and a text fallback when a stored source (an expired signed URL) cannot be read |
| Loaded functions on image and audio steps not checked live | the unit tests cover the envelope only | rerun run 73's `media_tools_probe.py` (red image + math) |
| Small-model tool rule not measured live; the 2 billion line rests on partial run 77 (SmolLM3, Qwen3.5 0.8B and 2B missing) | the line may be wrong for some families | finish run 77, then a before/after run with `small_model_tools` lean and full |
| Thinking in the first step is not counted in the `max_tokens` budget | a thinking model can use more than the client's limit | count thinking tokens of every step |
