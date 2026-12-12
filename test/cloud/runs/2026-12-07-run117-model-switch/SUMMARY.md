# Run 117: one-session model switching

Result: local switching and recovery after provider errors worked. This is not an all-pass run. Gemini rejected the supplied key. Named tool_choice was not consistently followed. No Engine source was changed.

## Setup

Windows laptop, existing release executable from cluaiz-keys. SHA-256: `82c63d7b9d1bb3fa14478cee157f52bbce1d8125c175e6fe4c5afbf64b646bc6`. Binary size and modification time stabilized across two checks five seconds apart and its hash was unchanged after the run. No build was started. Isolated temporary CLUAIZ_HOME, loopback port 8011. Server stopped after the run. GPU layers explicitly 0; local context explicitly 2048; context shifting auto. Hardware inventory was not collected. Local model registry entries were copied from isolated test homes; weights were read in place without modifying source registries.

Local A: Qwen3.5 0.8B Q4_K_M. Local B: SmolLM2 360M Instruct Q8_0. Provider: Gemini gemini-2.5-flash, saved context 1048576. Key supplied only through process env. Key and tokens are absent from raw records.

## Method

Run `python test/cloud/runs/2026-12-07-run117-model-switch/probe.py` with GEMINI_API_KEY already in the process environment. The script does not read a credential file. It creates exactly one session and uses history=engine for every chat request. Sequence: A, B, provider, A, provider, B, A. Each stage asks for the first message, previews an oversized request, tries a named marker tool with thinking off and on, temperature 0.2 and max_tokens 32, and reads sessions.messages. Four real filler turns are added at B. Raw HTTP requests, replies, timings and context reports are in raw.jsonl.

The initial client-history diagnostic is retained separately. It sent only the newest message with the API default history=client, so its recall failures are a harness configuration issue, not a model-switch bug. The final probe explicitly selects history=engine.

## Checks

| Check | Result | Evidence and limits |
|---|---|---|
| Local A to B recall | PASS | B quotes violet otters and lanterns from the first turn |
| Local to provider recall | FAIL / blocked | Both provider stages returned HTTP 502; upstream 400: Please pass a valid API key |
| Provider failure to local, and back to A | PASS | Four local recall checks after the initial A answer passed, including B and A after provider failures |
| Context limit follows provider target | PASS preview only | Provider previews use n_ctx=1048576 twice; oversized local previews reject 9601 tokens against available 1944 or 1976 |
| Long local chat budgeting | PASS budget pressure, compaction not proven | Reports use n_ctx=2048; B has messages_over_budget=2 and needs_compaction=true. Final A has messages_over_budget=4. compaction remains null. No successful provider generation or provider compaction was possible |
| Named tool_choice and tools | FAIL | 2/10 successful local flag requests returned tool_calls; other answers were text despite named marker choice |
| Thinking on/off | PASS Qwen, unsupported behavior on SmolLM2 | Qwen off reports 0 reasoning tokens; on reports 298, 220 and 109. SmolLM2 reports 0 in both modes |
| Temperature | PASS request accepted, effect unknown | 0.2 accepted on all 10 local flag requests. A stochastic effect cannot be inferred from one sample |
| max_tokens | PARTIAL | Off answers stay at or below 32 completion tokens. On reports total completion 301/252/141 including reasoning; visible-answer limit and total reasoning budget are distinct. This run does not prove a total-token cap |
| No errors | FAIL | 19/25 chat requests HTTP 200; 6/25 provider requests HTTP 502 |
| No lost user message | PASS | 25/25 submitted user messages present in final sessions.messages, including provider failures; total 43 messages, 18 assistant messages |
| Every successful answer saved | NOT PROVEN | 19 successful requests but 18 assistant entries; tool-only answer representation needs further investigation |

## Reproduction notes and failures

1. Invalid provider key: create isolated provider with key-env GEMINI_API_KEY, create session, send model gemini/gemini-2.5-flash with that session and history=engine. Engine returns 502 provider_error wrapping upstream 400 invalid key. This is a credential blocker, not evidence of a switching defect.
2. Named tool choice: use the same session after A to B and four filler turns, return to A, send marker(value=violet), tool_choice={type:function,function:{name:marker}}, temperature=0.2, max_tokens=32. A responds in text instead of a tool call. Raw records preserve exact requests and replies. No fix attempted. Tool quality and inference enforcement are not separated by this test.
3. Compaction: after four filler turns on B, context.report says needs_compaction=true but compaction=null. Budgeting is observed; an executed compaction is not established. No fix attempted.
4. Message accounting: compare 19 HTTP-200 chats with final 18 assistant entries and 25 user entries. The script preserves tool-only responses, so investigate representation before labeling this data loss.

## Files

- probe.py: reproducible test script.
- raw.jsonl: final Engine-history run, all HTTP replies and reports.
- client-history-diagnostic.jsonl: initial default-history diagnostic.

App follow-up: retired wasm_firewall, vectorize_user_input, vectorize_ai_response and enable_kvcache controls removed in App commit b712739. App TypeScript command `npx tsc --noEmit -p app/tsconfig.json` exited 0 after removal. No browser visual check was performed. No push.
