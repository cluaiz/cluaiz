<!-- name: security
description: The data side of security: permission.json (listen address, API keys, approval and sandbox modes), key hashing and expiry, request limits, the access log, security alerts and the CEP audit log. -->

# Security settings (`security/`, crate `cluaiz-security`)

The data side of security. It owns `permission.json` (what the server listens on, API keys, the agent's
approval mode, the OS sandbox mode, the `system.exec` policy, the active model slots) and the CEP audit log
file. It enforces nothing itself: each check runs where the call is made, and reads its setting from here.

## At a glance

- **Platform support:** all (plain files under the selected home; no OS calls).
- **Reusability level:** shared data crate. Read by `api`, `agents`, `cmd` and `automation`.
- **Dependencies:** `cluaiz-core` (`EnvironmentManager`: where the home and `config/` are),
  `cluaiz-cep` (the `Audit` trait and `AuditEntry` it implements, and `events::publish` for alerts),
  `serde`/`serde_json`, `chrono` (timestamps, key expiry), `uuid` (new API keys), `sha2` (key hashes).

## How it works

![permission.json has the file and a server copy loaded at boot; the CLI writes only the file, CEP writes both](../docs/assets/engine/permission-copies.png)

Two copies of the settings exist at run time:

- **The file**, read again by most callers each time (`PermissionSchema::load()`; 24 call sites outside tests on 2026-11-21, for
  example `api/src/handlers/chat/authorize.rs:105`, `agents/src/execution/os_sandbox.rs:258`).
- **The server's copy**, loaded once at boot into `AppState.permission_schema`
  (`api/src/state.rs:28`). The bearer-token check (`api/src/auth.rs:91-99`), `system.exec`
  (`system_exec.rs:44`), `tokens.*` and `config.*` use this copy. CEP `config.set` and `tokens.create`
  update both copies; the CLI (`cluaiz token create`, `cluaiz permission ...`) writes only the file,
  so a running server keeps its token setting until it restarts (recorded in run 29,
  `test/cloud/runs/2026-11-21-run29-docs-first-api-request/`).

## Interface
| Construct | Kind | What it is |
|---|---|---|
| `PermissionSchema` | struct, serde | The whole `permission.json`. Every field has a serde default, so an old or partial file loads |
| `PermissionSchema::load()`, `load_from(path)` | fn | Reads the file; a missing file gives `Default`; an unreadable or invalid one gives `Default` with a warning, and an invalid one is copied to `permission.json.broken`. Of an invalid file that is JSON, `api_auth.required: true` is kept |
| `PermissionSchema::save()`, `save_to(path)` | fn | Writes `permission.json.tmp`, then renames it over the file |
| `PermissionSchema::save()` | fn | Writes the whole file, pretty JSON |
| `PermissionSchema::merge_patch(&Value)` | fn | Applies a CEP `config.set` patch: checks every known field first, then writes; unknown fields are ignored |
| `get_active_{chat,embedding,vision,audio}_model()` | fn | The model ID of a slot (`chat_slot`, `embed_slot`, ...), else the older `chat_models` / `vector_models` field |
| `set_active_{chat,embedding}_model(id)` | fn | Loads, sets slot and old field, saves |
| `ApiToken` (`api_keys.rs`) | struct | One key: `name`, then `token` (stored plain) or `hash` (SHA-256 hex) with `hint` (`sk-cluaiz-…abcd`), `created_at`, `expires_at`, `sources` (`any` / `loopback`), `scopes`, `groups`, `rate_limits`. `new(name, key, storage, now)`, `is_expired`, `hash_in_place`, `public` (the `tokens.list` view: never the key or its hash) |
| `Invite` (`invites.rs`) | struct | One open invitation to an organisation: `id`, `hash` (SHA-256 hex of the code), `hint`, `org`, `role`, `name`, `created_by`, `new_user` (a person without a key may accept it), `created_at`, `expires_at`. `public` is the `invites.list` view; `ApiAuth::open_invite` finds one by its code, in constant time; `ApiAuth::name_for` makes a key name from a person's name |
| `ApiAuth` (`api_keys.rs`) | struct | `required` (default `false`), `tokens` and `invites`; `generate_token`, `add`, `next_name` (`key<N>`), `find` (compares every key in constant time), `name_of`, `hash_all`, `position` / `remove_token` (position, name, key or hint) |
| `Limiter` (`rate_limit.rs`) | struct | "At most N per window" counters per caller, several windows at once; `take`, `blocked`, `peek` with exact `reset_at` |
| `AccessLog` (`access_log.rs`) | struct | `access.jsonl`: `record`, `query` (filters), `summary`, `seen_ips`; rotated like the audit file |
| `Alerts` (`alerts.rs`) | struct | `security-alerts.json` (newest 500): `raise` (also the event `security.alert_raised`; no repeat within 10 minutes), `list`, `mark_read` |
| `key_usage` | module | last use per key in `config/api_key_usage.json`, written at most once a minute |
| `ExecPolicy` | struct | `allow_shell`, `without_approval` for CEP `system.exec`; both `false` by default |
| `SECURITY_MODES` | const `[SecurityModeInfo; 3]` | `full_access`, `sandboxed` (default), `strict`, with the text a settings screen shows |
| `chat_security_mode(global, requested)` | fn | The mode one chat request runs in: the stricter of the global mode and the request's `approval_mode` (a chat can only tighten, because any API caller can send the field); an unknown id is an error naming `approval_mode`. Never writes the setting |
| `OS_SANDBOX_MODES` | const | `auto` (default), `required`, `off` |
| `AuditFile` | struct, implements `cluaiz_cep::Audit` | Append-only JSON-lines log with rotation; `in_home()`, `recent(limit)` |

### `permission.json` fields and who reads them

| Field | Default | Read by |
|---|---|---|
| `api_host` | `0.0.0.0` | `api/src/lib.rs:90` (`CLUAIZ_HOST` wins), `automation/host/src/reach.rs` |
| `api_port` | `8000` | `api/src/lib.rs:133` (`CLUAIZ_PORT` wins), `cmd/src/main.rs` |
| `connection_protocol` | `http` | `cmd/src/cli/server.rs` (printed address) |
| `api_auth.required`, `api_auth.tokens` | `false`, `[]` | `api/src/auth.rs` and `api/src/auth_guard.rs` (server copy), CEP `tokens.*`, `cmd/src/cli/token.rs`, `cmd/src/cli/provider.rs` |
| `agent_security_mode` | `sandboxed` | `api/src/handlers/chat/authorize.rs`, `cmd/src/agent/mod.rs`, `agents/src/installer/tools_client.rs`, `automation/host/src/tools.rs` |
| `os_sandbox` | `auto` | `agents/src/execution/os_sandbox.rs` (`CLUAIZ_OS_SANDBOX` wins) |
| `exec.allow_shell`, `exec.without_approval` | `false`, `false` | `api/src/cep/methods/system_exec.rs` |
| `active_slots` | `{}` | `api/src/utils/slots.rs`, chat preflight, audio, `cmd/src/cli/ingest.rs` |
| `lazy_load_model` | `true` | `api/src/lib.rs` (load the chat model at boot when `false`) |
| `stream_telemetry` | `false` | chat preflight (usage in every stream) |
| `model_header_info` | `false` | `api/src/handlers/chat/turn_end.rs`, `agent_loop.rs` |
| `chat_models`, `vector_models` | empty | fallback of the slot getters only |

User-facing description of the same fields: [docs/engine/permission.md](../docs/engine/permission.md).

### Audit line

One line per call of a method whose scope is not `read`, and per denial of any call
(`cep/src/dispatch.rs:111-130`; denials are `UNAUTHENTICATED`, `FORBIDDEN`, `APPROVAL_REQUIRED`).
Automation webhooks write the same lines (`automation/host/src/webhook.rs:43`).

```json
{"ts":"2026-10-25T10:30:00.000Z","principal":"owner","method":"fs.write","scope":"write","params_sha256":"9f2c…","code":null,"ms":3}
```

## Files
- `src/permission_schema.rs`
  - **Logic:** serde struct with a default function per field; `load` / `save` against
    `EnvironmentManager::current().config_dir()/permission.json`.
  - **Flow of `merge_patch`:** every known field is validated into a local value first (enum fields
    against their allowed list, switches as booleans); only when all pass are they assigned. Of
    `api_auth` only `required` changes: the keys belong to `tokens.*`, so a patch without them, or with
    the list as `config.get` showed it, keeps them, and any other list is an error (test
    `the_login_switch_changes_alone_and_never_the_keys`). The other object fields (`active_slots`, `exec`, `chat_models`, `vector_models`) are replaced whole
    when they parse, skipped when they do not.
  - **Who may send them:** `config.set` takes `api_auth`, `agent_security_mode`, `os_sandbox` and `exec`, and
    the whole section `auth`, from the owner only (`owners_choice` in `api/src/cep/methods/config.rs`, test
    `a_key_cannot_give_itself_more_than_the_owner_gave_it`): a key with the write scope could otherwise
    switch off the approvals that limit it.
  - **Why the address is not patched:** `api_port`, `api_host`, `connection_protocol` change only
    through the CLI (`cluaiz permission port|host`) or the file, never through a remote CEP call.
  - **Why `remove_token` takes an index, the full key or a masked suffix:** the CLI and the App list
    keys masked (`sk-••••abcd`); a masked suffix that matches two keys is refused rather than guessed.
- `src/api_keys.rs` (tests in `src/api_keys_tests.rs`)
  - **Two storage forms, chosen by `auth.key_storage`:** `plain` (default, the behaviour before) keeps
    `token`; `hash` keeps `hash` and `hint`. Both load from the same file, so a file with a mix works.
    `hash_all` converts plain keys when the setting switches to `hash` (`api/src/cep/methods/tokens.rs`
    `key_storage_switched`, after a backup). There is no other format and no compatibility reader.
  - **Why SHA-256 and not a slow password hash (argon2, bcrypt):** a generated key holds 128 random bits
    (UUID v4 without dashes), so guessing it from its hash is not practical, and a fast hash keeps every
    request cheap. GitHub and Stripe hash keys the same way for the same reason.
  - **Why `find` compares every key:** stopping at the first match would make the time depend on the
    position of the matching key.
  - **Why a broken `expires_at` counts as expired:** a hand-edited date must never make a key live forever.
- `src/invites.rs`
  - **Why beside the keys and not in the organisation's record:** an accepted invitation becomes a key, and both
    are then one save of one file; a crash in between cannot leave a used code open with its key made.
  - **Why only the hash of a code is kept, whatever `auth.key_storage` says:** a code is given to one person once
    and never has to be shown again.
  - **Why an own prefix (`inv-cluaiz-`):** a person sees that it is not a key. The check does not depend on it.
- `src/rate_limit.rs`
  - **Fixed windows from the Unix epoch** (window `k*w .. (k+1)*w`): the reset time is exact and the same
    for every client, and the state is one counter per key and window. Not chosen: a token bucket (its
    reset time is only an estimate) and a sliding log (one entry per request: 5000 per day keeps 5000
    entries per key). Cost: up to twice a limit can pass around a window's edge.
- `src/access_log.rs`, `src/alerts.rs`, `src/key_usage.rs`
  - **Why the last use is not in `permission.json`:** a write on every request could race `tokens.create`
    and lose a new key; a separate file written at most once a minute cannot.
  - **Why alerts are a file as well as an event:** the event ring (`system.events`) is in memory and has
    no read state; a person needs alerts after a restart and needs to mark them read.
- `src/audit.rs`
  - **Logic:** `Mutex<()>` around append; rotation when the file reaches 10 MiB (`MAX_BYTES`), keeping
    3 old files (`KEEP`; `.1` is the newest).
  - **Why only a hash of the params:** the log must never hold file contents, keys or chat text; the
    SHA-256 lets two identical calls be matched without storing them.
- `src/lib.rs`: module list and re-exports.

## Decisions
| Decision | Why | Alternative not taken |
|---|---|---|
| Data here, enforcement at the call site | Each check needs its own context (the HTTP request in `auth.rs`, the tool entry in `agents`, the CEP scope in `cep/`); one crate for all checks would depend on all of them | A central `check(...)` API in this crate |
| Every field has a serde default | Files written by older versions or by the App load without migration | A versioned schema with migrations |
| `merge_patch` validates all fields before writing any | A patch with one bad value changed half the settings before (test `the_security_mode_and_switches_are_saved_and_a_wrong_value_changes_nothing`) | Apply field by field |
| Address fields not patchable over CEP | A remote caller with a key could otherwise move or expose the server | Allow with `admin` scope |
| Audit stores `params_sha256`, not params | Params can hold secrets and user text | Store params, redact by pattern |

## Tested

| Test | What it proves | Run |
|---|---|---|
| `merge_tests::os_sandbox_patch_takes_only_known_modes` | only `auto`/`required`/`off` are saved; a bad value saves nothing | `cargo test -p cluaiz-security` |
| `merge_tests::the_security_mode_and_switches_are_saved_and_a_wrong_value_changes_nothing` | valid patch saved; a patch with one bad value changes nothing; `api_port` / `api_host` are not patched | same |
| `merge_tests::the_listed_modes_are_the_saved_values_and_one_is_the_default` | `SECURITY_MODES` and the stored values agree; exactly one default | same |
| `token_and_slot_tests::chat_mode_only_tightens` | a request mode never loosens the global one; absent = global; unknown global = sandboxed; a bad id is an error | same |
| `merge_tests::a_broken_file_loads_as_defaults_and_is_kept_for_recovery` | an invalid file gives defaults and is copied to `.broken`; a missing file gives defaults | same |
| `load_tests::login_stays_required_when_the_keys_cannot_be_read`, `…_when_another_field_has_the_wrong_type`, `…_at_the_next_start_and_after_a_save` | JSON that does not fit and says login is required: it stays required at every start and after a save, with the other fields at their defaults | same |
| `load_tests::login_that_was_off_or_not_named_stays_off` | `false`, no `required`, a value that is not `true`, and a file that is not JSON leave login off | same |
| `load_tests::the_log_names_the_place_and_never_a_value_of_the_file` | six files with a made-up key in six places: the captured warning has the line and column and no part of the key | same |
| `merge_tests::save_replaces_the_file_whole_and_leaves_no_temporary_file` | the saved values load back; no `.tmp` is left | same |
| `api_keys::tests::a_hashed_key_keeps_only_the_sha256_and_a_hint_and_still_matches` | with `hash` the saved JSON holds no key, only the hash and `sk-cluaiz-…1111`; the key still finds its name; SHA-256 of `abc` matches the known value | same |
| `api_keys::tests::plain_and_hashed_keys_live_side_by_side_and_hash_all_converts_plain_ones` | a mixed file works; `hash_all` converts once, a second run changes nothing, keys keep working | same |
| `api_keys::tests::a_plain_key_file_from_before_hints_still_loads` | `{name, token}` from before loads and gets a hint; an unknown field is refused | same |
| `api_keys::tests::expiry_is_checked_and_a_broken_date_counts_as_expired` | no expiry never expires; past time expired; a date is the end of that day; a broken value is expired | same |
| `api_keys::tests::the_public_view_never_holds_the_key_or_its_hash` | the `tokens.list` view of plain and hashed keys holds neither | same |
| `api_keys::tests::keys_are_found_by_position_name_key_or_hint` | position from 1, name, full key, `sk-****1111`, `sk-cluaiz-…2222`; short or shared hints refused | same |
| `api_keys::tests::names_are_checked` | used or invalid names refused | same |
| `invites::tests::*` | a code opens only its own invitation until it ends, is not a key and is in no saved or shown text; a key name made from a person's name is valid and free | same |
| `api_keys::tests::sanitize_drops_records_without_a_usable_key` | short plain keys and non-hex hashes are dropped | same |
| `rate_limit::tests::a_fixed_window_refuses_past_the_limit_and_names_the_exact_reset` | 3 per 60 s: the 4th at second 1010 is refused with reset 1020 and Retry-After 10; the next window starts empty; callers are separate | same |
| `rate_limit::tests::several_limits_apply_at_once_and_a_refusal_counts_nothing` | per minute and per day together; a refused request counts nothing; 100 per 7 days resets at 604800 | same |
| `rate_limit::tests::no_limits_never_refuse` | an empty list never refuses | same |
| `access_log::tests::lines_are_filtered_summarised_and_rotated` | filters by result, key and time; summary counts, `known` per address; no key in the file; rotation | same |
| `alerts::tests::alerts_are_kept_not_repeated_and_marked_read` | the same alert is not repeated within 10 minutes; another address is a new alert; mark one or all read | same |
| `token_and_slot_tests::each_slot_getter_takes_the_slot_model_first_then_the_older_field` | chat, embedding, vision and audio getters: the slot's `model_id` wins; a missing slot or a slot without a model falls back to `chat_models.text` / `vector_models.*`; neither gives none | same |
| `audit::tests::test_lines_rotation_and_no_params` | lines are written, the newest is first, the hash is 64 hex chars, rotation at the size limit, no file past `KEEP` | same |
| `permission_load_tests.rs` (5 tests) | `permission.json` that does not fit the schema: what stays of the login switch, and what the log says | same |

Result on 2026-12-06 (Windows 11): 21 passed, 0 failed (`cargo test -p cluaiz-security`). By hand, `cluaiz -v permission` with a cut file in a temporary home printed the warning, showed port 8000 (the default) and left `permission.json.broken`. On 2026-12-28 (Linux): `load_tests` 5 passed, 40 times in a row; with the reader before them 4 of the 5 fail.

Covered elsewhere: the bearer token on HTTP routes in several `api/tests/*_contract.rs` suites (for example
`embedding_contract.rs:91`, `document_contract.rs:44`: a request without a key gets 401), `system.exec` policy in `api/tests/cep_exec_contract.rs`,
the token restart behaviour by hand in run 29.

Not tested here: a crash between the write and the rename, concurrent writers.

## Failure and recovery

| Failure | What the code does |
|---|---|
| `permission.json` missing | `load()` returns defaults; the file is created on the first `save()` |
| `permission.json` is not valid JSON | `load()` returns defaults with a `warn` line naming the file, line and column, and copies the file to `permission.json.broken`, so a later save cannot lose its tokens. Why defaults and not a refusal to start: refusing would change the start-up behaviour. Such a file cannot say whether login was required, so login is off |
| `permission.json` is JSON, but a field does not fit (for example the plain text keys of 0.2.0) | the same, but `api_auth.required: true` is kept, and a later save writes it. Why: the default would open the server to everyone. The keys are not taken over (there is one key format and no reader of an older one); the session token or `cluaiz token create` makes new ones. Why the warning has no text of the error: `serde_json` quotes the value, which can be a key |
| `save()` fails or is interrupted | the error goes to the caller (`anyhow::Result`); the new content is written to `permission.json.tmp` and renamed over the file, so a crash leaves the old file whole |
| Two processes save at once | the last writer wins; there is no lock across processes |
| Audit file cannot be written | a `warn` log line; the CEP call itself still succeeds |
| Audit rotation rename fails | ignored; the next line is appended to the current file |
| Access log, alerts or key-usage file cannot be written | the request is still served (a `warn` line for the access log); limits are unaffected because they count in memory |
| Engine restarts | rate-limit counters start again from zero; the access log, alerts and last use stay on disk |

## Sources

- CEP dispatch and its audit rule: [`cep/src/dispatch.rs`](../cep/src/dispatch.rs).
- Where each setting is enforced: [`api/src/auth.rs`](../api/src/auth.rs),
  [`agents/src/execution/os_sandbox.rs`](../agents/src/execution/os_sandbox.rs),
  [`api/src/cep/methods/system_exec.rs`](../api/src/cep/methods/system_exec.rs),
  [`api/src/handlers/chat/authorize.rs`](../api/src/handlers/chat/authorize.rs).

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| No `tokens.update` | changing a key's sources, scopes, groups or limits needs revoke and create | an owner decision on the method |
| CLI changes do not reach a running server | `cluaiz token create` needs a server restart (run 29) | the server re-reading the file, or the CLI calling CEP when a server runs |
