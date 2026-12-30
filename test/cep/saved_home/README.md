<!-- name: Saved homes of released Engines
description: Homes filled by a released Engine; a check opens each with the Engine of today and compares what every person sees. -->

# Saved homes of released Engines

A home (`CLUAIZ_HOME`) filled by a released Engine, kept as `<version>-<store>.zip`. The check opens a copy with the
Engine of today and compares what every person sees with what the released Engine showed (`<version>-<store>.json`).

```bash
python test/cep/saved_home/saved_home.py check <path of cluaiz>          # Linux, about 15 seconds
python test/cep/saved_home/saved_home.py make <path of cluaiz> files     # once per release
python test/cep/saved_home/saved_home.py make <path of cluaiz> sqlite    # once per release
```

It uses the ports 8011 and 8019 and the folder `/tmp/cluaiz-saved-home`, which must not exist. Exit code 0 when
nothing is missing, else one line per difference.

**What a home holds.** The machine's own user, two people and a read-only key; an organisation with a shared chat; for
each person a project, a chat with an answer, notes, a page with two versions, a picture, a file and an indexed text; an
agent, two automations with a finished run each, settings, a prompt, a provider and a remembered fact. `files` keeps
records in files, `sqlite` in a database.

**What is compared.** Each person is asked for the lists and for every chat, project and artifact, also those of
others, so a refusal that turned into an answer is a difference too. The home is started twice, because a first start
may rewrite files.

## Decisions

| Decision | Why |
|---|---|
| A released program fills the home, through its public calls | files written by hand would show what we believe the format is |
| New fields are no difference; a field that is gone or another is | a later version may add |
| Always the same folder | projects and automations are kept by their folder; a copy elsewhere is another project |
| A saved home is never written again | it stands for what people have on disk |
| The model is a small server in the script | the answers are the same every time and nothing is downloaded |
| The hardware profile, logs and the session token are left out | they describe the machine that made the home |

Dates that change by reading or unpacking are not compared (`MOVING`). The people, texts and keys are made up; the keys
open only these homes.

## Tested

2026-12-30, Linux x64, Engine 0.4.0: both homes, first and second start, no difference. With one note and one chat file
taken out of the zip, the check named both.

## Pending

| What | Why |
|---|---|
| Run in CI | it needs a built Engine; today it is run by hand before a release |
| Windows and macOS | the folder is a Linux path |
| Speech, model files and connected servers | not in the homes |
