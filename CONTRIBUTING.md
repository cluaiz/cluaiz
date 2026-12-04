# Contributing to Cluaiz

## How a change gets in

1. **Open an issue first.** Describe the bug or the feature before writing code. A bug needs the steps that show
   it. For a feature, wait until a maintainer agrees in the issue.
2. **Work in your fork.** Fork the repository and make a branch there. This repository keeps only `main`.
3. **One change per pull request.** The title uses the commit format `type(scope): description`, for example
   `fix(api): refuse an empty model id`.
4. **Fill in the pull request template.** Every section, as described below.
5. **Checks run, then a maintainer reviews.** Pull requests are squash-merged into `main` as one commit.

## What you send with your code

You are responsible for every line you send, however it was written. A reviewer reads your proof first:

- **How it was tested:** the exact commands and their output. `cargo build -p cmd` and the tests of the crates
  you changed (`cargo test -p <crate>`) must pass. A change to inference also shows a run with a real model.
- **Machine:** OS, CPU, GPU and driver, RAM, and the model file when it matters.
- **Tested against:** the `main` commit you built on. A change must work with the current `main`, not an old copy.
- **Status:** "tested and working", or "partly tested" and what was not tested.
- **Docs:** the README of every folder you touched is updated in the same pull request.
- **Clean:** no tokens, keys or personal paths in code, logs or screenshots; no stray files (notes, logs, test
  output) in the diff.

## Limits

- A pull request changes at most 800 lines. A larger change is agreed in its issue first and split into steps.
- Until your first pull request is merged, keep one open at a time.
- Typo-only or style-only pull requests are not taken; include such fixes in a real change.
- A pull request that duplicates an open one is closed. Search the open pull requests first.

## What happens to your pull request

1. The **PR check** reads the template, the linked issue and the size. Build, test and docs checks run too.
2. A pull request with a red check or an empty template is not reviewed. Fix it and push again; the checks rerun.
3. A maintainer reviews it, may ask for changes, and merges it. A pull request that does not follow this guide
   can be closed.

## A good report

**A bug:** the output of `cluaiz --version` and `cluaiz status`, the model, the command or request, what you expected
and what happened. Logs help; remove tokens, keys and personal paths first.

**A hardware report:** the same, plus prompt and generation speed (`cluaiz bench <model>`) and whether it worked.

**Feedback:** what you were trying to do and why it matters to you. "I wanted to do X and could not" is the most
useful kind.

Security problems are never reported in public. See [SECURITY.md](SECURITY.md).

## For AI coding agents

[AGENTS.md](AGENTS.md) has the build, test and pull request rules in one place.

## Tools

Skills, plugins and MCP servers live in [cluaiz-tools](https://github.com/cluaiz/cluaiz-tools). See its
[CONTRIBUTING.md](https://github.com/cluaiz/cluaiz-tools/blob/main/CONTRIBUTING.md).

## Stay in touch

- **[Discord](https://discord.gg/CYU6X9f7vd):** talk about Cluaiz and the work on it.
- **GitHub:** watch the repository to hear about new releases.

## Code of conduct

Be respectful and helpful. See [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
