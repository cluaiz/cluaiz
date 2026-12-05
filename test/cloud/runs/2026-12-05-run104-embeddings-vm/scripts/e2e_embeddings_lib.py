"""Run 104: a test home with the two pulled embedding models (from <TEMP>/cluaiz-run104/models)."""
import json
import os
import shutil
from engine import Engine, HOMES

MODELS = os.path.join(HOMES, "models")
BGE = "bge-small-en-v1.5-gguf-Q4_K_M"
MINI = "all-minilm-l6-v2-embedding-gguf-Q4_K_M"


def home_with_models(name, embeddings):
    e = Engine(name)
    shutil.copytree(os.path.join(MODELS, "models"), os.path.join(e.home, "models"))
    registry = open(os.path.join(MODELS, "config", "model_registry.json"), encoding="utf-8").read()
    for old, new in ((MODELS, e.home), (os.path.normpath(MODELS), os.path.normpath(e.home))):
        registry = registry.replace(json.dumps(old)[1:-1], json.dumps(new)[1:-1])
    open(os.path.join(e.home, "config", "model_registry.json"), "w", encoding="utf-8").write(registry)
    json.dump({"embeddings": embeddings}, open(os.path.join(e.home, "config", "settings.json"), "w"))
    # RUN_STORAGE: a config/storage.json for the home (sessions in Postgres, MongoDB, ...)
    if os.environ.get("RUN_STORAGE"):
        open(os.path.join(e.home, "config", "storage.json"), "w").write(os.environ["RUN_STORAGE"])
    return e
