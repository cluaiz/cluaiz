<!-- name: agents/src/workspace/artifacts
description: What the AI made for a user (pages, documents, pictures), kept as plain files of the project: the folders on disk, the rule for a new version, Trash, and what was measured. -->

# Artifacts (`agents/src/workspace/artifacts/`)

Something the AI made in a chat (a page, a drawing, a document, a picture) is kept as an item of its own:
one folder with the newest file, the earlier versions and a small record. A list of the items is a read of
these folders. The methods `artifacts.*` ([reference](../../../../docs/api/cep/filesystem/artifacts/artifacts.save.md),
[`api/src/cep/methods/artifacts.rs`](../../../../api/src/cep/methods/artifacts.rs)) are the only way in.

```text
<project folder in the workspace>/artifacts/Quarterly report/
  Quarterly report.md        the newest version
  artifact.json              id, title, type, versions with who made each (`made_by`), star, pin, Trash, the saves it knows
  versions/1.md              the earlier versions
<CLUAIZ_HOME>/workspace/artifacts/             the owner's items without a project
<CLUAIZ_HOME>/memory/users/<user>/artifacts/   another user's items without a project
```

## Files

| File | What it does |
|---|---|
| [`mod.rs`](mod.rs) | Which places a user may read or write, the scan of a place, list, search and pages |
| [`change.rs`](change.rs) | Save, update, delete, restore, separate, and emptying Trash; every change holds the lock of the project folders |
| [`folder.rs`](folder.rs) | One item on disk: the order of the writes, reading a version, recovery of a damaged record |
| [`names.rs`](names.rs) | Titles, extensions and folder names |

## How a save is decided

```mermaid
flowchart TD
    S["session, key, title, type, content"] --> K{"This key and content were saved before?"}
    K -- yes --> A["same; nothing changes, also in Trash"]
    K -- no --> O{"id of an item that is not in Trash?"}
    O -- yes --> V["new version of it"]
    O -- no --> T{"item of this chat with the same type, extension and title?"}
    T -- yes --> V
    T -- no --> N["new item"]
```

## Decisions

| Decision | Why | Alternative not taken |
|---|---|---|
| The folders are the list; there is no index | a folder removed, copied or renamed by hand needs no repair | an index file, which has to agree with the folders after every change by hand |
| An unchanged `artifact.json` is not opened again ([`known.rs`](known.rs)): folders, size, times and (Linux, macOS) inode are asked at every call | on Windows opening the files is most of the time of a list. A file changed by hand or by another process has another stamp; one written less than 3 s ago, one that is damaged and one over 64 KB is read every time | watch the folders, which misses changes on network drives; a fixed time without a look, which shows old titles |
| Items are in the project's folder in the Cluaiz workspace, also for a project linked to a code folder | a linked folder is the user's repository; the Engine puts nothing in it | a folder inside the repository, which shows up in its version control |
| The title the chat uses is kept apart from the title the user gave (`chat_title`) | after a rename the next version still finds its item | match by the shown title, which makes a second item after every rename |
| A wrong guess can be corrected with `separate` | two things in one chat can have the same title | ask the user at every save |
| Trash is a time in the record; the folder stays | one atomic write, so no half moved folder | a `.trash` folder |
| New content for an item in Trash is a new item; a repeated save answers `same` and leaves the item in Trash | clients save by themselves: an item must not come back without the user, and new work must not be lost | an error, which loses the work when nobody reads it |
| The chat's project comes from its header; if the caller may not read that project, the item is the caller's own | a client cannot put an item in a project by naming it | a `project_id` parameter |
| Access is the project's (`sources::role`): viewers read, members write; an item without a project is only for its maker | the item outlives its chat, so the chat cannot decide | the rights of the chat |
| An unknown id, another user's item and an item of a closed project give the same error | an answer must not tell that an item exists | `forbidden` |
| A title never decides a path: [`names.rs`](names.rs) makes one plain folder name that Windows, Linux and macOS accept, with `-2` for a second one | a title comes from a model or from a page | refuse unusual titles, which loses the save |
| The content is stored and returned, never opened or run | it is untrusted | make a preview in the Engine |
| Saves by automations into the owner's projects are not made | an automation calls as its own user (`u_automation_<name>`) and has no rights there | an exception to the access rules only for this |

## Writes

A new item is written in a folder `.part-<uuid>` and becomes visible with one rename. For a new version the
current file is copied to `versions/` first, then replaced, then the record names the new version. While the
record does not, the copy exists and is what a reader gets. Each file is written beside its target, synced and
renamed.

## Failures and recovery

| Failure | What happens |
|---|---|
| The Engine stops in the middle of a save | The old version is read; a `.part-` folder older than a day is removed |
| Disk full, or no right to write | The save is an error (`filesystem_error`, `os_permission_denied`); the item is as before |
| Windows: another program holds the newest file open and lets nobody replace it | The save is an error (`os_permission_denied`) and the old version stays; the same save works once the file is closed. A removal for good is an error too, and the item stays in Trash |
| `artifact.json` is damaged or missing | Title, type and versions come from the files; star, pin and Trash are lost; the damaged file is kept as `artifact.json.damaged` at the next change |
| The folder was copied by hand | The copy gets an id of its own, the same at every read |
| The folder was renamed by hand | It keeps its id |
| The newest file was removed by hand | The item stays in the list; `get` answers `artifact_file_missing`, older versions can be read |
| Other files in an item's folder | They stay, also when the item is removed for good |

## Settings

`artifacts` in `config/settings.json` (`config.get` / `config.set`): `trash_days` 30 (0: until the user removes
it), `keep_versions` 20 (0: all; the newest is never removed), `max_file_mb` 25.

## Tested

On Linux (Ubuntu 24.04 VM, 16 vCPU, network disk) on 2026-12-25:

| Test | Result |
|---|---|
| `cargo test -p cluaiz-api --no-default-features --test cep_artifacts_contract` | 15 passed, 0 failed, 3 ignored (two need a mounted disk or measure, one is the process that is killed) |
| `cargo test -p cluaiz-agents --lib known` | 1 passed: changes by hand, of the same size, with an older date and by a move are seen, also of a damaged record |
| Processes killed while they save, in the same run | 20 of 20 left a whole version, none older than the last confirmed one |
| `CLUAIZ_SMALL_DISK=<mounted 4 MB tmpfs> … -- --ignored a_full_disk_is_an_error_and_keeps_the_old_version` | passed: `filesystem_error`, and the old version is read |

On Windows Server 2022 (8 vCPU, NTFS) on the same day the contract test gives 15 passed, 3 ignored, among them the
killed processes (20 of 20). One test there is only for Windows, one on Linux only for file rights:
`a_file_another_program_holds_open_is_an_error_and_loses_nothing`. The full disk was not repeated on Windows.

Speed, on the Linux machine, release build, items of 4.4 KB in 20 projects, through the router
(`CLUAIZ_ITEMS=2000 cargo test --release … -- --ignored --nocapture speed_of_a_large_list`):

| Call | 2,000 items | 5,000 items |
|---|---|---|
| List after a cold start, median (slowest) of 5 | 151.6 ms (154.6) | 380.7 ms (401.5) |
| List, median (slowest) of 20 | 12.0 ms (12.3) | 29.1 ms (30.9) |
| Search by title | 11.4 ms (11.7) | 27.8 ms (28.7) |
| Get one | 10.7 ms (11.1) | 25.6 ms (27.0) |
| Save a new one | 14.4 ms | 28.1 ms |

"After a cold start" has the file system mounted again before each call (`CLUAIZ_COLD` holds the command), so no
file is in the memory of the OS. The target was 200 ms for 2,000 items.

What an unchanged record saves (`known.rs`), median of 20 lists. The cold start was measured without it; it is the
first list after a start of the Engine, which reads every record.

| Machine | Items | Every record read | Only changed records read |
|---|---|---|---|
| Linux, as above | 2,000 / 5,000 | 26.2 / 61.9 ms | 12.0 / 29.1 ms |
| Windows Server 2022, 8 vCPU, NTFS, Defender on | 5,000 | 349.8 ms | 109.1 ms |

On that Windows machine 2,000 small files take 30 ms to ask for size and times and 76 ms to open and read.

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| macOS | the names and the renames are written for it, the tests ran on Linux and Windows only | a run there |
| Two Engines on one home | the lock is inside one process: two that save the same new item at once can make two items | a lock file, if such a setup is used |
| Over 5,000 items | every call asks for size and times of all records of the places it may read, and the first one after a start reads them | an index that is made again from the folders, when real homes get there |
| Automations | see Decisions | a rule for whom an automation acts |
| `system.backup` | it packs `memory/` and `config/`, so items in the workspace are not in it | a decision about the workspace in backups |
