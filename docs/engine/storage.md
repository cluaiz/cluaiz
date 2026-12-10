<!-- name: Storage
description: Where the Engine saves chats, notes, agents and users: plain files or a database, replicas, storage rules and moving everything to another store. -->

# Storage

The Engine saves every chat, note, agent definition, project, user, organisation, activity line and prompt override. By default all of it is plain files under `<CLUAIZ_HOME>/memory/` (`~/.cluaiz/memory/`). The same data can go to SQLite, Postgres, MySQL, MongoDB or a store plugin instead, with the same chat, agent and CEP behaviour.

Storage is set with the CEP `storage.*` methods on `POST /v1/cep`, as the owner. The settings are kept in `config/storage.json`; with no file, everything is plain files.

## Add a store

A store is a named place to save data. `files` is the built-in store and always exists.

```json
{"jsonrpc": "2.0", "id": 1, "method": "storage.set_store",
 "params": {"name": "local-db", "kind": "sql", "url": "sqlite:C:/Users/me/sessions.db"}}
```

| `kind` | `url` |
|---|---|
| `sql` | `sqlite:<path>`, `postgres://…`, `mysql://…` |
| `document` | `mongodb://…` (database name in `database`, default `cluaiz`) |
| `plugin` | `http://…` of a store plugin (Bearer `token` if it needs one) |
| `objects` | `s3://bucket/prefix`, for attachments and other blobs only |

The Engine connects once before it saves the store, so a wrong URL or password is refused at once. `storage.test_store` connects again later and does one read. `storage.unset_store` removes a store from the settings; its data stays where it is. `storage.session_config` lists the stores and rules with secrets masked.

## Choose where chats go

A rule names a `primary` store, any number of `replicas`, and an `assets` store for blobs. `storage.set_rule` sets it at three levels, and the nearest one wins: one chat, then its project, then the Engine default.

```json
{"jsonrpc": "2.0", "id": 2, "method": "storage.set_rule",
 "params": {"level": "default", "rule": {"primary": "files", "replicas": ["team-pg"]}}}
```

- **Replicas.** Every write goes to the primary first. A background sender then copies it to each replica. `storage.sync_status` shows what still waits; `storage.sync_now` sends it now.
- **Remote primary.** When a database is the primary, writes wait in a local outbox on disk while it cannot be reached, so a network drop does not block or lose a message.
- **`local_cache: true`.** With a remote primary, a chat in use also has a local copy. The copy is removed after `cache_idle_seconds` without use (default 1800) once the remote store has every event.
- **`never_remote: true`.** That chat or project stays on this machine: only `files` and SQLite.

`rule: null` removes a project or chat rule, so it follows the next level again.

Users, organisations and activity lines are also copied to every database store of the default rule.

## Move everything to another store

`storage.copy` copies data from one store to another and checks each copy. It runs as a task: the call returns a task id at once, and `tasks.get` gives the result.

```json
{"jsonrpc": "2.0", "id": 3, "method": "storage.copy",
 "params": {"from": "team-pg", "to": "files"}}
```

- With `session_ids`, only those chats are copied.
- Without `session_ids`, every chat is copied, and then the records: users, organisations, organisation rules, activity, notes, agent definitions, projects and prompt overrides, and the rest of the record kinds between two databases. The result has `records.copied` with a count per kind.
- Each chat is checked after the copy: both stores have the same event count and the same last event. Sending the same chats twice adds nothing.

`storage.switch_primary` does the same whole copy to a store, checks the counts, and then makes that store the default primary.

A common use is a new computer: add the team database as a store, then copy from it into `files`.

### What a copy with `files` leaves out

Project memory, automations and automation runs are kept inside each project's own folder, such as `my-repo/.agents/automations/`. They travel with the project folder (for example with git). When one side of a copy is `files`, these three kinds are listed in `records.not_copied`. Between two databases they are copied like every other kind.

Stop other writers (chats, agents, automations) while a copy runs. If one kind fails, the kinds copied before it stay copied, and the task ends with `copy_incomplete` and the kind that failed. Run the copy again after fixing the cause.

## Methods

| Method | What it does |
|---|---|
| [`storage.session_config`](../api/cep/system/storage/storage.session_config.md) | Stores and rules, secrets masked |
| [`storage.set_store`](../api/cep/system/storage/storage.set_store.md) | Add or change a named store |
| [`storage.test_store`](../api/cep/system/storage/storage.test_store.md) | Connect to a store and do one read |
| [`storage.unset_store`](../api/cep/system/storage/storage.unset_store.md) | Remove a store from the settings |
| [`storage.set_rule`](../api/cep/system/storage/storage.set_rule.md) | Which stores keep chats, per default, project or chat |
| [`storage.copy`](../api/cep/system/storage/storage.copy.md) | Copy chats and records between stores |
| [`storage.switch_primary`](../api/cep/system/storage/storage.switch_primary.md) | Copy everything, then make a store the default primary |
| [`storage.sync_status`](../api/cep/system/storage/storage.sync_status.md) | What waits for each replica |
| [`storage.sync_now`](../api/cep/system/storage/storage.sync_now.md) | Send what waits now |
