<!-- name: agents/src/workspace/artifacts
description: What the AI made for a user (pages, documents, pictures), kept as plain files in one place: the folders on disk, whose an item is, the rule for a new version, deleting, and what was measured. -->

# Artifacts (`agents/src/workspace/artifacts/`)

Something the AI made in a chat (a page, a drawing, a document, a picture) is kept as an item of its own:
one folder with the newest file, the earlier versions and a small record. A list of the items is a read of
these folders. The methods `artifacts.*` ([reference](../../../../docs/api/cep/filesystem/artifacts/artifacts.save.md),
[`api/src/cep/methods/artifacts.rs`](../../../../api/src/cep/methods/artifacts.rs)) are the only way in.

```text
<CLUAIZ_HOME>/workspace/.artifact/
  a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10/   one item; the folder's name is its id
    Quarterly report.md        the newest version
    artifact.json              owner, organisation, project, title, type, versions with who made each (`made_by`)
                               and from which chat, stars and pins by user, the saves it knows
    versions/1.md              the earlier versions
  .removed/<chat>.json         which saves of a chat were in items that are deleted
```

What is made in an organisation is in `<CLUAIZ_HOME>/organisations/<org id>/.artifact/` in the same form. Items that
organisations made before 0.5.0 stay in the first folder and are found there. A list reads both places, and every item says
who made it (`owner`) and where it belongs (`org_id`), so a client shows those of the place somebody works in.

## Files

| File | What it does |
|---|---|
| [`mod.rs`](mod.rs) | Whose an item is and what a user sees of it (`Viewer`), the scan, list, search and pages |
| [`change.rs`](change.rs) | Save, update, delete, restore, separate, and an organisation that ends; every change holds one lock |
| [`folder.rs`](folder.rs) | One item on disk: the order of the writes, reading a version, recovery of a damaged record, and `remove`, the one place where an item is deleted |
| [`names.rs`](names.rs) | Ids, titles, extensions and file names |
| [`known.rs`](known.rs) | The records as they were last read, so that an unchanged file is not opened again |
| [`removed.rs`](removed.rs) | The saves of deleted items, so that a late save brings nothing back |

## How a save is decided

```mermaid
flowchart TD
    S["session, key, title, type, content"] --> K{"This key and content were saved before?"}
    K -- "yes, in an item" --> A["same; nothing changes"]
    K -- "yes, in an item that was deleted" --> D["refused: artifact_deleted"]
    K -- no --> O{"id of an item of the caller?"}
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
| One place for every item, outside the project folders | an item belongs to a person, not to a folder: a shared project must not hand out what its members made, and an item must outlive its project. A linked folder is the user's repository, and the Engine puts nothing in it | a folder in each project, which gives the item the rights and the life of the project |
| Whose an item is stands in its record and is asked for each item, by the one access rule (`directory::role`) | nothing about access is read off a path, so sharing single items later needs no move of files | the rights of the folder it lies in |
| An item goes with its chat: who may open the chat reads the item once the chat was shared (`Viewer::sees`), and only its owner renames, deletes or restores it. Every version must be from a shared chat | the same page stands in the shared answer already, and a team must find it in its list. A version made in a private chat must not come out through an older one | a second list of readers in each item, which could say something else than the chat |
| The project's or the organisation's owner and admins do not get an item of a chat that was not shared | nobody would be told that they read it | silent access for admins |
| `workspace/.artifact` is closed to every file method and folder list, for the machine's own user too, and to confined commands ([`roots.rs`](../../../../api/src/cep/roots.rs), [`os_sandbox.rs`](../../execution/os_sandbox.rs)) | a file read there would go around the owner in the record | leave it open to the machine's own user, whose tools and automations then read everybody's items |
| A star and a pin are kept by user | they say something about the person, not about the item | one star for all, which a second reader would change |
| The chat and the message of a version are named only to who may open that chat | an item outlives the access to its chat | always name them |
| The title the chat uses is kept apart from the title the user gave (`chat_title`) | after a rename the next version still finds its item | match by the shown title, which makes a second item after every rename |
| A wrong guess can be corrected with `separate` | two things in one chat can have the same title | ask the user at every save |
| There is no Trash here: `delete` moves the folder into the bin of the system or removes it, and [`folder.rs`](folder.rs) `remove` is the one place for it | the system has a bin already; two of them hide from the user where a file went | a time in the record and a job that empties it |
| A deleted item leaves the digest of its saves (key and content) behind, not its id | clients save by themselves, so a window that is still open must not bring an item back. The item's own record is looked at first, so one that is put back from a bin is an item as before | a mark on the id, which would close the way back from the bin |
| The chat's project comes from its header; if the caller may not open that project, the item has none | a client cannot put an item in a project by naming it | a `project_id` parameter |
| An unknown id and another user's item give the same error | an answer must not tell that an item exists | `forbidden` |
| The folder is named by the id, and a title only names the file: [`names.rs`](names.rs) makes one plain name that Windows, Linux and macOS accept | a title comes from a model or from a page, and an item is found without a scan | a folder named by the title, which needs `-2` for a second one and an id beside it |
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
| The Engine stops in the middle of a save or a delete | The old version is read, or the item is gone as a whole; a `.part-` folder older than a day is removed at the next new item |
| Disk full, or no right to write | The save is an error (`filesystem_error`, `os_permission_denied`); the item is as before |
| Windows: another program holds a file of the item open | A save that replaces it is an error (`os_permission_denied`) and the old version stays; so is a delete, and the item stays whole. The same call works once the file is closed |
| `artifact.json` is damaged or missing | Title, type and versions come from the files. The owner is not known, so only the machine's own user reaches the item; stars and pins are lost; the damaged file is kept as `artifact.json.damaged` at the next change |
| The folder was copied or renamed by hand | A folder whose name is not an id is left alone; renamed back, it is the item again |
| The folder was put back, from a bin or a backup | It is the item as before |
| The owner, the project, the chat or the organisation is gone | An owner that cannot be found: the machine's own user has the item. Otherwise it stays with its owner; the project and the chat are shown as null, and an item of an organisation that ends goes to the owner's Personal |
| The newest file was removed by hand | The item stays in the list; `get` answers `artifact_file_missing`, older versions can be read |
| Other files in an item's folder | A permanent delete leaves them, with the folder; the bin gets the folder as it is |

## Settings

`artifacts` in `config/settings.json` (`config.get` / `config.set`): `keep_versions` 20 (0: all; the
newest is never removed), `max_file_mb` 25.

## Tested

On Linux (Ubuntu 24.04 VM, 16 vCPU, network disk) on 2026-12-29:

| Test | Result |
|---|---|
| `cargo test -p cluaiz-api --no-default-features --test cep_artifacts_contract` | 18 passed, 0 failed, 3 ignored (two need a mounted disk or measure, one is the process that is killed) |
| `no_file_method_opens_the_artifacts` in `cep_home_contract` | passed: read, write, copy, move, delete, list, ingest and a project on the folder are refused to the owner and to a key |
| `cargo test -p cluaiz-agents --lib known` | 1 passed: changes by hand, of the same size, with an older date and by a move are seen, also of a damaged record |
| Processes killed while they save, in the same run | 20 of 20 left a whole version, none older than the last confirmed one |
| `CLUAIZ_SMALL_DISK=<mounted 4 MB tmpfs> … -- --ignored a_full_disk_is_an_error_and_keeps_the_old_version` | passed: `filesystem_error`, and the old version is read |

One test is only for Windows and one only for Linux file rights:
`a_file_another_program_holds_open_is_an_error_and_loses_nothing` and
`a_folder_that_cannot_be_written_is_an_error_and_changes_nothing`.

Speed, on the same machine, release build, items of 4.4 KB from 20 projects, through the router
(`CLUAIZ_ITEMS=2000 cargo test --release … -- --ignored --nocapture speed_of_a_large_list`):

| Call | 2,000 items | 5,000 items | 2,000 items in project folders, same day and method |
|---|---|---|---|
| Save a new item | 15.1 ms | 36.5 ms | 15.0 ms |
| List of 50, median / slowest | 10.8 / 12.0 ms | 25.7 / 30.3 ms | 11.3 / 12.3 ms |
| Search in the titles, median | 10.3 ms | 24.8 ms | 10.6 ms |
| Get with the content, median | 0.6 ms | 0.6 ms | 9.8 ms |
| List after the system dropped its file cache, median / slowest | 1,014 / 1,868 ms | 3,831 / 4,771 ms | 1,012 / 1,273 ms |

`get` opens one folder by its name, so its time does not grow with the number of items.

What an unchanged record saves (`known.rs`), median of 20 lists, measured on 2026-12-25 with the items in the project folders.
The first list after a start of the Engine reads every record.

| Machine | Items | Every record read | Only changed records read |
|---|---|---|---|
| Linux, as above | 2,000 / 5,000 | 26.2 / 61.9 ms | 12.0 / 29.1 ms |
| Windows Server 2022, 8 vCPU, NTFS, Defender on | 5,000 | 349.8 ms | 109.1 ms |

On that Windows machine 2,000 small files take 30 ms to ask for size and times and 76 ms to open and read.

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| Windows and macOS | the names and the renames are written for them, the tests of this layout ran on Linux only | a run there |
| Two Engines on one home | the lock is inside one process: two that save the same new item at once can make two items | a lock file, if such a setup is used |
| Over 5,000 items | a list and a save ask for size and times of all records of the machine, and the first one after a start reads them | an index that is made again from the folders, when real homes get there |
| Automations | see Decisions | a rule for whom an automation acts |
| `system.backup` | it packs `memory/` and `config/`, so no artifact is in it | a decision about the workspace in backups |
| Sharing one item without its chat | an item is read by its owner and by those its chat was shared with | the calls for it; the rule is asked for each item already |
