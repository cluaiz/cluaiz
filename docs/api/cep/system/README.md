# System & Infrastructure

<!-- Generated from the CEP registry by api/tests/cep_docs.rs; do not edit. -->

| Method | Scope | Runs as | Summary |
|---|---|---|---|
| [`activity.day`](./activity/activity.day.md) | read | sync | The actions of one day, oldest first: model calls, tool steps, files, git commands, agent runs, automation runs, sessions |
| [`activity.month`](./activity/activity.month.md) | read | sync | Totals of one month: actions by kind, tokens and time per model, agent, automation, tool, organisation, user and project, lines of code, commits and pushes |
| [`activity.overview`](./activity/activity.overview.md) | read | sync | All-time totals, the same fields as a month |
| [`activity.rebuild`](./activity/activity.rebuild.md) | admin | sync | Makes every month's totals and the overview again from the day files |
| [`config.get`](./config/config.get.md) | read | sync | The saved settings: one section, or all of them |
| [`config.set`](./config/config.set.md) | write | sync | Changes the given fields of one settings section; answers with the section as saved |
| [`invites.accept`](./invites/invites.accept.md) | write | sync | Accepts an invitation, once. A caller with a key joins the organisation as the user they are. A person without a key sends the code as the Bearer token: they get a user and an API key, which is in this reply |
| [`invites.cancel`](./invites/invites.cancel.md) | write | sync | Ends an open invitation of an organisation (admins): its code stops working at once |
| [`invites.create`](./invites/invites.create.md) | write | sync | Invites a person to an organisation with a role (admins); the code is in this reply only and works once. An invitation made by the Engine's owner also lets in a person who has no key yet |
| [`invites.list`](./invites/invites.list.md) | read | sync | The open invitations of an organisation (admins); never a code |
| [`invites.show`](./invites/invites.show.md) | read | sync | What an invitation code is for, before it is accepted: the organisation, the role and the end date |
| [`lock.add`](./lock/lock.add.md) | write | sync | Locks a chat or project of the caller, or an organisation for the caller alone, at once. Nobody opens, reads, renames or deletes a locked chat or project, by the API, an AI tool or an automation either |
| [`lock.change`](./lock/lock.change.md) | write | sync | A new PIN or pattern, with the one until now or with the recovery code. What is locked stays locked and keeps its content. After the recovery code there is a new code |
| [`lock.check`](./lock/lock.check.md) | write | sync | Whether the PIN is right; opens nothing (the locked App asks) |
| [`lock.close`](./lock/lock.close.md) | write | sync | Closes what the caller has opened: one thing, or all of them |
| [`lock.delete`](./lock/lock.delete.md) | write | sync | Takes the lock off a thing for good |
| [`lock.open`](./lock/lock.open.md) | write | sync | Opens a locked thing for the caller until they did not use it for `open_minutes`, called `lock.close`, or the Engine started again |
| [`lock.set_up`](./lock/lock.set_up.md) | write | sync | The first PIN or pattern of the caller, for everything they lock. The recovery code in the reply is shown this once |
| [`lock.settings`](./lock/lock.settings.md) | write | sync | Whether the App asks for the PIN at its start, and after how many minutes without use an open thing is locked again |
| [`lock.status`](./lock/lock.status.md) | read | sync | Whether the caller has a PIN or pattern, and what they have locked with it; never the PIN |
| [`lock.turn_off`](./lock/lock.turn_off.md) | write | sync | Ends the caller's PIN and takes the lock off everything they locked |
| [`orgs.add_member`](./orgs/orgs.add_member.md) | write | sync | Adds a user to an organisation, or changes their role (admins) |
| [`orgs.create`](./orgs/orgs.create.md) | write | sync | Makes an organisation; the caller is its owner and admin |
| [`orgs.create_team`](./orgs/orgs.create_team.md) | write | sync | Makes a team in an organisation (admins). Its projects are open to everybody in it, and so is a chat with the team's id in its `members` |
| [`orgs.delete`](./orgs/orgs.delete.md) | write | sync | Marks an organisation for deletion after its `delete_after_days` setting (default 30) (admins); nothing is removed now, users and their other organisations stay |
| [`orgs.delete_team`](./orgs/orgs.delete_team.md) | write | sync | Deletes a team (admins). Its users, projects and chats stay in the organisation; its own rules, skills and notes go with it. What was open through the team is closed to its users, unless it is open to them in another way |
| [`orgs.get`](./orgs/orgs.get.md) | read | sync | One organisation the caller belongs to, with the names of its people and its rules (AGENTS.md) |
| [`orgs.leave`](./orgs/orgs.leave.md) | write | sync | The caller leaves an organisation and its teams. Their own chats and projects stay theirs; what others shared there is closed to them |
| [`orgs.list`](./orgs/orgs.list.md) | read | sync | Organisations the caller belongs to, with the names of their people. One the caller has locked has `locked` and no people, teams or text (`lock.open`) |
| [`orgs.picture`](./orgs/orgs.picture.md) | read | sync | The logo or the banner of an organisation the caller belongs to; `orgs.update` sets them |
| [`orgs.remove_member`](./orgs/orgs.remove_member.md) | write | sync | Takes a user out of an organisation (admins); their sessions stay theirs. With `end_keys` the Engine's owner also ends their API keys, everywhere |
| [`orgs.restore`](./orgs/orgs.restore.md) | write | sync | Takes back `orgs.delete` before its date (admins): the organisation is used again as before. Invitations that were open at the deletion stay ended |
| [`orgs.update`](./orgs/orgs.update.md) | write | sync | Changes an organisation's name, text, logo, banner, rules or settings (admins); what is not sent stays |
| [`orgs.update_team`](./orgs/orgs.update_team.md) | write | sync | Changes a team's name, task, lead, users or projects (admins; the owner of a project gives it to a team or takes it back themselves). Who comes in opens at once what the team has, who goes out loses it |
| [`rpc.discover`](./rpc/rpc.discover.md) | read | sync | The OpenRPC description of the methods you may call |
| [`security.access`](./security/security.access.md) | admin | sync | Access log lines (time, key or unknown, client address, user agent, route, result), newest first, with filters; never a key or a body |
| [`security.alerts`](./security/security.alerts.md) | admin | sync | Security alerts (rate_limited, bad_key_burst, new_ip, expires_soon), newest first; each is also the event security.alert_raised |
| [`security.alerts_read`](./security/security.alerts_read.md) | admin | sync | Marks security alerts read (all when `ids` is empty) |
| [`security.summary`](./security/security.summary.md) | admin | sync | Per key and per client address: requests, denials, counts per result and last seen; an address that never signed in with a valid key is known: false |
| [`storage.clean`](./storage/storage.clean.md) | write | sync | Removes cached temporary media |
| [`storage.copy`](./storage/storage.copy.md) | write | task | Copies sessions, and on a whole-store copy also notes, agents, projects, users and the other records, from one store to another and checks each copy, as a task (pull from a replica on a new machine) |
| [`storage.session_config`](./storage/storage.session_config.md) | read | sync | Session stores and storage rules, secrets masked |
| [`storage.set_rule`](./storage/storage.set_rule.md) | write | sync | Sets which stores keep sessions: the Engine default, one project's sessions or one session |
| [`storage.set_store`](./storage/storage.set_store.md) | write | sync | Adds or changes a named session store; it is connected once before it is saved |
| [`storage.status`](./storage/storage.status.md) | read | sync | Temporary media storage usage |
| [`storage.switch_primary`](./storage/storage.switch_primary.md) | write | task | Copies sessions and supported records, checks each session history, then makes the destination the default primary, as a task |
| [`storage.sync_now`](./storage/storage.sync_now.md) | write | task | Sends what waits for replicas and shared event and record outboxes now, as a task |
| [`storage.sync_status`](./storage/storage.sync_status.md) | read | sync | Where each replica stands and what waits in each shared event and record outbox |
| [`storage.test_store`](./storage/storage.test_store.md) | read | sync | Connects to a named store and does one read |
| [`storage.unset_store`](./storage/storage.unset_store.md) | write | sync | Removes a named session store from the settings (its data stays where it is) |
| [`storage.usage`](./storage/storage.usage.md) | read | sync | Disk space and Engine storage use by kind; counts in the background and never waits |
| [`system.audit`](./system/system.audit.md) | admin | sync | The newest lines of the CEP audit log, newest first |
| [`system.backup`](./system/system.backup.md) | admin | sync | One zip of the home's memory (sessions with their vectors, notes, users, organisations, activity), config, and the work in workspace and organisations (projects, artifacts, agent files), with a backup.json manifest, in `ops.backup_dir`. Sessions kept in a database or object store are backed up with that store's own tools; the manifest names them. Restore with `cluaiz restore <file>` while the server is stopped |
| [`system.events`](./system/system.events.md) | read | sync | Recent Engine events (model loads and unloads, downloads, tasks, approvals, tool installs) after a cursor, with an optional long-poll wait |
| [`system.exec`](./system/system.exec.md) | admin | sync | Runs a program on the host and returns its output; the owner approves each call |
| [`system.info`](./system/system.info.md) | read | sync | Engine name and version, CEP version, hardware, the LAN address, and for the machine's own user the saved records that could not be read since the start |
| [`system.live`](./system/system.live.md) | read | sync | Current process, memory, CPU and GPU telemetry |
| [`system.plan`](./system/system.plan.md) | read | sync | Plans an installed model without loading its weights or changing saved settings |
| [`system.ps`](./system/system.ps.md) | read | sync | Loaded model execution plan and hardware snapshot |
| [`system.terminal_input`](./system/system.terminal_input.md) | admin | sync | Sends keys to a command the caller started with `system.exec` and `interactive` |
| [`system.update_check`](./system/system.update_check.md) | read | sync | Whether a newer Cluaiz release is published: this Engine's version and the newest release on GitHub. Installs nothing (`cluaiz self update` does) |
| [`tasks.cancel`](./tasks/tasks.cancel.md) | read | sync | Cancels a running task |
| [`tasks.get`](./tasks/tasks.get.md) | read | sync | A task's status, progress and new events |
| [`tasks.list`](./tasks/tasks.list.md) | read | sync | Your tasks that have not expired, newest first |
| [`tasks.result`](./tasks/tasks.result.md) | read | sync | A task's final result or error; waits up to wait_ms |
| [`tokens.create`](./tokens/tokens.create.md) | admin | sync | Makes a new named API key (at most `auth.max_api_keys`, default 5) with an optional expiry, sources, scopes, groups and limits; the key is in this reply |
| [`tokens.list`](./tokens/tokens.list.md) | admin | sync | The API keys (name, user, hint, created, expiry, last use, sources, scopes, groups, limits with remaining requests and reset time); never a key itself |
| [`tokens.revoke`](./tokens/tokens.revoke.md) | admin | sync | Removes an API key (by position, name, key or hint) without changing whether authentication is required |
| [`tokens.rotate`](./tokens/tokens.rotate.md) | admin | sync | Replaces a key with a new one under the same name and rules; the old key stops working at once. The new key is in this reply |
| [`tokens.show`](./tokens/tokens.show.md) | admin | sync | The full key of a key stored plain (`auth.key_storage` = plain); a hashed key cannot be shown. Audited |
| [`usage.get`](./usage/usage.get.md) | read | sync | Model use in a range of days: requests, input and output tokens and time per user and model, from the activity lines; as JSON rows or CSV. The owner sees every user; another user only their own rows |
| [`users.assistant`](./users/users.assistant.md) | read | sync | The settings of the caller's Assistant, as the App saved them; null when there are none yet |
| [`users.list`](./users/users.list.md) | admin | sync | Every user this Engine knows |
| [`users.me`](./users/users.me.md) | read | sync | The calling user and the organisations they belong to |
| [`users.picture`](./users/users.picture.md) | read | sync | The picture or banner of the caller, or of a user in one of the caller's organisations; with a banner comes `pattern`, the word it is drawn from while there is no picture |
| [`users.set_assistant`](./users/users.set_assistant.md) | write | sync | Keeps the settings of the caller's Assistant for all their devices; nobody else reads them |
| [`users.switch`](./users/users.switch.md) | write | sync | Switches the organisation the caller works in (profile switch); new sessions go there |
| [`users.update`](./users/users.update.md) | write | sync | Changes the caller's own name, picture and banner, which their devices and colleagues see |

All categories: [CEP reference](../README.md). Folder: `docs/api/cep/system/`.
