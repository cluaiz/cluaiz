<!-- name: test/benchmarks
description: Every test of the Engine written up, one file per test type, latest results only, with links to the raw logs. -->

# Benchmarks and test results

Every test of the Engine is written up here, one file per test type, with only the latest results: setup,
method, commands, every number, charts, what it proves and what it does not, and at the end the link to the run
folder with the raw logs and scripts. Run folders (`test/cloud/runs/`) hold only logs, raw results and scripts.
When a newer run covers the same case, the old numbers and the old run folder are deleted. Images and GIFs go in
[`assets/`](assets/).

| Test type | File |
|---|---|
| MoE models larger than VRAM + RAM: SSD streaming, MoE cache, expert prefetch | [ssd-streaming-moe.md](ssd-streaming-moe.md) |
| Speed against official llama.cpp with the same settings | [speed-vs-llamacpp.md](speed-vs-llamacpp.md) |
| Against Ollama, LM Studio and llama.cpp as servers, and next to a website | [vs-ollama-and-load.md](vs-ollama-and-load.md) |
| Planner and VRAM | [planner-and-vram.md](planner-and-vram.md) |
| MTP | [mtp.md](mtp.md) |
| Release builds on every platform | [release-and-platforms.md](release-and-platforms.md) |
| Tool calls, tool loops, JSON schema, small models | [tools-and-agents.md](tools-and-agents.md) |
| OpenAI and Ollama API compatibility | [api-compatibility.md](api-compatibility.md) |
| Thinking | [thinking.md](thinking.md) |
| OS sandbox | [os-sandbox.md](os-sandbox.md) |
| Workflows | [workflows.md](workflows.md) |
| Memory and storage: store contract, agents in a chat, long chats, storage modes, failure and recovery | [memory-and-storage.md](memory-and-storage.md) |

Speeds are llama.cpp's own timings in tokens per second (t/s); higher is better.

## Finding earlier checks

Start with the type pages above for current results. The links below point to earlier fixtures and logs, including checks of retired names. Use the recorded revision, machine, model and settings to decide whether a result applies. Repeat failed, blocked or changed cases on the candidate. Keep a blocked model pull separate from a model failure.

| Earlier case | Raw runs |
|---|---|
| Image hint and tool parsing | [83](../cloud/runs/2026-11-27-run83-image-tool-hint-order/), [109](../cloud/runs/2026-12-06-run109-tool-parse/) |
| Linux GPU and calibration | [84](../cloud/runs/2026-11-27-run84-onnx-gpu-linux/), [86](../cloud/runs/2026-11-27-run86-calibrate-fix-onnx-gpu/) |
| Project and session layout | [90](../cloud/runs/2026-12-03-run90-storage-projects-e2e/), [91](../cloud/runs/2026-12-03-run91-one-folder-per-chat/), [92](../cloud/runs/2026-12-03-run92-chat-folders-cleanup/), [93](../cloud/runs/2026-12-03-run93-sessions/), [99](../cloud/runs/2026-12-04-run99-session-kv-rename/), [100](../cloud/runs/2026-12-04-run100-home-data-check/) |
| Automation and agent sessions | [94](../cloud/runs/2026-12-03-run94-automations/), [96](../cloud/runs/2026-12-04-run96-cli-agent-sessions/), [97](../cloud/runs/2026-12-04-run97-agent-run-tool/) |
| Storage and organisation lifecycle | [95](../cloud/runs/2026-12-03-run95-storage-modes/), [98](../cloud/runs/2026-12-04-run98-org-removal/), [102](../cloud/runs/2026-12-04-run102-run101-fixes/) |
| Stream handling | [106](../cloud/runs/2026-12-05-run106-stream-split/), [110](../cloud/runs/2026-12-06-run110-l4-split-and-gap/) |
| Team access and keys | [108](../cloud/runs/2026-12-05-run108-ops-auth/), [113](../cloud/runs/2026-12-07-run113-key-security/), [130](../cloud/runs/2026-12-10-run130-auth-keys/) |
| CPU fixes and GPU rechecks | [116](../cloud/runs/2026-12-07-run116-run115-fixes/), [118](../cloud/runs/2026-12-08-run118-gpu-recheck/) |
| Model switching | [117](../cloud/runs/2026-12-07-run117-model-switch/), [119](../cloud/runs/2026-12-08-run119-switch-recheck/), [129](../cloud/runs/2026-12-10-run129-model-switch/) |
