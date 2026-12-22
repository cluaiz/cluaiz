<!-- name: api/src/voice
description: The state and rules of one voice call: microphone packets, turns, playback, leases and background work. -->

# Voice calls (`api/src/voice/`)

The rules of one voice call, without a model and without HTTP. A call takes microphone packets, turns one
utterance into one chat turn, plays the answer in acknowledged parts and can be interrupted at any point.
Every type here is plain state, so each rule has a unit test that needs no model file.

| File | Owns |
|---|---|
| `session.rs` | States of a call, turn numbers, generations and epochs. A cancelled turn is refused everywhere by `accepts` |
| `frames.rs` | Mono PCM16 at 16 kHz in numbered packets: a repeated packet is acknowledged once, a gap is an error, 60 s at most per utterance |
| `playback.rs` | Speech in ordered parts of up to 250 ms, 2 s unacknowledged at most |
| `call.rs` | One call: input, transcript decision, playback and work receipts together |
| `leases.rs` | Open calls: one client per call, one call per chat, a total and a per-user limit, expiry |
| `capabilities.rs` | Whether the chosen models and voice declare the requested language. Unknown stays unknown |
| `certainty.rs` | Whether a transcript comes from clear speech, or the caller is asked to repeat |
| `spoken.rs` | The part of a written answer that is read aloud |
| `failure.rs` | The role, reason and retry hint of a failed turn |
| `policy.rs` | Key groups a call or a job needs, and the slots background work needs |
| `work.rs`, `requests.rs` | Receipts of background jobs in a call; repeated `work.start` requests |
| `turn.rs` | The end of a turn from speech scores (hands-free input) |

## Decisions

| Decision | Why | Alternative not taken |
|---|---|---|
| A turn carries its own cancel flag and generation | A late model answer from an interrupted turn cannot reach the next one | One flag per call: resetting it for the next turn would revive the old one |
| The client acknowledges samples it played | The Engine makes speech faster than it is heard, so only the client knows what was heard | Count sent bytes |
| Uncertain speech is asked again, not answered | A recognizer writes text for silence too; an answer to it looks like the call talks to itself | Answer every transcript |
| `certainty.rs` checks the recording and the text's shape, not words | The recognizers return no confidence value, and word lists would work for some languages only | A list of known false phrases |
| A background job is refused with one slot (`serving.slots`) | The job would hold the only slot and the caller would wait for it | Queue the job, or raise the setting for the user |
| An API key needs `chat`, `sessions` and `audio` (a call) or `chat`, `sessions` and `agents` (a job) | `voice` must not open a group the key was not given | Check the `voice` group alone |
| Tables, code and web addresses stay on the screen | They cannot be followed by ear; the written answer is complete | Read everything |

## Tests

`cargo test -p cluaiz-api --lib voice::` runs the unit tests of this folder. On 2026-12-23 the same files ran in a
small crate that includes them by path (Windows 11, rustc 1.94.1): 40 passed, 0 failed. `api/tests/voice_overlap.rs`
runs one background job of 60 s with three follow-up turns during it and one result after it; it ran in 60.06 s.
Both use injected text and samples, no model.

## Failure and recovery

- A failed role ends the turn and the call listens again. A failed voice keeps the written answer.
- A client that disappears: `Calls::reap` ends its call after the lease time and frees the place.
- A repeated `end` succeeds; a start key that was already used by a closed call is a conflict.

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| CEP methods `voice.*` and `work.*` | A client starts a call through them | The full `cluaiz-api` build and a call with real models |
| A call with real models | Speed, wrong words and echo are unknown until then | Whisper base, a small chat model and Kokoro on a test machine |
| What was heard of an interrupted answer | The chat log keeps the whole answer, so the next answer may refer to unheard text | The played sample count written to the chat log |
| Hands-free input | `turn.rs` and the detector adapters in `engine/onnx/src/audio/turn.rs` have no caller | Detector models, their admission and echo tests |
