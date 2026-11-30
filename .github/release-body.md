## Cluaiz Engine 0.2.0 (alpha)

**[Full release notes, every commit](https://github.com/cluaiz/cluaiz/blob/v0.2.0/.github/release-notes.md)** · [Changelog](https://github.com/cluaiz/cluaiz/blob/main/CHANGELOG.md) · [All commits](https://github.com/cluaiz/cluaiz/compare/v0.1.0...v0.2.0)

### New
- **MoE from the SSD:** experts that do not fit in VRAM and RAM stream from the SSD, with prefetch of the next experts.
- **MTP (experimental):** the model guesses the next tokens and checks them in one step; on only where it is faster.
- **OS sandbox:** agent commands, MCP servers and plugins run confined on Linux, macOS and Windows.
- **MCP over HTTP:** connect to MCP servers on a URL; `cluaiz mcp add`.
- **Model loading:** live load steps, retry with less on the GPU, load history, unload one or all models.
- **RAM prompt cache:** a repeated prompt starts faster (off by default).
- **Chat:** `logit_bias` on local models, grammar with tools, reasoning effort follows speed, per-chat approval mode.

### Updated
- **Planner:** per-GPU plan in `cluaiz show`, partial MoE split, KV in RAM before CPU only.
- **PDFs:** only pages without text go to the vision model; Tesseract removed.
- **Small models:** get only the tools they need.

### Fixed
- **Tool calls:** no repeat loops, one final answer at the step limit, `response_format` and `tool_choice` work with tools, one token budget per reply.
- **Images:** GPU vision requests no longer fail after the first.
- **Busy server:** requests wait in line instead of failing.
- **GPU:** free VRAM for every NVIDIA GPU, ONNX speech falls back to the CPU, `calibrate` crash fixed.
- **Security:** git hooks read-only in the sandbox, session token never reachable from the workspace.

Found a bug? Open an issue with the output of `cluaiz --version` and `cluaiz status`.

## Install

**Linux and macOS**

```sh
curl -fsSL https://cluaiz.com/install.sh | bash
```

**Windows** (Command Prompt or PowerShell)

```powershell
powershell -c "irm https://cluaiz.com/install.ps1 | iex"
```

The installer picks the files for your machine and checks them against `SHA256SUMS.txt`.

## Files

| File | Who needs it |
|---|---|
| `cluaiz-<version>-<os>.zip` / `.tar.gz` | Everyone. The CLI, API and engine; runs every model on the CPU and picks the best CPU code for your processor. |
| `…-llama-cuda13` + `…-cudart13` + `…-onnx-cuda13` | NVIDIA RTX 30 / 40 / 50 with a CUDA 13 driver (580+); RTX 20 and other Turing GPUs with a driver for CUDA 13.4 or newer. |
| `…-llama-cuda12` + `…-cudart12` + `…-onnx-cuda12` | Other NVIDIA GPUs (GTX 900 / 10 series, Turing on an older driver). |
| `…-llama-vulkan` | AMD, Intel Arc and other GPUs with a Vulkan driver (GGUF models). |

`llama-*` files are the GPU drivers for GGUF models, `onnx-*` for ONNX models (speech, transcription). The NVIDIA cuDNN library that `onnx-cuda*` needs is downloaded by the engine from NVIDIA on first use.

To install by hand, unpack the core and the GPU files into the same folder. A GPU driver whose GPU or NVIDIA / AMD driver is missing is skipped, and models run on the CPU.
