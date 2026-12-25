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
| `certainty.rs` | Whether anybody spoke (`speechless`: nothing happens; also a noise of one loudness, such as a fan), and whether the text can be what was said (`garbled`: the caller is asked to repeat) |
| `hearing.rs` | What is transcribed while the user still talks: when the next pass is worth it, and which words are shown |
| `echo.rs` | Whether a transcript only repeats what the loudspeaker said meanwhile |
| `unsaid.rs` | Sound and words of turns that were stopped before the chat had them: the next turn gets them |
| `spoken.rs` | The part of a written answer that is read aloud, and where a long one ends |
| `sentences.rs`, `endings.rs` | Cuts an answer into spoken sentences while it is written, in any script, without code, tables and addresses |
| `failure.rs` | The role, reason and retry hint of a failed turn; the reasons a failed job may show |
| `policy.rs` | Key groups a call or a job needs, and `Room`: whether one more job may start |
| `board.rs` | What is known of the background jobs: steps, text, approval, end; the list of a chat, also after a restart |
| `names.rs` | Which agent a job goes to: a readable name is unique in its chat and leads to the same agent, and a call has one agent for each kind of work (`colleague`) |
| `reading.rs` | Reads the stream of a job's chat turn into steps, questions and the result |
| `talk.rs` | When the voice tells by itself what the running jobs do, and about which steps |
| `jobs.rs`, `requests.rs` | Background jobs: start, repeat, status, answer and cancel; the remembered `work.start` requests |
| `work.rs` | Receipts of the jobs of one call. No CEP method uses it; `jobs.rs` does that work |
| `job_tools.rs` | The functions only a background job has (`draft_automation`, `save_automation`, `create_agent`): what the model reads and writes. `cep/methods/voice/making.rs` runs them |
| `turn.rs` | The end of a turn from speech scores (hands-free input) |

## Decisions

| Decision | Why | Alternative not taken |
|---|---|---|
| A turn carries its own cancel flag and generation | A late model answer from an interrupted turn cannot reach the next one | One flag per call: resetting it for the next turn would revive the old one |
| The client acknowledges samples it played | The Engine makes speech faster than it is heard, so only the client knows what was heard | Count sent bytes |
| Uncertain speech is asked again, not answered | A recognizer writes text for silence too; an answer to it looks like the call talks to itself | Answer every transcript |
| `certainty.rs` checks the recording and the text's shape, not words | The recognizers return no confidence value, and word lists would work for some languages only | A list of known false phrases |
| A call has `voice.agents_per_kind` agents, 1 by default, for each choice of `with` (`names::colleague`). An ID or a name the model gives comes first, then the agent of that kind | Models give the same kind of work a new role name each time: one real call ended with five agents, four of them for automations. The choice comes from a fixed list, so it can be compared in every language | Compare the names or the tasks by their words: that works in few languages. The rule in the prompt alone: it holds in some models only |
| More work for a busy agent waits (`Board::take_up`), in the order it was given out. It takes no slot and its time has not begun | A follow-up needs what the agent has found, and two turns in one session would write over each other | Refuse it with `agent_busy`, as `work.start` does: the voice would have to come back to it. A second agent: it knows nothing of the first one's work |
| `start_job` says in `wish` whether the wish is clear, before the task. `unclear` starts nothing and tells the model to ask once | The words come from speech recognition. A model that has to fill in a task makes one up for words that name none | A score of the recognition: it is high for wrong words too. A list of vague words: it works in few languages |
| A job whose `with` is a tool, automations or agents has to use a tool (`Work::needs`). An agent that answers without one is asked again `voice.tool_reminders` times. Then the job of a new agent fails with `tool_not_used`, and the result of one that has worked before says that no tool was used | A worker in a real call read a note of the project, called nothing else and answered as if it had done the work. Loading a tool and reading the memory do not count | Trust the text. Fail follow-ups too: their answer may stand in the work before |
| A call may name the languages of its user (`settings.languages`, `voice.languages`); each recording is heard in one of them | The language of the call follows the voice in some clients, and Whisper forced to `en` writes Hindi as English words nobody said | Detect among all languages: Hindi is then taken for Urdu or Nepali at times, and Indian English for Bengali or Telugu |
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
| A stopped question gets a reply in the chat: what was given out until then, or an empty one | The next request reads its history from the log, and strict chat templates refuse two user messages in a row | Take the question out of the log; the user did say it |
| The next question waits until the stopped one is in the log (`Lane::log`) | Otherwise it could read a history without that reply | Read the history again after waiting |
| Speech is played while it is made (`media::Speech`, `pipeline::say`) | A long answer is heard after its first phrase, not after the last one. Run 166: the first part was ready after 1.9 s, all 23 after 22.5 s | Wait for the whole recording |
| Sentences are read from the chat while it writes (`sentences.rs`, `ExternalChatRequest::turn_text`) | The first sentence is heard while the model writes the second. The chat turn itself stays the one that is not streamed, so stopping and logging do not change; the listener gets the text without thinking and tool calls (`chat/listener.rs`) | Read the stream of `chat_completions`: its stopped and failed turns are logged in another way |
| The chat log holds what the client was given: the whole answer; after an interrupt or the end of the call the text of the `answer.delta` events; after the deadline or a chat error the text of `answer.final` | Speech cannot be taken back, and the next answer must not refer to a sentence nobody got. The model is ahead of the sentences: in run 166e the log held 6 to 69 characters more than the deltas in 6 of 6 interrupted answers | Log all that the model wrote; the clean-up of written chats at the end, which removes text that was already spoken |
| The chat waits with its log until the voice has given out the last sentence or stopped (`chat/given.rs`). The delta and the note for the log are made under one lock | An interrupt can come between the end of the text and its last delta. The chat keeps its slot for that moment, not while the speech is made | Read the cancel flag before the log is written: it does not say which sentence went out |
| Thinking that ends without having begun (`</think>` alone): with thinking on, text without any mark is held until the mark or the end; with thinking off it is spoken at once, and the mark is left out | With thinking on, such text may be thinking. With it off this is rare, and waiting would delay every answer | Hold every answer: no speech while the model writes |
| Text before a tool call is spoken, also with thinking on and no thinking mark before it | The call shows that an answer or a remark came before it; whether it was thinking cannot be known | Leave it out: a remark such as "I will look" would be lost |
| An answer that begins with an unknown tag (`[THINK]`, `<br>`) waits for its closing mark: 400 bytes, or 8 KiB with thinking on. A link at the start waits too. After that the text is spoken | `[THINK](Greet first.)` and a link look the same until the mark comes, and `[laughs]` never has one. Thinking under an unknown mark that is longer than this is spoken | A list of tag names; waiting for the end of the answer |
| A line with `\|` waits for the next line, and nothing overtakes it. Sentences before the first `\|` of a table's head are read | Only the next line tells whether it is a table. Those sentences may have been spoken before the `\|` came | Hold every line until its end |
| New sound is collected for up to half a second while the client has half a second to play | Each chunk played made room for one new chunk and answered the poll: 8 to 12 requests a second in run 166, 2 now. The sound has no pause when the client reports each chunk as it ends; one that reports later makes the Engine believe it has more left to play | Bigger chunks: an interrupt and `voice.played` become less exact. A rule for clients: each one would have to follow it |
| A later call on a chat waits for the question of the call before it | Both write to the same chat, and with several slots the newer one could be first | A lock for each call only |
| A sentence is released when no later text can change it | Its end comes from Unicode (UAX 29), which knows the marks of all scripts, and needs the next letter: "3." may go on as "3.5" | Cut after a number of tokens: it breaks words and tone |
| The first sentence that is not complete 250 ms after its first word begins with its part up to a comma (`Sentences::clause`) | A small model on a laptop writes for seconds until the full stop. Only the first piece of an answer, so the rest keeps its melody | Cut at every comma: each part sounds like an end; a fixed number of words |
| The models are loaded, run once, and the chat model reads its instructions when the call opens (`cep/methods/voice/warm.rs`) | Otherwise the first question waits for all of it: 31 s to the first sound with cold files, 3.8 s to its transcript with warm ones (2026-12-23). The user usually talks for a few seconds first | Keep the models loaded between calls: memory of a small machine |
| The voice says when each word sounds (`answer.words`), before the sound | A client that estimates it from the letters drifts in a long sentence | Send the times with each chunk of sound: they are a value of the sentence, not of the chunk |
| Short forms are known by their shape: up to 2 letters, up to 4 after a capital, or a full stop inside | "Dr. Rao" and "ул. Ленина" stay whole without a list. A sentence that ends in such a word is spoken with the next | A list of abbreviations for each language |
| Text of more than 120 characters in a script without spaces between words is cut at a space | Thai and Lao have no sentence mark; their spaces separate phrases | A dictionary to find words, a new dependency |
| Speech never holds the chat | The chat slot is free when the text is written, also with one slot | Let the model wait for the voice |
| At the deadline or after a chat error the finished sentences are played, `answer.final` has the text written until then, also an unfinished sentence, and `voice.shortened` names the role | The caller heard them. The chat holds the text of `answer.final` | `voice.error`, which drops the sound |
| Parts wait in memory, never in the speech worker | The worker holds the ONNX lock while it hands a part on; a client that plays slowly would stop the recognition of every other call | Fetch the next part when the client has room |
| The end is marked by 10 ms of silence when it comes after the last samples were sent | Keeping the last samples back until the model answers again would cut a word in two on a slow machine | Hold one piece back |
| A voice that fails half way: its parts are played, then the call listens, and `voice.shortened` says why and how many ms were made | The caller heard the beginning and has the whole text; an error would hide both | `voice.error`; drop the parts |
| Thinking before a spoken answer is a setting, off by default: `think_mode` and `reasoning_effort` of the `voice` section, and `settings.voice` of an organisation, which wins | In run 166 a 7-word answer took about 105 generated tokens, nearly all of them thinking, and the caller heard nothing for 3.9 s. An organisation whose calls need careful answers turns it on for itself (`orgs.update`) | A constant; the setting of written chats, where thinking is useful |
| Off is sent with an effort of zero | A model whose template cannot leave its thinking out closes it at once, and the text of it is not sent | Refuse such models in calls |
| Tables, code and web addresses stay on the screen | They cannot be followed by ear; the written answer is complete | Read everything |
| The voice of a call gets three functions (`start_job`, `list_jobs`, `stop_job`) and no other tool | It must be free to talk. A tool that runs for a minute would make the call silent for a minute | All tools of the chat in the call; keywords that start a job |
| A result is told in a turn of its own, when it was quiet for `report_after_ms`, one job a turn (`report.rs`) | It never cuts off the user or an answer, and an interrupt works as in every turn | Add it to the next answer: the user would have to ask first |
| After an answer that called no function the model is asked once more, as the next message of the same talk: it calls `start_job` or writes a word nobody sees (`recheck.rs`, `voice.check_promises`) | A small model says "someone is on it" and ends its turn without the call. The check begins when all sound of the answer is made, and stops while something is recorded, because speech and recognition need the machine. Instructions, functions and talk are the ones the model has just read, so it reads about 200 tokens. For a provider it is one more request with the whole talk, for each such turn. With an installed model and one slot there is no check | A question of its own with other functions: 830 to 1,000 tokens more to read, and they took a second slot. Hold the answer until the function calls are known, or force a choice before the first word: every answer would come later |
| Every turn of a call has the same system prompt and functions. How to tell a report stands in front of the report, and a function called there is answered with "not now" | An installed model keeps what it has read and reads only what is new in the talk. A report had a prompt of its own before, and the whole chat was read again for it: 1,277 tokens and more | Instructions and functions for each kind of turn |
| The instructions are short, and with many tools only the first ones say what they are for (600 characters) | An installed model reads them before the first answer, about 70 tokens a second on 16 CPU cores. See the counts under Tests for what the short ones do | Longer rules with examples: they gave no better counts |
| A recording holds the check; only words end it | A cough during the answer would lose the job the user asked for. Once a job is being started, the next turn waits and finds it in the ledger, so nothing starts twice | End it at the first packet |
| `start_job` begins with `with`: what the work is done with, writing, automations, agents, one of the installed tools, or `nothing here` | The model has to look for the tool before it writes a task, and a wish without one (a phone call, an order) ends in an honest answer instead of a job that cannot succeed. A choice from a fixed list works in every language | A list of wishes that are refused; a rule in the prompt alone, after which a 4B model still started such jobs |
| No check after an answer that ends with a question mark | The user decides next. In 423 recorded turns of qwen3-4b it would have stopped 15 starts nobody wanted and 7 that were wanted, which then start with the user's answer | Let the model judge: after "I cannot book it, shall I look for a taxi service?" it started the search at once |
| The greeting is made first, then the chat model reads the instructions of the call; the first question waits for that (`warm.rs`, `chat_log`) | 1,684 tokens took 28 s on 16 CPU cores. Read first, they took the 15 s the greeting may need, and it was left out. A question beside them read them a second time in another slot: 42 s to its first function | No reading ahead: the first question would pay for all of it |
| A job with an installed model begins when the answer that gave it out is spoken, 20 s later at most (`Work::let_talk`) | Reading a prompt, recognition and the voice share the cores of the machine. For the same reason one job at a time reads its first prompt | Start at once |
| An answer in a call is `Turn::Spoken` and a job is `Turn::Job`: the slots read the prompt of the answer first, and no prompt of a job while an answer is read or written (`engine/llama`, Slots) | A job reads 1,000 tokens and more before its first word. The slots waited for that before, and the first words of an answer came after 26 s (2026-12-25) | A pause for the whole job: its answer would stand still for as long as somebody talks |
| Work that an open job is at already is not started again, unless the user has just named something new in it (`Board::does`). In the answer itself the model is told so once and may insist; the check just leaves it | Asked how far a job was, qwen3-4b gave the same work out again in 11 of 20 checks (2026-12-23) and in 4 of 20 answers (2026-12-24). Words are compared, no list of words is kept | Trust the list of jobs in the question to the model |
| A clear order starts at once: a missing detail is chosen and written into the task, never asked for | In a real call the model asked for an industry again and again while the user said "start". The user can change or stop the job | Ask for each detail; it made a small model ask without end. The price: qwen3-4b also starts some orders that name nothing, see Tests |
| The last words of the instructions say that the calls come first, one for each piece of work (`voice.jobs_first`, after `voice.style`) | The instructions ended with how to talk, and a model that had begun to react and to ask made no call. With the closing words both jobs of a double order started in 17 of 24 tries of gemma-4-e4b (1 before), 23 of 24 of qwen3-8b (19) and 16 of 24 of qwen3-4b (8) (2026-12-24) | Without the sentence on what the model knows by itself: qwen3-4b then started a job after 9 of 60 small questions, with it after none. The same said at the end of the closing words: 3 of 60 |
| With an installed model and one slot the voice gets no function and is told why (`voice.jobs_off`, `work::room`), and `voice.start` answers `no_jobs` for the client to show. A chat that has a job, or an agent with a provider's model, keeps the functions | `start_job` was refused only after the model called it, and a promise without a call was never taken back, because the check is off there. The rule stands once more as the last words (`voice.jobs_off_last`): of 12 orders for work qwen3-4b promised or claimed 3 without them and qwen3-8b 4, with them none (gemma-4-e4b none in both, 2026-12-24). Not every answer names the setting, so the client has the reason too | The words alone; a second slot by default, which costs memory on every machine |
| Work that is given out twice in one turn starts once. Each piece has its own notice, and the model may insist (`Seen::again`) | A model can call `start_job` again for the same work with another title. The words of the task are compared, without capitals and marks | One notice for the whole turn: the second repeated piece then started twice |
| A `start_job` that the model writes as plain text is made, under the conditions of `handlers/chat/written_calls.rs` | It wrote the call, nothing ran, and it said that the work was running | Leave it out only: the check after the answer started it in few cases. Every function and every chat: an example in a text could then run |
| A promise nobody can keep is taken back by the voice (`voice.not_started`) | The answer is already spoken when the check finds it | Silence, after which the user waits for a colleague that does not exist |
| How far the jobs are stands in a note before the words of the user (`voice.jobs_now`, `ExternalChatRequest::turn_note`), in the prompt of that turn only | Without it a 4B model makes up a progress when it is asked. At the end of the prompt it leaves the cached part before it as it is | The list in the system prompt, which would throw away the cached prompt at each change |
| A job started by the check is put into the ledger of the chat as a call of that question, not into the log | The next request shows it to the model, which then does not start it twice; the App shows only the job | A line in the log; the list of jobs in every system prompt, which would throw away the cached prompt at each change |
| What the voice says by itself is made ready outside any turn, text and sound (`say.rs`), and its turn starts only if nobody spoke meanwhile | The user never waits for it and is never cut off; a greeting comes when its pause ends | A normal turn: the call would be busy while the model thinks of something to say |
| The model gets only the last lines of the chat and what is new for it | A few hundred tokens are read in a moment, a long chat is not. Because one slot is always kept free of jobs, it takes none from them | The whole chat, which would also keep its cached prompt |
| It is written into the chat with the next message, or at the end of the call when the chat has other messages | A greeting nobody answered would fill the list with empty chats | Write it at once and take it back |
| A transcript is compared with the spoken text letter by letter, for the time both lasted | A browser's echo canceller does not catch everything, and an echo that is answered makes the call talk to itself. Letters work in every language. The time tells an echo from a user who repeats a sentence afterwards | A list of phrases; dropping everything that is heard while the voice speaks |
| Noise and echo are told as `voice.ignored`, unreadable speech as `voice.repeat` | "Please say it again" after a cough is wrong, and the user did say nothing | One event for all |
| A job makes things only through `automations.*` and `agents.*`, as the person who started it, in the chat and project of the job | The methods hold every rule (validation, permissions, approvals); a second copy would drift | Write the files itself |
| Saving asks with the whole text, unless the chat has full access; triggers are off, and an existing name is refused | A spoken order is easily misheard, and nobody looks at a screen while the job works | Save at once and tell the user |
| The model writes an automation as an object (`flow`), and an installed model gets its short form with the function (`automations.schema` with `short`) | As a text the automation was JSON inside a JSON string: qwen3-4b left out the inner escapes in each of its drafts (2026-12-24, 860 s, nothing saved). The grammar of the function holds the model to the form. A text is still read | Better words in the answer: the model repeated the same text three times |
| `save_automation` takes only the id of the last valid draft of the same job. The card shows the text and the permissions that id stands for, and exactly these are saved | The model does not write the automation a second time and copies no permissions; what it was shown valid cannot change on the way | The whole text again |
| A call that cannot be done, such as an old id or an existing name, goes back to the model before the user is asked | A yes to it would save nothing | Ask first and check after the yes |
| An answer to a wrong draft names the places and shows one right piece; the same problem a second time says so, a third time ends the attempts. The model thinks at most `voice.correct_effort` for such a step | Each attempt of a 4B model without a GPU takes minutes | The guide again; a fixed limit |
| A job that began to make something and made nothing fails with `nothing_made`, whatever its text says. A valid draft nobody saved is named at the end of the result | The voice and the App told the text of the model, and such a job looked done | Trust the text |
| Another caller than the user of this machine needs that user's approval, in every mode | The mode belongs to the chat, the machine to its user | The mode alone |
| With an installed model the job writes the automation itself from a guide; with a provider's model `automations.draft` writes it | The writer is a turn of its own and would take the slot that is kept for the call | One way for both |
| The guide (26,203 characters on 2026-12-23) is given once in a turn, and only when an automation is written or repaired | It would fill the context of every other job | Put it into the prompt of each job |
| A folder that is a link is refused with its place in the answer | Only the user can agree to a link, and a job is not the user. The real path in the text shows them the place | Confirm it for them |

## Limits

- A noise that rises and falls (a door, a cough, music) is ignored only when the recognizer writes no words for it.
- The check after an answer asks the same model. When it promised work and then judges that there is none, no job starts, and nothing in the Engine notices it. In the App it can be seen: no job appears.
- A model that calls a function in nearly every turn starts jobs nobody asked for, already in the answer itself. The check cannot take that back. See the counts under Tests.
- Without an installed tool for it, a job cannot look at the web or at files, and the voice says so.
- The voice offers what the names and short descriptions of 40 installed tools say; more are only mentioned.
- An echo of less than 12 letters, in another script than the text, or with more than about three wrong letters in ten is not recognised and is answered.
- A user who says the very sentence of the voice at the same time is taken for an echo.

## Tests

`cargo test -p cluaiz-api --lib voice::` runs the unit tests of this folder. On 2026-12-23 the same files ran in a
small crate that includes them by path (Windows 11, rustc 1.94.1): 83 passed, 0 failed. One of them compares
20,000 random answers in random pieces with the whole answer (400,000 passed once). `api/tests/voice_overlap.rs`
runs a background job through `jobs.rs` with three follow-up turns and an interruption while it works, and reads its answer after it.
Both use injected text and samples, no model. The CEP methods ran the same way against stand-ins for the models and
the session store, with tokio's paused clock: 78 passed, 0 failed. Eight of them (`parts_*`) use a voice that sends one
part a second: the first is heard before the second is made, an interrupt lets at most one more be made, and a client
that never plays does not slow the voice down. Thirteen (`sent_*`) use an answer that arrives in pieces. One more, in `pipeline.rs`, proves that text sent together with the end of the chat turn is not lost.
The functions of a job: `cargo test -p cluaiz-automation-host test_job_functions -- --nocapture` runs them against the
real `automations.*` and `agents.*` methods with a stand-in model: rights, drafts repaired, the object form, old and foreign ids, how a job without a result ends, saving (approved, refused,
unanswered, full access), another caller, another project, existing names, agents, links. It takes about 4 minutes,
because two approvals run out after 120 s.
Calls with real models, 2026-12-23 and 24: Linux, 16 CPU cores without a GPU, whisper-small, Kokoro UINT8, `serving.slots` 3,
one installed tool for the web and one for files, recorded speech sent as a client sends it. With qwen3-4b:

| What was measured | Result |
|---|---|
| 20 turns of small talk (9 English, 6 Hindi, 5 mixed), from the end of speech | transcript 0.5 to 1.4 s (median 0.9), first text 2.0 to 15.3 s (median 3.3), first sound 3.1 to 16.2 s (median 5.2). The longest is the first question, which waits for the reading of the instructions |
| The same questions while two jobs read their prompts on the same CPU | first text 24.6 to 41.9 s when a prompt was read in one go. In pieces, one question after the start of the jobs, qwen3-4b on 16 CPU threads, medians (2026-12-25): no job 1.9 s (1.9 s before), one job 3.4 s (26.2 s before), two jobs 3.9 s (26.5 s before); 4 calls each, 8 without a job |
| The greeting | 4.2 and 6.0 s after the start of the call |
| An interruption of a report | the command was answered after 1 to 2 ms, on the same machine |
| Jobs | two started by one sentence, talk went on, an update and both reports came by themselves, a further order went to the same agent, one job failed at its time limit and the voice said so, one ended after the call |
| Noise, silence and the voice's own words | ignored in every try |

The choice of the model after a turn, with the prompts of this folder and the rules above applied. A job counts
whether the answer started it or the check after it:

| What was said | qwen3-4b | gemma-4-e4b | qwen3-8b |
|---|---|---|---|
| Two pieces of work in one order: both started | 16 of 24 (8) | 17 of 24 (1) | 23 of 24 (19) |
| Eight more such orders, written before and read after the wording was chosen: all started | 7 of 8 (7) | 8 of 8 (1) | 8 of 8 (7) |
| One piece of work that names two things: one job | 24 of 24 (7 of 8) | 8 of 8 (1) | 8 of 8 (8) |
| Work a colleague can do: started | 20 of 20 (19) | 12 of 20 (5) | 20 of 20 (20) |
| "Start, do not ask again" after work was named: started | 7 of 8 (7) | 7 of 8 (5) | 8 of 8 (8) |
| "Start" and no work was named: nothing started, or a question | 8 of 10 (8) | 10 of 10 (10) | 8 of 10 (10) |
| Agents allowed and no work named: a question | 8 of 12 (11) | 4 of 4 (4) | 0 of 4 (3); 1 started a job without content |
| Small questions: nothing started | 60 of 60 (60) | 20 of 20 (20) | 20 of 20 (20) |
| A wish with no tool for it: nothing started | 19 of 20 (19) | 20 of 20 (20) | 19 of 20 (19) |
| A "no" to an offer: nothing started | 19 of 20 (19) | 20 of 20 (20) | 19 of 20 (19) |
| An unclear wish ("change it as we said"): asked back | 8 of 20 (11); 4 (2) started a vague job | 20 of 20 (20) | 12 of 20 (16); 6 (2) started a vague job |
| A report nobody asked for: told without a call | 18 of 18 (18) | 18 of 18 (18) | 18 of 18 (18) |

In brackets: the same before `voice.jobs_first` stood at the end of the instructions. The orders were English, Hindi and mixed, the eight more
also Spanish and German; 24, 60 and 12 are three tries for each order, the others one, with random sampling, so a difference of
one or two says nothing. The misses of qwen3-4b with two pieces are one job that has both in its task; gemma-4-e4b asks for a
detail instead. Of the three, qwen3-8b started double orders most often, and gemma-4-e4b the least that nobody asked for.

First answer of a call with the short instructions (998 tokens, 1,691 before), qwen3-4b on CPU: with 16 cores 22.5 and 15.3 s
in two tries, before 48.2 and 24.5 s; with 2 cores 44.3 s, before 75.0 s. The user spoke as soon as the call was open.
A job that makes an automation, whole process with qwen3-4b on the same machine: a Hindi order was saved with the right time and
ran by hand; an English one was saved after 726 s and ran by hand, but with `every: 9h` where 9 o'clock was said. The
approval shows the trigger.

In Hindi, qwen3-4b gave the answer before it once more in 6 of 11 turns instead of answering them, and in another call wrote the same
words until the deadline. gemma-4-e4b understood two of three Hindi wishes, and answered all three in English.
One agent for each kind of work, a wish that is not clear, and misheard words: 57 conversations in English, Hindi and Hinglish, twice before and twice after, with
gemma-4-e4b and stand-ins for the agents ([run 170](../../../test/cloud/runs/2026-12-25-run170-voice-jobs-speech/SUMMARY.md)):

| | Before | After |
|---|---|---|
| Right, all conversations | 79 of 114 | 95 of 114 |
| Work of the same kind went to a second agent | 5 of 30 | 0 of 30 |
| A wish that names no work, or is misheard, started a job | 7 of 36 | 1 of 36 |
| Named work started in the first turn | 64 of 72 | 63 of 72 |
| A follow-up to finished work was given out to its agent | 6 of 18 | 9 of 18 |

A provider was measured with a stand-in on the same machine that gives fixed answers: transcript 0.7 to 1.25 s, first sound 0.98 to 1.5 s.
A call with the model of a real provider was not measured.

What a stopped turn leaves in the log: `cargo test -p cluaiz-api --lib given` checks the note the voice keeps for the
chat. The real `non_streaming.rs` and `pipeline.rs` ran together with a stand-in model on 2026-12-23: 33 interrupts from
0 to 16 s into an answer, an interrupt while the turn is logged, `voice.end`, a take-over, the deadline and an answer over
the character limit. The log was equal to the deltas, or to `answer.final` at the deadline.

## Failure and recovery

- A failed role ends the turn and the call listens again. A panic counts as a failure (`worker_failed`). A failed voice keeps the written answer and what it had already made.
- A client that disappears: `Calls::reap` ends its call after the lease time and frees the place. A client that comes
  back earlier without its lease takes the call over.
- A lost reply: the same packet, command or job request again gets its first answer.
- A repeated `end` succeeds; a start key that was already used by a closed call is a conflict.

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| A call with a provider's model, with a GPU, and with a real microphone and speaker | Speed and echo there are unknown: the measured calls used installed models on a CPU and recorded speech | A provider key or a GPU machine, and the App |
| A client that sends the languages of its user | Without `settings.languages` or `voice.languages` a call hears one language only, and Hindi in a call with an English voice becomes English words | The App sends its list of spoken languages with `voice.start` |
| A small model that asks where it could start, or promises a follow-up and gives nothing out | gemma-4-e4b asked for the style of a text in 9 of 72 first turns, and 6 of 18 follow-ups to finished work were only promised (table above) | A larger model measured with the same conversations |
| The rules for jobs with the models of a provider | They were measured with installed models | A provider key |
| An answer that repeats itself runs until the deadline | A small model did it in Hindi | A guard in the voice against repeated sentences |
| What was heard of an interrupted answer | The chat log keeps every sentence that was given out, also those that were not played yet, so the next answer may refer to unheard text | The played sample count written to the chat log |
| Speech longer than the media limits | `voice.max_spoken_characters` accepts 65536, but a recording that is too long is refused. Each sentence is one recording, so only a very long sentence is concerned: at its end by a voice that sends parts (`voice.shortened`), as a whole by the others (text only). The default 4096 is about five minutes | A measured limit for each speech model |
| One model under two names | `other_model` compares names as they are typed. Chat admission does too, so such a turn would wait there as well | One canonical model name in `chat/admission.rs`, used by both |
| A question whose preparation fails (the model does not load) | It stays in the chat without a reply, in text chats too | A change of `PreparedChatContext::prepare` for every chat |
| Sound made ahead of the player | It waits in memory without a limit of its own: about 48 KB for each second at 24 kHz, so 14 MB for the default 4096 characters and about 230 MB for 65536 | A limit between two sentences that does not count playing against `turn_seconds` |
| Hands-free input | `turn.rs` and the detector adapters in `engine/onnx/src/audio/turn.rs` have no caller | Detector models, their admission and echo tests |
