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
| `commands.rs` | Numbers and first answers of pause, resume and interrupt |
| `refusal.rs` | What a refused packet or command tells the client: a stable reason and the expected value |
| `leases.rs` | Open calls: one client per call, one call per chat, a total and a per-user limit, expiry, take-over |
| `capabilities.rs` | Whether the chosen models and voice declare the requested language. Unknown stays unknown |
| `language_match.rs` | How well a declared language tag fits a requested one, and which declared tag is used |
| `certainty.rs` | Whether a transcript comes from clear speech, or the caller is asked to repeat |
| `spoken.rs` | The part of a written answer that is read aloud, and where a long one ends |
| `failure.rs` | The role, reason and retry hint of a failed turn; the reasons a failed job may show |
| `policy.rs` | Key groups a call or a job needs, and `Room`: whether one more job may start |
| `jobs.rs`, `requests.rs` | Background jobs: start, repeat, status, answer and cancel; the remembered `work.start` requests |
| `work.rs` | Receipts of the jobs of one call |
| `turn.rs` | The end of a turn from speech scores (hands-free input) |

## Decisions

| Decision | Why | Alternative not taken |
|---|---|---|
| A turn carries its own cancel flag and generation | A late model answer from an interrupted turn cannot reach the next one | One flag per call: resetting it for the next turn would revive the old one |
| The client acknowledges samples it played | The Engine makes speech faster than it is heard, so only the client knows what was heard | Count sent bytes |
| Uncertain speech is asked again, not answered | A recognizer writes text for silence too; an answer to it looks like the call talks to itself | Answer every transcript |
| `certainty.rs` checks the recording and the text's shape, not words | The recognizers return no confidence value, and word lists would work for some languages only | A list of known false phrases |
| Jobs of all users together leave one slot free (`serving.slots` - 1 at most) | A job that takes the last slot makes every caller wait for it | Queue the job, count per user, or raise the setting for the user |
| A job uses the chat model of the open calls | Another model is loaded only when the running turns end, so both the job and the calls would wait | Load the agent's model anyway |
| A call uses the chat model of the running jobs (`Jobs::admit_call`) | The same wait from the other side: the call would be silent until the job ends | Start the call and let its first turn wait |
| A request fits every region of its language; the region that is used is reported | A voice declares `en-us`, a user asks for `en`: refusing it leaves the call silent | Exact tags only; replace the region without telling |
| Two different scripts never fit, and a script only the model names stays `Unknown` | `zh-Hant` read as `zh-Hans` gives text the user may not read. The parser in the crate (`icu_locale_core`) knows no usual script of a language, and a list of our own would favour some languages | Likely-script data (`icu_locale`), a new dependency |
| A user may take over their own call on a chat (`start_or_replace`) | A reloaded client has lost its lease and would wait until the call expires | Shorter leases: a phone that sleeps for a moment would lose its call |
| A refused command uses its number, and a refusal names the expected one | The client counts what it sent; without this, one refusal would block every later command | Keep the number for the next command |
| A long answer is spoken up to the end of a sentence, counted in characters | A Hindi letter takes 3 bytes and an English one 1, so a byte limit would cut Hindi three times earlier. Sentence ends come from Unicode text segmentation (UAX 29), so no list of marks or languages is kept | A byte limit; refuse to speak a long answer |
| Limits and times are settings (`voice`, `engine/core/src/voice.rs`); packet and playback sizes are constants | A server for many people needs other limits than a laptop; a client is written against the packet sizes | Constants for all, or settings for all |
| An API key needs `chat`, `sessions` and `audio` (a call) or `chat`, `sessions` and `agents` (a job) | `voice` must not open a group the key was not given | Check the `voice` group alone |
| Tables, code and web addresses stay on the screen | They cannot be followed by ear; the written answer is complete | Read everything |

## Tests

`cargo test -p cluaiz-api --lib voice::` runs the unit tests of this folder. On 2026-12-23 the same files ran in a
small crate that includes them by path (Windows 11, rustc 1.94.1): 66 passed, 0 failed. `api/tests/voice_overlap.rs`
runs one background job of 60 s with three follow-up turns during it and one result after it; it ran in 60.06 s.
Both use injected text and samples, no model.

## Failure and recovery

- A failed role ends the turn and the call listens again. A failed voice keeps the written answer.
- A client that disappears: `Calls::reap` ends its call after the lease time and frees the place. A client that comes
  back earlier without its lease takes the call over.
- A lost reply: the same packet, command or job request again gets its first answer.
- A repeated `end` succeeds; a start key that was already used by a closed call is a conflict.

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| CEP methods `voice.*` and `work.*` | A client starts a call through them | The full `cluaiz-api` build and a call with real models |
| A call with real models | Speed, wrong words and echo are unknown until then | Whisper base, a small chat model and Kokoro on a test machine |
| What was heard of an interrupted answer | The chat log keeps the whole answer, so the next answer may refer to unheard text | The played sample count written to the chat log |
| Hands-free input | `turn.rs` and the detector adapters in `engine/onnx/src/audio/turn.rs` have no caller | Detector models, their admission and echo tests |
