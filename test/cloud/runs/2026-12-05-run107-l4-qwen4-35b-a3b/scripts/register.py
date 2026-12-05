#!/usr/bin/env python3
"""Run 107: add a split GGUF model to a test home's registry (config/model_registry.json), the same entry shape
`cluaiz pull` wrote for run 89's Qwen3 model. Values come from the GGUF header of file 1, nothing typed in.
Usage: register.py <home> <model id> <repo> <file 1> [<file 2> ...]"""
import json, os, struct, sys

home, mid, repo, files = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4:]

def header(path):
    meta = {}
    with open(path, "rb") as f:
        assert f.read(4) == b"GGUF"
        f.read(4)
        _, n_kv = struct.unpack("<QQ", f.read(16))
        rs = lambda: f.read(struct.unpack("<Q", f.read(8))[0]).decode("utf-8", "replace")
        size = {0: 1, 1: 1, 2: 2, 3: 2, 4: 4, 5: 4, 6: 4, 7: 1, 10: 8, 11: 8, 12: 8}
        fmt = {4: "<I", 5: "<i", 6: "<f", 10: "<Q", 11: "<q", 12: "<d", 7: "<?", 0: "<B", 1: "<b", 2: "<H", 3: "<h"}
        for _ in range(n_kv):
            k = rs(); t = struct.unpack("<I", f.read(4))[0]
            if t == 8:
                meta[k] = rs()
            elif t == 9:
                at, n = struct.unpack("<IQ", f.read(12))
                if at == 8:
                    for _ in range(n): rs()
                else:
                    f.seek(n * size[at], 1)
            else:
                meta[k] = struct.unpack(fmt[t], f.read(size[t]))[0]
    return meta

m = header(files[0])
arch = m["general.architecture"]
path = os.path.join(home, "config", "model_registry.json")
reg = json.load(open(path)) if os.path.exists(path) else {"installed_models": {}}
reg["installed_models"][mid] = {
    "id": mid, "category": "chat", "format_type": "gguf", "huggingface_repo": repo,
    "local_dir": os.path.dirname(os.path.abspath(files[0])),
    "files": [{"name": os.path.basename(p), "size_bytes": os.path.getsize(p), "is_primary": i == 0}
              for i, p in enumerate(files)],
    "extra_files": [], "supported_tasks": ["text-generation", "chat-completion"], "requires_gpu": False,
    "metadata": {"architecture": arch, "parameters": "Unknown",
                 "context_window": str(m.get(f"{arch}.context_length", "")),
                 "quantization": str(m.get("general.file_type", "")), "bit_depth": None, "backend_type": "gguf",
                 "chat_template": m.get("tokenizer.chat_template")},
}
os.makedirs(os.path.dirname(path), exist_ok=True)
json.dump(reg, open(path, "w"), indent=1)
print(mid, arch, len(m.get("tokenizer.chat_template", "")), "template chars")
