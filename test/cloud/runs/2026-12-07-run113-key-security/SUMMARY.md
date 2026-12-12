<!-- name: Run 113: API key security
description: Live test of key storage (plain and hash), expiry, rotation, request windows, wrong-key limits, sources, scopes and groups, App access, the access log and alerts on an isolated home and port 8011. -->

# Run 113: API key security (2026-12-07)

Machine: the owner's Windows 11 laptop, CPU build (`cargo build -p cmd --no-default-features`), no model loaded.
Home: a fresh temporary `CLUAIZ_HOME`, port 8011, host 127.0.0.1. The owner's port 8000 and `~/.cluaiz` were not touched.
Scripts print no key: they compare keys and print only true or false.

How to rerun: start `cluaiz serve` with `CLUAIZ_HOME=<new folder> CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1`, then
`python -I scripts/live.py <home>`. For pass 2, stop the server, run `cluaiz token create --name cli` with the same
home (it turns `api_auth.required` on), start the server again and run `python -I scripts/live.py`-style `scripts/live2.py <home>`.

## Pass 1: authentication off (the default), [results/pass1.txt](results/pass1.txt)

| Check | Result |
|---|---|
| `tokens.create` with `key_storage` plain stores plain; `tokens.list` never holds the key | `stored: plain`, key in list: False |
| `tokens.show` of a plain key | the same key |
| `config.set auth {"key_storage": "hash"}` | note "1 stored keys are now kept as SHA-256 hashes ...", plain key no longer in `permission.json` |
| `tokens.show` of a hashed key | error `key_hashed` |
| The converted key | HTTP 200 |
| Key with its own limit 2 per 60 s | 200 (remaining 1), 200 (remaining 0), 429 `rate_limited` with Retry-After 50 |
| `tokens.list` limits | `remaining 0` and `reset_at` = the end of the minute |
| `expires_at` in the past at create | `invalid_params` |
| Key with `scopes ["read"]`, `groups ["models"]` | `models.list` ok, `config.get` refused `forbidden`, needs `group config` |
| `sources: loopback` key from 127.0.0.1 | 200 |
| `auth.app_access` off, `Origin: http://tauri.localhost` with the session token | 403 `app_access_off` |
| Access log | `bad_key` and `scope_denied` lines written; no key text in `access.jsonl` |
| Alerts | `expires_soon`, `new_ip`, `rate_limited`; 6 `security.alert` events in `system.events`; mark read: 6 |

## Pass 2: authentication on, [results/pass2.txt](results/pass2.txt)

| Check | Result |
|---|---|
| No key | 401 `unauthorized` |
| Key with `expires_at` 4 s ahead | 200 before, 401 `token_expired` after |
| `tokens.rotate` | old key 401, new key 200 |
| `failed_auth_per_minute` 12, 14 wrong keys | 11 x 401 then 429 (the 401 of the rotated key was the 12th failure); next wrong key 429 `too_many_failed_auth` with Retry-After |
| Session token from the blocked address | 200 (the owner is not locked out) |
| Alerts | `bad_key_burst`, `expires_soon`, `new_ip` |

Access log after both passes (40 lines, `auth.access_log` = denials): 27 bad_key, 9 rate_limited, 2 expired,
1 scope_denied, 1 app_denied; no `ok` lines, as the setting says.

Found and fixed during the run: the wrong-key block first refused the owner's session token too; now the session
token passes and every API key from the blocked address is refused.

Not tested live: a `sources: loopback` key from another machine (unit test `a_loopback_key_is_refused_from_the_network...`),
the native pipe.
