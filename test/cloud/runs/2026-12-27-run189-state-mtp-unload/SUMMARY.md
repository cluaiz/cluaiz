# Run 189: exceptions of llama.cpp in state calls, MTP calls and the unload, before and after, on Linux

2026-12-27, `cluaiz-r104`, 16 logical processors, no GPU, Ubuntu 24.04.5. Branch `fix/foreign-exception-state`, on d55a5fd0.

| Name | Commit | What it is |
|---|---|---|
| before | d55a5fd0 | `fix/foreign-exception-abort` as Run 187 left it |
| after | 0bec74f7 | c001c66e (state), a649db82 (MTP), 70100f32 (unload) and a docs commit |

Build: `cargo build --release --locked --no-default-features -p cmd`, link time optimisation off, 16 codegen units. This is not the
release profile. A home of its own, port 8011.

## llama.cpp made to throw

`state_check.py` with `throw_state.cpp`: one call throws while a request runs, then a request is sent again. Each case three times. "Wait" means
that the wait for the device (`ggml_backend_sched_synchronize`) throws inside that call, as Vulkan does when its device is lost.

| What throws | Thrown | before: process ended | after: process ended |
|---|---|---|---|
| `llama_state_seq_get_size_ext` | 3 | 3 | 0 |
| wait in `llama_state_seq_get_data_ext` | 3 | 3 | 0 |
| wait in `llama_state_seq_set_data_ext` | 3 | 3 | 0 |
| wait in `llama_state_seq_save_file` (the KV of a session is saved) | 3 | 3 | 0 |
| wait in `llama_state_seq_load_file` (it is restored) | 3 | 3 | 0 |
| MTP: begin | 3 | 3 | 0 |
| MTP: accept | 3 | 3 | 0 |
| MTP: removing tokens of the draft context | 4 | 4 | 0 |
| MTP: process, draft (had a catch before) | 4, 3 | 0, 0 | 0, 0 |
| every wait while a model is unloaded | 3 | 3 | 0 |
| every wait while a model with MTP is unloaded | 3 | 3 | 0 |

- After: all 32 chats in which something was thrown gave the right answer with status 200, and so did all 38 requests after them.
- Of the calls that should throw later in an answer, two of three were not reached in two cases (`NOT THROWN` in `raw/mtp-*.txt`), because the answers were too short.
- After a failed unload the log says that the memory is free again when the program ends (6 of 6), and the model was loaded again for the next request.
- `state-*.txt` also has two cases of saved sessions that got a 404: the script had made up its session ids. `saved-*.txt` has them with ids from `sessions.create`.

## Tests, after

| Command (`cargo test --release --locked --no-default-features ... --no-fail-fast`) | passed, failed, ignored |
|---|---|
| `-p llama-engine` | 57, 0, 5 |
| `-p cluaiz-runtime` | 48, 0, 0 |
| `-p cluaiz-api` | 433, 0, 20 |
| `-p cmd -p cluaiz-automation-host` | 83, 0, 1 |

## Not tested

- A device that is really lost, any GPU, Vulkan, Windows, macOS, the release profile.
- `llama_state_save_file` and `llama_state_load_file`: nothing in the Engine calls their two functions (`save_prompt_cache`, `load_prompt_cache`).
- The speech model's unload and `resize_context` with a failed device.
- An exception inside a destructor of llama.cpp that copies to or from the device (`llama_io_write_host`, `llama_io_read_host`), and in
  `mtmd_free`. No guard outside llama.cpp can catch the first.

## Again

`scripts/setup.sh` builds and pulls (it expects a bundle of the branch), then `scripts/live.sh`.
