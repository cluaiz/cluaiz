from copy import deepcopy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import check_calls

SPEC = {
    "info": {"version": "1.0.0"},
    "components": {"schemas": {"Kind": {"type": "string", "enum": ["note", "fact"]},
                               "Tree": {"type": "object", "properties": {"child": {"$ref": "#/components/schemas/Tree"}}}}},
    "methods": [{
        "name": "notes.create",
        "x-cep": {"scope": "write", "execution": "sync", "owner_only": False},
        "params": [
            {"name": "text", "required": True, "schema": {"type": "string", "description": "The note"}},
            {"name": "kind", "schema": {"anyOf": [{"$ref": "#/components/schemas/Kind"}, {"type": "null"}]}},
            {"name": "place", "schema": {"type": "object", "properties": {"x": {"type": "number"}}}},
            {"name": "tags", "schema": {"type": "array", "items": True}},
            {"name": "tree", "schema": {"$ref": "#/components/schemas/Tree"}},
        ],
        "examples": [{"params": [], "result": {"value": {"note": {"id": "n1", "text": "Hello"}, "similar": [{"id": "n2"}]}}}],
    }],
}


def change(edit) -> list[str]:
    """What the check says after `edit` of the one method"""
    new = deepcopy(SPEC)
    edit(new["methods"][0], new)
    return check_calls.broken(check_calls.calls(SPEC), check_calls.calls(new))


class CallsOfAnEarlierRelease(unittest.TestCase):
    def test_what_is_added_or_said_in_other_words_breaks_nobody(self):
        def edit(m, spec):
            m["params"][0]["schema"] = {"type": ["string", "null"], "description": "Other words"}
            m["params"][2]["schema"]["properties"]["y"] = {"type": "number"}
            m["params"].append({"name": "pinned", "required": False, "schema": {"type": "boolean"}})
            m["examples"][0]["result"]["value"]["note"]["made_by"] = "u_owner"
            m["x-cep"]["scope"] = "read"
            spec["components"]["schemas"]["Kind"]["enum"].append("person")
            spec["methods"].append({**deepcopy(m), "name": "notes.count"})
        self.assertEqual(change(edit), [])

    def test_each_thing_taken_away_is_named(self):
        def rename(m, _): m["name"] = "notes.add"
        def drop(m, _): del m["params"][3]
        def must(m, _): m["params"][1]["required"] = True
        def new_must(m, _): m["params"].append({"name": "title", "required": True, "schema": {"type": "string"}})
        def other_type(m, _): m["params"][0]["schema"]["type"] = "integer"
        def value(_, spec): spec["components"]["schemas"]["Kind"]["enum"] = ["note"]
        def no_null(m, _): m["params"][1]["schema"] = {"$ref": "#/components/schemas/Kind"}
        def inner(m, _): m["params"][2]["schema"]["properties"] = {}
        def inner_must(m, _): m["params"][2]["schema"]["required"] = ["x"]
        def closed(m, _): m["params"][2]["schema"]["additionalProperties"] = False
        def whole(m, _): m["params"][2]["schema"]["properties"]["x"]["type"] = "integer"
        def limit(m, _): m["params"][2]["schema"]["properties"]["x"]["minimum"] = 1
        def items(m, _): m["params"][3]["schema"]["items"] = {"type": "string"}
        def answer(m, _): del m["examples"][0]["result"]["value"]["similar"][0]["id"]
        def scope(m, _): m["x-cep"]["scope"] = "admin"
        def owner(m, _): m["x-cep"]["owner_only"] = True
        def task(m, _): m["x-cep"]["execution"] = "task"
        for edit, says in [
            (rename, "the method is gone"), (drop, "`tags` is gone"), (must, "`kind` is a must now"), (new_must, "`title` is a must now"),
            (other_type, "`text` no longer takes string"), (value, "`kind` no longer takes"), (no_null, "`kind` no longer takes"),
            (inner, "`place.x` is gone"), (inner_must, "`place.x` is a must now"), (closed, "`place` no longer takes other fields"),
            (whole, "`place.x` no longer takes number"), (limit, "`place.x` has the minimum 1"), (items, "`tags[]` took any value"),
            (answer, "the answer has no `similar[].id`"), (scope, "needs the scope admin"), (owner, "only for the owner"), (task, "runs as task"),
        ]:
            with self.subTest(edit.__name__):
                found = change(edit)
                self.assertEqual(len(found), 1, found)
                self.assertIn(says, found[0])


if __name__ == "__main__":
    unittest.main()
