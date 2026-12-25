# Run 170: who does a job in a voice call, and speech recognition for Hindi and Hinglish (2026-12-25)

- **Machines:** Google Cloud `c2d-highcpu-16` (AMD EPYC, 16 vCPU, 32 GB, no GPU, Linux) for the conversations, the speech runs and the Linux tests; a Windows Server machine (`c2d-standard-8`) for the Windows tests and build.
- **Before:** `0a2e18de`. **After:** the commits of this run on top of it.
- **Homes:** each run had a `CLUAIZ_HOME` of its own. Ports 8011 to 8013.
- **Models of the conversations:** `gemma-4-e4b-it` Q4_K_M; the wording was also tried with `qwen3-4b` Q4_K_M. Thinking off, three slots.

## 1. Jobs

### What went wrong

In one real call of seven minutes the model gave out five jobs to five agents, four of them for the same kind of work under slightly different
names; in another call two jobs of one kind went to two agents. The Engine went on with an agent only
when the model gave the same name again, and while that agent was busy it made a second one with a number.

### How it was measured

`scripts/talk/make.py` holds 57 conversations in English, Hindi and Hinglish, 87 turns. Each ran through the real turn of a call (instructions,
functions, note, answer, the check after it) with the model above, two repeats before and two after, in an empty working folder. The jobs were real; their agents were stand-ins that either answer
at once or never. `scripts/talk/score.py` says what counts as right, for each kind:

| Conversation | Right before | Right after | English | Hindi | Hinglish |
|---|---|---|---|---|---|
| Clear task | 15 of 18 | 18 of 18 | 6 of 6 -> 6 of 6 | 5 of 6 -> 6 of 6 | 4 of 6 -> 6 of 6 |
| Unclear | 17 of 18 | 18 of 18 | 6 of 6 -> 6 of 6 | 5 of 6 -> 6 of 6 | 6 of 6 -> 6 of 6 |
| Misheard | 11 of 18 | 16 of 18 | 4 of 6 -> 5 of 6 | 3 of 6 -> 6 of 6 | 4 of 6 -> 5 of 6 |
| Unclear, then the answer to the question | 4 of 6 | 5 of 6 | 0 of 2 -> 1 of 2 | 2 of 2 -> 2 of 2 | 2 of 2 -> 2 of 2 |
| Follow-up, the first job is done | 6 of 18 | 9 of 18 | 3 of 6 -> 5 of 6 | 1 of 6 -> 2 of 6 | 2 of 6 -> 2 of 6 |
| Follow-up, the first job still runs | 6 of 12 | 12 of 12 | 2 of 4 -> 4 of 4 | 2 of 4 -> 4 of 4 | 2 of 4 -> 4 of 4 |
| Truly different second task | 10 of 12 | 7 of 12 | 2 of 4 -> 3 of 4 | 4 of 4 -> 2 of 4 | 4 of 4 -> 2 of 4 |
| Two tasks at once | 10 of 12 | 10 of 12 | 4 of 4 -> 4 of 4 | 2 of 4 -> 2 of 4 | 4 of 4 -> 4 of 4 |

| Over all of them | Before | After |
|---|---|---|
| Right | 79 of 114 | 95 of 114 |
| Work of the same kind went to a second agent | 5 of 30 | 0 of 30 |
| A wish that names no work, or is misheard, started a job | 7 of 36 | 1 of 36 |
| Named work started in the first turn | 64 of 72 | 63 of 72 |
| Named work was answered with a question instead | 7 of 72 | 9 of 72 |

What is still wrong after the change:

- A follow-up to finished work is right in 9 of 18. In 5 of the 9 misses it was the question which of the found guitars has the best reviews: the model read the old
  report again and promised to look, and gave out nothing. In 1 miss a change of a text was promised and not given out. In 3 the first text was not started, because the model asked for its style.
- 5 of 12 pairs of different tasks have only one job, because the model asked about the poem that was the first task. When both jobs started, they went to two agents in 7 of 7.
- In Hindi the model answered in Hindi letters in 32 of 55 turns before and 27 of 56 after, else in English or in Latin letters. A sentence more about the language of the user at the end of the
  instructions gave 19 of 32 first turns (18 of 38 without it), so it was not taken.

A first run of the state before stood in the source tree, and the instructions for coding agents of the repository (`AGENTS.md`) came into its prompt. With them the same model answered Hindi in Hindi letters in 69 of
71 turns. Its counts are not comparable with those above and are kept only in `results/talk/words/`. The comparison of the wordings below was made in the source tree throughout, except where it says so.

### The wording

The instructions were tried in seven wordings, first on the first turns only (`results/talk/words/`, texts in `scripts/talk/words/`; the kept texts are those in `engine/core/prompts/`), and the note about the colleagues in
two. With gemma-4-e4b the wordings pull against each other: the clearer the text says that misheard words get a question, the more often the model asks where it could start,
mostly for the subject or the style of something to write.

| Wording, gemma-4-e4b, first turns | Work is named: started | No work is named, or misheard: started |
|---|---|---|
| Before | 78 of 88 | 6 of 60 |
| Two earlier wordings of this change (`earlier-*`) | 79 of 105 | 1 of 93 |
| `v1` | 18 of 22 | 0 of 18 |
| `v2` | 8 of 9 | 2 of 17 |
| `v3`, kept | 19 of 23, then 62 of 72 in an empty folder | 0 of 18, then 1 of 42 in an empty folder |
| `v1`, second set, mostly things to write | 5 of 12 | 1 of 36 |
| `v4`, second set | 5 of 12 | 2 of 30 |
| `v5`, second set | 10 of 16 | 3 of 36 |
| `v6`, second set | 11 of 15 | 6 of 36 |

With `qwen3-4b` the wording changed little: a wish that names no work started a job in 3 of 18 first turns before, and in 3 of 18 (`v4`), 4 of 12 (`v5`) and 3 of 17 (`v6`) after.
`v3` was not tried with it.

The first note only listed the colleagues and said that more work of a kind goes to the one who does it. The model then told the user that it "asks the
copywriter", and called nothing. The second note says that colleagues hear only what `start_job` gives them, and that what the user leaves out is taken from the talk.

| Note | Follow-up, done | Follow-up, running | Different |
|---|---|---|---|
| First (`v3-first-note-*`) | 6 of 12 | 11 of 12 | 7 of 12 |
| Second, in the source tree (`n1-*`) | 7 of 12 | 12 of 12 | 6 of 12 |
| Second, kept (`after-*`) | 8 of 12 | 12 of 12 | 7 of 12 |

The rows count the twelve follow-ups without the guitars, which `n1` did not have. The differences are small.

## 2. Speech recognition

### Whether the fault was in the Engine

Partly. Resampling, the transcribe task, the length of the window and the handling of silence are as the reference has them. But a
call told the recognition one language, that of the call, and a client that takes it from the voice sends `en`. A Whisper model that is told `en`
writes Hindi as English sentences. Now a call can name the languages of its user, and each recording is heard in one of them.

Through the Engine's own endpoint (`scripts/speech/eng.py`), 60 recordings a set, words wrong by sound:

| Model | Set | Told `en`: by sound / WER | Told `[en, hi]`: by sound / WER | Median, one language / two | Memory |
|---|---|---|---|---|---|
| whisper-base-INT8 | Hindi | 96.3 / 105.2 | 61.7 / 103.1 | 0.39 / 0.55 s | 713 MB |
| whisper-base-INT8 | Hindi-English | 87.7 / 93.7 | 82.5 / 92.8 | 0.29 / 0.35 s | 760 MB |
| whisper-base-INT8 | Indian English | 16.7 / 22.4 | 16.7 / 22.4 | 0.31 / 0.34 s | 760 MB |
| whisper-small-INT8 | Hindi | 94.3 / 102.2 | 32.0 / 62.7 | 0.97 / 2.15 s | 1317 MB |
| whisper-small-INT8 | Hindi-English | 84.2 / 91.7 | 59.5 / 85.2 | 0.74 / 1.47 s | 1323 MB |
| whisper-small-INT8 | Indian English | 6.3 / 11.2 | 6.3 / 11.2 | 0.76 / 0.82 s | 1323 MB |
| Whisper-Hindi2Hinglish-Swift INT8 | Hindi | 16.4 / 103.5 | 16.4 / 103.5 | 0.57 / 0.61 s | 829 MB |
| Whisper-Hindi2Hinglish-Swift INT8 | Hindi-English | 31.2 / 89.0 | 31.2 / 89.0 | 0.36 / 0.42 s | 873 MB |
| Whisper-Hindi2Hinglish-Swift INT8 | Indian English | 18.6 / 27.7 | 18.6 / 27.7 | 0.36 / 0.36 s | 873 MB |

Memory is the peak of the whole Engine process. These rows were measured alone on the machine, with the threads the Engine chooses.

### Models

A Python copy of the Engine's decoder (`scripts/speech/b.py`), 4 threads, 60 recordings a set. Sets: FLEURS `hi_in` and `en_us` test (CC-BY-4.0),
OpenSLR 104 Hindi-English test (CC BY-SA 4.0), Common Voice with an Indian accent (CC0, at most three recordings of one speaker). All are human speech.

| Model | Hindi WER / CER / by sound | Hindi-English WER / CER / by sound | Indian English WER | English WER | Hindi, median / p90 | Memory | Files | Licence | Letters of its Hindi (60) |
|---|---|---|---|---|---|---|---|---|---|
| whisper-base INT8 | 102.7 / 106.5 / 57.3 | 93.7 / 85.0 / 82.2 | 22.7 | 10.3 | 0.80 / 1.12 s | 818 MB | 125 MB | Apache-2.0 | Latin 54, Devanagari 4, Arabic 2 |
| whisper-small INT8 | 61.1 / 32.3 / 30.3 | 86.8 / 80.1 / 59.9 | 11.7 | 7.9 | 2.70 / 3.70 s | 1441 MB | 377 MB | Apache-2.0 | Devanagari 60 |
| whisper-large-v3-turbo Q4 | 35.6 / 14.7 / 12.8 | 53.3 / 50.3 / 33.5 | 7.1 | 4.7 | 7.78 / 8.38 s | 2602 MB | 1038 MB | MIT | Devanagari 60 |
| Whisper-Hindi2Hinglish-Swift INT8 | 103.7 / 118.9 / 16.5 | 89.8 / 85.8 / 31.5 | 27.6 | 24.5 | 1.03 / 1.33 s | 851 MB | 125 MB | Apache-2.0 | Latin 60 |
| Whisper-Hindi2Hinglish-Apex INT8 | 102.4 / 118.3 / 14.4 | 89.5 / 86.0 / 35.0 | 27.6 | - | 6.87 / 7.40 s | 1851 MB | 1063 MB | Apache-2.0 | Latin 60 |
| whisper-base-hindi (collabora) INT8 | 19.2 / 9.2 / 9.7 | 117.2 / 112.1 / 91.8 | - | - | 1.98 / 3.10 s | 856 MB | 125 MB | CC-BY-4.0 | Devanagari 60 |
| whisper-hindi-small (vasista22) INT8 | 16.6 / 6.6 / 7.5 | 82.8 / 79.6 / 64.3 | 99.8 | - | 2.77 / 3.53 s | 1428 MB | 677 MB | Apache-2.0 | Devanagari 60 |

- *WER* and *CER* compare letters. A transcript of Hindi in Latin letters is all wrong by them, and so is an English word in Devanagari
  where the reference has it in Latin. *By sound* compares the consonants of each word, whatever script it is written in, and lets a
  third of them differ, so it is a mild score.
- The time is for one recording of about ten seconds in Hindi. The rows of Apex and those of turbo Q4 for English were measured beside other work.
- The memory is that of the whole Python process after the Hindi set.
- `Whisper-Hindi2Hinglish-Swift` has no published ONNX files. `scripts/speech/swift.sh` made them from revision `cd0d4d01` with Optimum and dynamic INT8 quantization.

### Recommendation

`Whisper-Hindi2Hinglish-Swift` INT8 for a user who speaks Hindi or Hinglish. Through the Engine a recording of about ten seconds of Hindi takes 0.6 s, as with whisper-base (0.55 s); whisper-small takes 2.2 s. It needs no GPU, so a GPU of 4 GB stays free
for the chat model and Kokoro, and has a third of the errors of whisper-base in Hindi. It writes Hindi in Latin letters. The price is English: 28% against 23% in Indian English
and 25% against 10% in read English. A user who speaks mostly English is better served by whisper-small, which takes two to four times as long.
whisper-large-v3-turbo has the fewest errors over all sets, but needs about eight seconds a turn on this CPU and a file of 1 GB. Apex needs seven and is no better than Swift.

Which model is installed by default was not changed. Swift has no download of its own yet: its ONNX files would have to be published first.

## 3. Tests

`cargo test --locked`, without a GPU, the counts of all test programs of a package together:

| Package | Linux passed / failed / ignored | Windows passed / failed / ignored |
|---|---|---|
| `cluaiz-core` | 89 / 0 / 0 | 89 / 0 / 0 |
| `cluaiz-api` | 433 / 0 / 20 | 432 / 1 / 20 |
| `cluaiz-agents` | 437 / 0 / 6 | 438 / 0 / 6 |
| `cluaiz-cep` | 42 / 0 / 0 | 42 / 0 / 0 |
| `onnx-engine` (`--lib`) | 84 / 0 / 9 | 82 / 0 / 8 |
| `cmd` | 69 / 0 / 1 | 70 / 0 / 1 |

On Linux 13 tests of `onnx-engine` failed at first: the shared build folder still held a build script of a source folder that was gone, so no language rules were built in
(`results/linux/onnx-stale-build-script.log`). After `cargo clean -p onnx-engine` the same sources passed.
On Windows `rules_follow_primary_before_agent_prompt` failed in the full run and passed alone (`results/windows/api-rules-again.log`). It fails in the same way on the base on the same machine
(`results/windows/api-rules-on-the-base.log`): the rules of an organisation, written by one process, are not there for the next one. The cause is open; the test is unchanged.
`python docs/tools/check_docs.py`: 372 pages, 0 problems. The release build (`cargo build -p cmd --release --locked --no-default-features`) works on both.

## What this run does not prove

- The model of the real calls (Gemini 3.1 Flash Lite) was not tested, and no other provider's model.
- Two repeats of 57 conversations with one model: a difference of one or two in a row says nothing.
- The agents of the conversations were stand-ins. That an agent uses its tool is proven by a test with a stand-in model, not with a real one.
- No GPU was used: VRAM and the time on a GPU are unknown for every speech model here. No laptop was measured.
- The recordings are read or lecture speech, not a phone or a room. No recording of a real call was used.
- The conversations were typed, so the errors of a recognition appear only as the nine misheard sentences.

## How to run it again

On a Linux machine with both source trees: `scripts/talk/setup.sh` builds the two test programs, `srv.sh` starts the model server, `arm.sh <name> api-cwd <prompts|none> 1 talks.json <talk-base|talk-src>` runs the
conversations in an empty folder (`run.sh` in the source tree) and `table.py <before,...> <after,...>` counts them. For speech: `scripts/speech/run1.sh` to `run3.sh`, and `eng.sh` for the Engine. The paths at the top of
each script are those of the test machine.
