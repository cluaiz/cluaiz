#!/usr/bin/env python3
"""Checks that every call of an earlier release still works the way it did (no network, no dependencies).

`test/cep/calls/<version>.json` holds the CEP methods of a released Engine: parameters, answer fields and who may call.
`docs/api/cep/openrpc.json` holds the methods of today. A later version may add; this check names what it took away:
a method, a parameter, a type or value a parameter took, a field of an answer, or a parameter that is now a must.

Run from the repository root:  python docs/tools/check_calls.py
At a release:                  python docs/tools/check_calls.py --save     (writes the list of this version once)
Exit code 0 when clean, 1 with one line per problem.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SPEC = ROOT / "docs" / "api" / "cep" / "openrpc.json"
SAVED = ROOT / "test" / "cep" / "calls"
KEPT = ("type", "enum", "const", "required", "additionalProperties", "minimum", "maximum")
SCOPES = ["read", "write", "exec", "admin"]


def slim(schema, shared: dict, seen: tuple = ()):
    """A schema without its texts, with every `$ref` put in place"""
    if not isinstance(schema, dict):
        return {}  # `true`: any value
    if ref := schema.get("$ref"):
        name = ref.rsplit("/", 1)[-1]
        return {} if name in seen else slim(shared[name], shared, (*seen, name))
    out = {key: schema[key] for key in KEPT if key in schema and not isinstance(schema[key], dict)}
    if isinstance(schema.get("additionalProperties"), dict):
        out["additionalProperties"] = slim(schema["additionalProperties"], shared, seen)
    if "properties" in schema:
        out["properties"] = {key: slim(value, shared, seen) for key, value in schema["properties"].items()}
    if "items" in schema:
        out["items"] = slim(schema["items"], shared, seen)
    if options := schema.get("anyOf") or schema.get("oneOf"):
        out["anyOf"] = [slim(option, shared, seen) for option in options]
    return out


def fields(value, path: str = "", depth: int = 3) -> set[str]:
    """The field names of an answer, as `messages[].role`"""
    if depth == 0:
        return set()
    if isinstance(value, list):
        return set().union(*(fields(item, f"{path}[]", depth) for item in value)) if value else set()
    if not isinstance(value, dict):
        return set()
    found = set()
    for key, inner in value.items():
        found |= {(name := f"{path}.{key}" if path else key)} | fields(inner, name, depth - 1)
    return found


def calls(spec: dict) -> dict:
    """Every method of an OpenRPC document, only what a caller depends on"""
    shared = spec.get("components", {}).get("schemas", {})
    out = {}
    for method in spec["methods"]:
        params = {p["name"]: {"required": p.get("required", False), "schema": slim(p["schema"], shared)} for p in method["params"]}
        answer = set().union(*(fields(example["result"]["value"]) for example in method.get("examples", []) if "result" in example), set())
        rights = {key: method["x-cep"][key] for key in ("scope", "execution", "owner_only")}
        out[method["name"]] = {**rights, "params": params, "answer": sorted(answer)}
    return out


def types(schema: dict) -> set[str]:
    kind = schema.get("type", [])
    kinds = {kind} if isinstance(kind, str) else set(kind)
    return kinds | {"integer"} if "number" in kinds else kinds


def narrower(old: dict, new: dict, name: str) -> list[str]:
    """What the old schema took and the new one refuses"""
    if not new:
        return []
    if not old:
        return [f"`{name}` took any value and is limited now"]
    if "anyOf" in old or "anyOf" in new:
        now = new.get("anyOf", [new])
        lost = [option for option in old.get("anyOf", [old]) if all(narrower(option, other, name) for other in now)]
        return [f"`{name}` no longer takes {json.dumps(option)[:120]}" for option in lost]
    out = []
    if types(new) and (gone := (types(old) or {"any type"}) - types(new)):
        out.append(f"`{name}` no longer takes {', '.join(sorted(gone))}")
    values = lambda schema: schema.get("enum") or ([schema["const"]] if "const" in schema else None)
    if values(new) and (gone := [v for v in values(old) or ["any text"] if v not in values(new)]):
        out.append(f"`{name}` no longer takes the value {', '.join(map(str, gone))}")
    for key, tighter in (("minimum", lambda a, b: a is None or b > a), ("maximum", lambda a, b: a is None or b < a)):
        if key in new and tighter(old.get(key), new[key]):
            out.append(f"`{name}` has the {key} {new[key]}, before {old.get(key, 'none')}")
    out += [f"`{name}.{key}` is a must now" for key in new.get("required", []) if key not in old.get("required", [])]
    for key, inner in old.get("properties", {}).items():
        if key in new.get("properties", {}):
            out += narrower(inner, new["properties"][key], f"{name}.{key}")
        else:
            out.append(f"`{name}.{key}` is gone")
    if new.get("additionalProperties") is False and old.get("additionalProperties") is not False and "object" in types(old):
        out.append(f"`{name}` no longer takes other fields")
    if "items" in new:
        out += narrower(old.get("items", {}), new["items"], f"{name}[]")
    return out


def broken(old: dict, new: dict) -> list[str]:
    """What a caller of the old methods would trip over"""
    out = []
    for name, was in old.items():
        now = new.get(name)
        if now is None:
            out.append(f"{name}: the method is gone")
            continue
        if SCOPES.index(now["scope"]) > SCOPES.index(was["scope"]):
            out.append(f"{name}: needs the scope {now['scope']}, before {was['scope']}")
        if now["owner_only"] and not was["owner_only"]:
            out.append(f"{name}: is only for the owner now")
        if now["execution"] != was["execution"]:
            out.append(f"{name}: runs as {now['execution']}, before {was['execution']}")
        for key, param in was["params"].items():
            if key not in now["params"]:
                out.append(f"{name}: the parameter `{key}` is gone")
            else:
                out += [f"{name}: {text}" for text in narrower(param["schema"], now["params"][key]["schema"], key)]
        out += [f"{name}: the parameter `{key}` is a must now" for key, param in now["params"].items()
                if param["required"] and not was["params"].get(key, {}).get("required")]
        out += [f"{name}: the answer has no `{field}`" for field in was["answer"] if field not in now["answer"]]
    return out


def main() -> int:
    today = calls(spec := json.loads(SPEC.read_text(encoding="utf-8")))
    if "--save" in sys.argv[1:]:
        file = SAVED / f"{spec['info']['version']}.json"
        if file.exists():
            print(f"{file.name} is there: the list of a release is never written again")
            return 1
        lines = ",\n".join(f"{json.dumps(name)}: {json.dumps(today[name], sort_keys=True)}" for name in sorted(today))
        file.write_text("{\n" + lines + "\n}\n", encoding="utf-8", newline="\n")
    releases = sorted(SAVED.glob("*.json"))
    problems = [f"{file.stem} -> {text}" for file in releases for text in broken(json.loads(file.read_text(encoding="utf-8")), today)]
    print("\n".join(problems + [f"{len(today)} methods checked against {', '.join(f.stem for f in releases) or 'no release'}, {len(problems)} problem(s)"]))
    return 1 if problems or not releases else 0


if __name__ == "__main__":
    sys.exit(main())
