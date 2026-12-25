<!-- name: Voice calls (voice.*)
description: A call on a chat: microphone packets in, recognised text, the answer and speech out, with interruption and background jobs. -->

# Voice calls (`voice.*`)

A call lets the user talk with a chat. The client sends what the user says and plays what comes back; the
Engine recognises the speech, answers in the chat and makes the speech. The speech models are installed on this
machine; the chat model is an installed one or a provider's. The chat keeps the texts, so typing and talking can be
mixed. The client decides when an utterance begins and ends: with a button, or by itself.

The voice answers small questions itself and gives every real task to a background job, several at once when the
request has several parts. The call goes on meanwhile, and tells each result when nobody talks
([Jobs](#jobs)).

```mermaid
sequenceDiagram
    participant C as Client
    participant E as Engine
    C->>E: voice.start {session_id, settings}
    E-->>C: {call_id, lease_id, epoch, next_seq}
    loop while the user speaks
        C->>E: voice.input {seq, pcm_b64}
    end
    C->>E: voice.input {seq, final: true}
    loop until voice.listen
        C->>E: voice.events {after, generation, after_chunk, wait_ms}
        E-->>C: {events, audio, next}
        C->>E: voice.played {chunk, samples, complete}
    end
    C->>E: voice.end
```

| Method | Does |
|---|---|
| [`voice.start`](voice.start.md) | Opens a call on a chat |
| [`voice.input`](voice.input.md) | Sends microphone audio |
| [`voice.events`](voice.events.md) | Waits for texts, state changes and speech |
| [`voice.played`](voice.played.md) | Reports what was heard |
| [`voice.interrupt`](voice.interrupt.md) | Stops the current turn |
| [`voice.change`](voice.change.md) | Changes the speed, and how often the voice tells of running jobs |
| [`voice.pause`](voice.pause.md), [`voice.resume`](voice.resume.md) | Closes and opens the microphone |
| [`voice.end`](voice.end.md) | Ends the call |
| [`work.start`](../../agents-tools/work/work.start.md), [`work.list`](../../agents-tools/work/work.list.md), [`work.cancel`](../../agents-tools/work/work.cancel.md) | Starts, lists and stops background jobs of the chat |

## A client's loop

1. Keep one `voice.events` request open with `wait_ms`. Send `next` as `after`.
2. Remember the last chunk you received and its `generation`; send them as `after_chunk` and `generation`, so
   no chunk is sent twice.
3. Play the chunks in order and report each with `voice.played`. The Engine sends at most 2 s ahead.
   The first chunks arrive while the rest is still being made: after a chunk with `last: false` more follow,
   on a slow machine after a pause, and `answer.final` may still be to come. The one with `last: true` may be 10 ms of silence.
4. Drop all unplayed audio at `voice.stop`, and when `generation` changes.
5. Send sound only in the state `listening`, with the `epoch` of the last reply. To talk over an answer, send
   [`voice.interrupt`](voice.interrupt.md) with the reason `speech` and then the packets: the epoch and the packet
   numbers go on.

## Events

| Type | `data` | Meaning |
|---|---|---|
| `transcript.partial` | `epoch`, `seq`, `text` | What was recognised so far, while the user still talks, when the recognition gives it. The whole text each time: it replaces the one before |
| `transcript.final` | `text` | What was recognised |
| `answer.delta` | `sentence`, `text`, `spoken` | The next sentence, while the answer is still being written, with its number from 1. `text` is as written, with the marks, code and tables before it; `spoken` is what the voice reads of it, the same words without marks, or empty when it is not read. All `text` joined are the answer so far, and at the end exactly `answer.final`, unless `voice.shortened` says that it was cut short. The last one may hold only code, a table or a line break: then no sound has its number. Short sentences come together |
| `answer.words` | `sentence`, `words` | When the words of a sentence are heard, for highlighting. Each entry is `[word, start_ms, end_ms]`: the word is counted from 0 in `spoken` of that `answer.delta`, split at spaces and line breaks, and the time from the first sample with this `sentence` number. It comes before the sound, for a long sentence in several events. Only from a voice that knows the times (Kokoro); without this event a client can only estimate them |
| `answer.partial` | `after`, `text` | The unfinished text after the sentence with the number `after` (0: none yet), about every 80 ms. The whole of it each time: it replaces the one before, and the next `answer.delta` or `answer.final` replaces it |
| `answer.final` | `text` | The whole answer, as it is in the chat. It replaces the deltas; speech can come before it |
| `voice.repeat` | null | There was speech, and it could not be read: ask the user to say it again. Nothing was sent to the chat |
| `voice.ignored` | `reason` | Nothing was asked, so nothing is said or shown: `no_speech` (silence or noise), or `echo` (the microphone heard the voice itself, see [Echo](#echo)) |
| `voice.say` | `kind`, `tasks` | The voice speaks by itself: a `greeting` or an `update` on the jobs in `tasks`; see [Speaking first](#speaking-first) |
| `voice.shortened` | `reason`, `spoken_characters`, `characters` | Not all of the answer is spoken; at most one for each turn. `too_long`: it is spoken up to the end of a sentence, at most `voice.max_spoken_characters`. The deltas end there too |
| | also `role`, `retryable`, `spoken_ms` | A model stopped half way: `role` `tts`, or `chat` when the answer itself ends early (`answer.final` then has what was written). `reason` says why (`deadline`, `voice_media`). The `spoken_ms` it had made are played to their end; `spoken_characters` is null, because sound does not say which words it holds |
| `voice.text_only` | `role`, `reason`, `retryable` | The answer is not spoken: `nothing_to_speak` (only code, tables or addresses), `unsupported_language`, or why the speech model failed |
| `voice.error` | `role`, `reason`, `retryable` | The turn failed in the model `role` (`stt`, `chat` or `tts`); `retryable` tells whether saying it again can help. An answer without words is one too: `empty_answer`, or `only_thought` when the model wrote nothing but its thinking |
| `voice.stop` | `reason` | The turn was interrupted or paused |
| `voice.listen` | null | The call listens again |
| `job.*` | see [Jobs](#jobs) | A background job of the user on this chat |

After `voice.repeat`, `voice.ignored`, `voice.text_only` and `voice.error` the call listens again too.

## Speaking first

**A greeting.** When a call opens and nobody says anything for `greet_after_ms`, the voice speaks first, in one sentence
that the model writes for this chat: a new chat is asked what it needs, one with messages or running jobs is picked up from
there. It is made ready during that silence. The first sound of the user cancels it, and so does a job that has something to
tell. There is none after a take-over or a repeated `voice.start`, and none when the model is not ready within 15 s: the call
then simply listens.

**A word on the running jobs.** While jobs run and nobody talks for `update_after_ms`, the voice says in one sentence what they
have done since it last told. It is about steps the jobs really took; without a new step it stays silent. The pause grows with
each update until the user speaks again, up to six times its length, and one single step waits twice as long. Results,
failures and questions of a job come first and are told as `job.report`.

Both are turns without microphone input: `voice.say`, `answer.delta`, `answer.final`, sound, `voice.listen`, with one new
generation. Text and sound are ready before the turn starts, so the state stays `listening` until then, and a user who speaks in
that time notices nothing. They are interrupted like every turn and are not told again. The model has no functions there. With
an installed model they use the slot that is always kept free for the calls, so they take none from a job.

**In the chat** they are messages of the assistant with `said: "greeting"` or `"update"`. They are written with the next message
of the call, or at its end when the chat has other messages: a greeting nobody answered leaves an empty chat empty. A model
that wants a message of the user first gets a short note before them, for every provider and every installed model.

## Echo

A microphone may hear the loudspeaker. A transcript that only repeats what the voice said while it was recorded is ignored.
The letters are compared in their order, with about one wrong letter in four, in every language.

| What the user says | Is |
|---|---|
| Less than 12 letters (4 signs of a script like Chinese), such as "yes" | never an echo |
| The sentence of the voice, after it had ended | kept: more than a loudspeaker says in the 0.4 s it may lag behind |
| The sentence inside a longer one | kept |
| The sentence, word for word, while the voice says it | ignored: nothing tells the two apart |
| An echo written in another script or language than the sentence | kept: it is not recognised as one |

What your app reads aloud outside the call the Engine does not know: name it in `heard` of [`voice.input`](voice.input.md).

## Jobs

A job works in a session of its own, `<chat>/agents/<name>`, with the tools, the project and the approval mode of
the chat. Its events come to the open call of the user who started it. Every one has `task_id`, `title`, `agent`
(the ID of the agent), `agent_name` (its readable name), `session_id` and `text` (one line, may be empty). They can come at any time;
their `generation` is that of the turn at that moment, or null.

| Type | Also in `data` | Meaning |
|---|---|---|
| `job.started` | `model` | It works; `text` is the task |
| `job.step` | `tool`, `step` | It begins a step with a tool; `text` says with what |
| `job.approval` | `approval_id`, `tool`, `category`, `capabilities`, `parameters`, `timeout_seconds` | It waits for the user: `approvals.approve` or `approvals.reject` |
| `job.approval_done` | `approval_id`, `approved` | It goes on; after a refusal `text` is the reason |
| `job.done` | | `text` is the beginning of the result |
| `job.failed` | `reason`, `retryable` | `nothing_made`: it began to make an automation or an agent and made none. `tool_not_used`: the work needs a tool and the agent used none |
| `job.stopped` | | It was stopped by `work.cancel` or by the voice |
| `job.report` | `status` | The call begins to tell this job: `completed`, `failed` or `input_required` |

**How a result is told.** When the call listens and it was quiet for `voice.report_after_ms`, a turn starts
without microphone input: `job.report`, then `answer.delta` for each sentence, `answer.final` and `voice.listen`, all
with one new generation, and no `transcript.final`. Sound may come before `answer.final`. One turn tells one job,
and the next one waits for its own quiet moment. It is interrupted like every turn. When the user speaks before its
first sound, it steps back (`voice.stop` with the reason `speech`) and comes again later; from the first sound on it
counts as told. A stopped job is not told.

**Agents and their names.** The voice names each agent by its role, in the language of the user ("Researcher"). A
name is unique in its chat. The voice has one agent for each kind of work, which is what `start_job` names in `with`: more work of a
kind goes to the agent that does it already, whatever name the model gives. That agent goes on in its own session and remembers its
earlier work. While it is busy, the new job waits for it (`queued` in [`work.list`](../../agents-tools/work/work.list.md)) and takes no slot of its own. Another kind of work gets a new agent.
`voice.agents_per_kind` allows more agents of a kind, which then work at the same time. With `work.start` a busy agent's name gives
a second one with the next number ("Researcher 2"). In a chat with several members
a name never leads to the agent of another member: there too the next number is used.

**In the chat.** `sessions.messages` shows a started job as a row `job-start:<task_id>` with `sender: "job"`, the task as
`text` and `job: {task_id, title, agent, agent_name, session_id, status}` (`working`, or how it ended), until its result has a row.
The result has `sender: "job"`, the whole result as `text` and the same `job`; what the voice said about it is the message after it.
Without an open call the result alone is written, when no turn is at work in the chat. Steps and working text of a job are only in the
job's own session. The log of the chat also has the events `job.started` and `job.ended`.

**What the model of the chat reads of a job.** The start row: nothing. The result: one line that says that it is the report of
an agent and no words of the user, then the first 2400 characters of the result, how long it is and its `task_id`, the same in
every later turn. The rest it reads with `list_jobs`, its `task_id` and `part` (6000 characters each), or it asks the same agent
with `start_job`. The list of all jobs has the last 12 with 400 characters each.
A turn that tells a result has no functions, so nothing that stands in a result can start or stop a job there.

**While it works**, `sessions.messages` of the job's session ends with
`{"id": "live:<task_id>", "sender": "assistant", "text", "running": true, "steps": [{"tool", "text", "status"}]}`:
the text and the steps so far.

**Questions of the voice.** The model of a call has three functions, `start_job`, `list_jobs` and `stop_job`, and no
other tool. The tools belong to the jobs. The voice knows the names of the installed tools and offers only what a job can do
with them. `start_job` names in `with` what the work is done with; the choice `nothing here` starts nothing. In `wish` it says whether the wish is clear: `unclear` starts nothing, and the voice asks one short question. In `agent` it names a colleague by the ID it reads before the user's words, or `new`. An API key without the group `agents` can call; its voice starts no jobs.

## Settings

Section `voice` of [`config.set`](../../system/config/config.set.md). A change is used from the next call, turn or job.

| Field | Default | Meaning |
|---|---|---|
| `max_calls` | 32 | Open calls in the Engine |
| `max_calls_per_user` | 4 | Open calls of one user. While API authentication is off, every device is the same user and only `max_calls` applies |
| `lease_seconds` | 120 | How long a call stays open without a request from its client (40 to 3600) |
| `turn_seconds` | 180 | How long recognition, answer and speech of one turn may take together (5 to 3600). Playing is not counted; speech that is ready by then is played |
| `think_mode` | `off` | Whether the chat model may think before a spoken answer: `off`, `on` or `auto`, as for chats. The caller hears nothing while it thinks. If the model then writes an answer without marking its thinking, that answer is spoken only when it is complete, because it may be thinking |
| `reasoning_effort` | `auto` | How much it may think then: `auto`, `low`, `medium`, `high`, `max` or a number of tokens. With `off` it is zero |
| `max_spoken_characters` | 4096 | How much of an answer is spoken, up to the end of a sentence |
| `max_jobs_per_user` | 4 | Running jobs of one user (1 to 8). With an installed model `serving.slots` - 1 jobs run at once in the Engine |
| `agents_per_kind` | 1 | Agents of a chat for one kind of work that a call may have (1 to 8). When there are as many, more work of the kind waits for one of them |
| `tool_reminders` | 1 | How often the agent of a job that needs a tool is asked again when it answered without one (0 to 3). After that a new agent's job fails with `tool_not_used`; the result of an agent that has worked before says that no tool was used |
| `job_seconds` | 3600 | The most time one job may take (60 to 43200). Waiting for an earlier job of the agent is not counted |
| `correct_effort` | 256 | How much an installed model may think in a job when it corrects an automation or an agent it wrote: as `reasoning_effort`, 0 is not at all |
| `report_after_ms` | 1500 | How long it is quiet before the call tells a result (200 to 60000) |
| `greet_after_ms` | 1500 | How long it is quiet at the start before the voice speaks first (200 to 30000, 0 = never) |
| `update_after_ms` | 20000 | How long it is quiet before the voice tells what the running jobs do (5000 to 600000, 0 = never) |
| `check_promises` | true | After an answer that started no job and does not end with a question, the model is asked once more whether work has to be given out, when the sound of the answer is made. A started job shows as `job.started`. When the answer promised what no job can do, the voice says so at the next quiet moment (`voice.say`, kind `update`); nothing else is seen of it. The user's words, `voice.interrupt` with the reason `manual` and the end of the call cancel it; after a noise or an echo it goes on. Not with an installed model and `serving.slots` 1, where no job can start: the voice is told to say why, and `no_jobs` in the reply of `voice.start` has the reason. With a provider this is one more request with the whole talk for each such turn |
| `languages` | none | Languages the users speak in calls, such as `["hi","en"]`, 8 at most, for a client that sends no `settings.languages`. Each recording is heard in one of them or in the language of the call; see [`voice.start`](voice.start.md#language) |
| `live_transcript` | true | The words appear while the user talks (`transcript.partial`), and what was read at the user's last pause becomes the transcript, so the answer begins earlier |
| `live_transcript_every_ms` | 200 | Between the beginnings of two of these transcriptions at least (50 to 60000). A slow machine takes longer |
| `live_transcript_load` | 75 | Percent of the time the recognition model may work while the user talks (1 to 100). A lower value is slower text and less heat |
| `remembered_jobs_per_user`, `remembered_jobs` | 128, 1024 | `work.start` requests that are recognised when repeated |
| `remember_jobs_seconds` | 3600 | How long they are remembered |

An organisation chooses `think_mode` and `reasoning_effort` for its own calls with `settings.voice` of
[`orgs.update`](../../system/orgs/orgs.update.md#thinking-in-voice-calls). Its choice wins; the next answer uses it.

## Instructions of the voice

`prompts.set` replaces them: `voice.style` (how to talk; `settings.spoken_instruction` of `voice.start` replaces it
for one call), `voice.jobs` (what goes to a job), `voice.jobs_first` (the last words of the instructions: the calls come first, one for each piece of work), `voice.jobs_off` (in place of both with an installed model and `serving.slots` 1, while the chat has no job and no agent with a provider's model: no job can start, and why) with `voice.jobs_off_last` as the last words, `voice.report` (how to tell a result), `voice.worker` (the worker
of a job), `voice.worker_tool` (which tool its task needs) and `voice.worker_again` (when it answered without that tool), and `voice.job_done`, `voice.job_failed`, `voice.job_asks` (the first line of a result in the chat), `voice.greet`, `voice.update` and `voice.not_started` (what the voice says by itself), `voice.check` (whether work has to be given out),
`voice.jobs_now` (how far the jobs are and who does them, with the ID of each agent, before the words of the user; it is not in the chat log),
and `chat.unasked` (the note before such a message).
