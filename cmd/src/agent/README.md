<!-- name: cmd/src/agent
description: The terminal agent front end: six file and command tools and the loop that generates until the model answers without a call. -->

# Terminal agent (`cmd/src/agent/`)

![One agent turn: the message, tool search, schemas, the model, and for each tool call the approval, the run and the result going back to the model](../../../docs/assets/engine/agent-turn.png)

`cluaiz agent` loads the existing local `chat::Session`, presents its six built-in file/command
tools and repeats generation until the model answers without a tool call. The interactive UI and
plain output both call that same CLI controller. This folder is not a second executable.

## Flow and ownership

```mermaid
flowchart TD
    CLI["Existing cluaiz agent arguments"] --> Mode{"Interactive terminal?"}
    Mode -->|"auto / tui"| Screen["terminal.rs: one screen worker"]
    Mode -->|"plain / redirected"| Plain["Existing line input and printer"]
    Screen --> Actions["Submit / permission answer / interrupt / exit"]
    Plain --> Turn["Agent::turn"]
    Actions --> Turn
    Screen --> Paste["One clipboard / file ingress worker"]
    Paste --> Media["Existing source authorization and media decoders"]
    Media --> Typed["PreparedPart history with tool schemas"]
    Typed --> Turn
    Turn --> Session["Existing chat::Session and EngineHost"]
    Session --> Validate["Shared tool parser + stop/argument validation"]
    Validate --> Tools["Existing Tools::run"]
    Tools --> Roots["Existing CEP canonical path resolver"]
    Tools --> Policy["Existing ExecutionPolicy and SandboxTerminalRunner"]
    Tools --> Approval["Display approval adapter"]
    Approval --> Screen
    Approval --> Plain
    Tools --> Turn
    Session --> Display["display.rs: output adapter"]
    Tools --> Display
    Display --> Projection["terminal_state.rs: stable display entries"]
    Projection --> Screen
    Display --> Plain
```

Its turn loop runs on the agent core shared with the API chat (`agents/src/turn.rs`): this front end
brings the message history, the file and command tools, approvals and the terminal display.

## Files

| File | Responsibility |
| --- | --- |
| `mod.rs` | Existing arguments, model loading, prompt/history, command dispatch and CLI turn loop. |
| `cli_turn.rs` | The terminal agent's side of a turn (`cluaiz_agents::turn::Agent`): generation, tool calls, history records; split from `mod.rs` unchanged. |
| `slash_commands.rs` | The slash commands (`/help`, `/model`, `/compact` and the rest); split from `mod.rs` unchanged. |
| `tools.rs` | The six tools' list, dispatcher, canonical path integration, approvals and command exit results. |
| `tools/builtin.rs` | The bodies of the six built-in tools (read, list, search, write, edit, run), split from `tools.rs` to keep it under 1,000 lines; same `impl Tools`, unchanged code. |
| `display.rs` | Plain/screen output adapters, bounded event messages and permission response bridge. |
| `terminal.rs` | Same-tab screen worker, bounded queues, asynchronous filename lookup and input actions. |
| `attachments.rs` | Clipboard/file ingress and typed input; shared format registry, source resolver and decoders perform preparation. |
| `terminal_state.rs` | Updates actual model/tool entries without manufacturing answers or executing tools. |
| `commands.rs` | One command name/description list for help and slash suggestions. |
| `completion.rs` | Bounded passive filename suggestions inside the canonical workspace. No file-content reads. |
| `validation.rs` | Rejects incomplete/invalid calls before canonical history or execution. |
| `rules.rs` | `--allowed-tools` / `--disallowed-tools` and the agent settings files (`allow`, `deny`, `mode`): a rule is a tool name with an optional pattern, `run_command(git *)`, `edit_file(src/*)`. A denied call is refused before anything asks; an allowed one runs without asking. |
| `skills.rs` | The user's and the project's skills (Agent Skills format, a folder with `SKILL.md`), found by `cluaiz_agents::workspace` nearest first. Only each skill's name and description go into the prompt; the model reads the one it needs with `read_item`. |
| `automations.rs` | Saved automations of the current project with a `tool` trigger as tools of the agent (`automation.<name>`). Offered only while a server answers, since Automation runs there; a call runs `automations.run` as the owner, after the agent's own question when the automation asks for one, and waits for its outputs. |
| `instructions.rs` | The project's agent files in the agent: `~/.cluaiz/AGENTS.md`, then per folder `.agents/AGENTS.md` and the folder's `AGENTS.md` (or `CLAUDE.md` / `GEMINI.md`), with rules, workflows, skills and memory from `.agents/`. Finding them is `cluaiz_agents::workspace`; this file scans them for the agent and is what `/memory` shows. |
| `sessions.rs` | Saved agent conversations, for `--continue` / `--resume`: each one is a chat in the Engine's chat store (`memory/sessions/s_<date>_<time>_<4 random>/`, its id from the Engine's one generator `cluaiz_agents::memory::new_session_id`; `--resume <id>` takes that id): its messages as `app.message` events (only new and changed ones are written after a request), its header with `app.source: "cli"`, the working folder and model, its checkpoints in the chat folder's `checkpoints/`. Only text is kept; an attachment is saved as a short note. A request's tool steps are also logged in the session as `tool_call` / `tool_result` events written by the main agent with the model (the Chat Map reads them; secrets in the call are taken out), and each generation (tokens, time, local or cloud), tool step, file a step names and `git commit` / `git push` a command step made is one activity line (`cluaiz_agents::memory::activity`). |
| `checkpoints.rs` | What each request changed: the first content of every file a request writes or edits is kept (as bytes), so the request's end shows the changed files (`+3 −1`, `new`), `/undo` puts back the last request's files and `/rewind` goes back to before an earlier request. Saved next to the conversation (`<session>.checkpoints/<n>/`), so it survives closing the agent. Files changed by commands are not tracked. |
| `line_diff.rs` | The line diff shown for a file change: `- ` removed, `+ ` added, two unchanged lines around each change, the rest folded into one row. |

Presentation primitives belong to `terminal/`; model loading stays in `chat/` and the Engine.
No HTTP request is needed for the local CLI path. There is one EngineHost for this process.

## Input, permissions and failures

- `--ui auto` chooses rich mode for interactive sessions. One-shot/redirected tasks keep plain
  output; `--ui plain` selects it explicitly. `--ui tui` refuses redirected/dumb terminals.
- The screen worker is the sole UI writer. Generation publishes coalesced text and measured phase
  facts through a bounded queue. File discovery runs off the screen thread with one active lookup.
- Header: the ">_ CLUAIZ" wordmark (`cluaiz_terminal::mascot::WORDMARK`) above the title, folder and status; text
  only in tiny windows. The wordmark is drawn in its own colours (`cluaiz_terminal::mascot::color`). Empty-input `?` opens compact shortcut columns; Esc/Backspace close, typing closes
  and retains that character. Typed user/error events and
  separate answer/reasoning/tool events keep presentation roles independent of message text.
  Answers have no repeated assistant label. Running reasoning is expanded; its answer, tool, error
  or end-of-generation transition collapses the completed step. Ctrl+O expands retained completed
  reasoning when it was enabled during generation. This cannot recover `--hide-thinking` output.
- Completed tools collapse to their real result/error summary. Clicking that header reopens retained
  details; running tools remain open. The existing spinner supplies frames to the screen writer.
- Cog/model/workspace/starting settings form one scrollable intro, not a fixed header. Actual
  Reasoning events animate that thinking entry. A typed tool-preparation event starts one tool row;
  ToolStart reuses it and ToolEnd replaces it with the retained result. Generic preparation/writing
  rows disappear at completion. Reasoning is flushed before content to retain conversation order.
  Live work never overwrites the starting metadata to display progress at the top of the screen.
- Alt+T or `/think on/off/auto` changes actual request settings for the next generation. Shift+Tab
  toggles Ask/Strict approvals; `/strict` clears previous grants and asks for workspace reads too.
  Approvals are the first wall; the OS sandbox (`agents/src/execution/os_sandbox.rs`, setting
  `os_sandbox`) is the second. `/permissions` and `/strict` print whether commands are OS-confined here.
- Alt+V (Ctrl+V when delivered), file drops and `/attach <path>` in rich mode add removable labels.
  Clipboard reads run in one bounded worker; ordinary text remains editor text. Raw recognized media
  Base64 becomes an attachment source. Files are canonicalized and authorized before content reads.
  The same SourceResolver/registered decoders produce typed PreparedPart history, dispatched through
  the existing EngineHost with tool schemas retained. Unsupported selected-model modalities fail.
  Pending paste blocks Enter; slash commands preserve pending files. No attachment is shell-executed.
- `@` inserts a reference. The model must call the existing read tool to access its contents.
  Canonical paths prevent a symlink from being mistaken for an inside-workspace target.
- Changes require approval unless the caller explicitly enabled a session grant. The prompt names
  the actual operation; instructions preserve case. `/ask` clears earlier tool grants.
- Incomplete calls are not executed. A call cut by the token limit is not run: the reply is the text
  before it (since 2026-11-25, run 73). A failed
  shell command stays a failed tool result with its real exit code. Cancellation cannot undo an
  already completed external action.
- A closed UI denies a pending approval. Screen setup/draw failures restore modes through the
  existing terminal guard. Console tracing is suppressed for rich mode; file logging remains.

## Validation and boundaries

```sh
cargo build --release -p cmd
cargo test --release -p cmd --bin cluaiz -- agent:: --test-threads=1
cargo test --release -p cluaiz-terminal
```

These commands do not establish all-platform behavior. Live model checks need an installed
tool-capable model and a test-owned workspace/home. Developer fixtures stay in test targets.
The screen uses the existing Markdown inline/table formatter without terminal writes or ANSI.
Native clipboard format availability varies by OS/host. Decoding a format does not prove that every
model can understand it; package capabilities and installed companions still apply.
Sessions, checkpoints (`/undo`, `/rewind`) and installed tools are built. Task views are not built
yet. A running command runs in a pseudo-terminal (`SandboxTerminalRunner::execute_interactive`,
called from `tools/builtin.rs:305`): its last lines show live and keys typed while it waits reach it
(`agents/src/execution/pty_runner.rs`, test `a_command_asks_and_the_keyboard_answers`).

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| Task views | listed above as not built | a design and the view |
| The keyboard regression test (`cmd/tests/agent_keyboard.rs`) has no recorded run | it starts the real agent and is ignored by default | one run with `CLUAIZ_KEYBOARD_HOME`, saved as a run folder |
