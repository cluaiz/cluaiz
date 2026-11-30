# Contributing to Cluaiz

## How a change gets in

1. **Open an issue first.** Describe the bug or the feature before writing code. For a feature, wait until a
   maintainer agrees in the issue.
2. **Work in your fork.** Fork the repository and make a branch there. This repository keeps only `main`.
3. **One change per pull request.** The title uses the commit format `type(scope): description`, for example
   `fix(api): refuse an empty model id`. Link the issue in the description.
4. **Show it works.** `cargo build -p cmd` and the tests of the crates you changed pass. Update the README of
   every folder you touched. Remove tokens, keys and personal paths from code, logs and screenshots.
5. **A maintainer reviews and merges.** Pull requests are squash-merged into `main` as one commit. A pull
   request that does not follow these steps can be closed.

## A good report

**A bug:** the output of `cluaiz --version` and `cluaiz status`, the model, the command or request, what you expected
and what happened. Logs help; remove tokens, keys and personal paths first.

**A hardware report:** the same, plus prompt and generation speed (`cluaiz bench <model>`) and whether it worked.

**Feedback:** what you were trying to do and why it matters to you. "I wanted to do X and could not" is the most
useful kind.

Security problems are never reported in public. See [SECURITY.md](SECURITY.md).

## Tools

Skills, plugins and MCP servers live in [cluaiz-tools](https://github.com/cluaiz/cluaiz-tools). See its
[CONTRIBUTING.md](https://github.com/cluaiz/cluaiz-tools/blob/main/CONTRIBUTING.md).

## Stay in touch

- **[Discord](https://discord.gg/mab8kBURz):** talk about Cluaiz and the work in progress.
- **GitHub:** watch the repository to hear about new releases.

## Code of conduct

Be respectful and helpful. See [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
