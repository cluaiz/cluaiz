"""Offline regression checks for the VM probe. No model or Engine required."""
import itertools
import threading
import unittest

from context_overlap import check, collect


class ContextOverlap(unittest.TestCase):
    def setUp(self):
        ids = itertools.count()
        barrier = threading.Barrier(2)
        stored = {}

        def post(path, body):
            if path == "cep":
                if body["method"] == "sessions.create":
                    return {"result": {"id": str(next(ids))}}
                params = body["params"]
                return {"result": {"context_report": stored[params["chat_id"], params["request_id"]]}}
            session = body["session_id"]
            if int(session) >= 2:
                barrier.wait(timeout=3)
            request = "r" + session
            report = stored[session, request] = {"plan": {"protected_tokens": len(body["messages"][0]["content"])}}
            n = 14 if body["messages"][0]["content"] == "Hi." else 60
            return {"id": request, "choices": [{"message": {"content": "answer"}}],
                    "context_report": report, "usage": {"prompt_tokens": n},
                    "engine": {"context": {"n_ctx": 2048, "prompt_tokens": n}, "load": {"n_ctx": 4096}}}

        self.rows = collect("fixture", post)
        for group in self.rows:
            for index, row in enumerate(group.values()):
                row.update(start=index, end=index + 3)
        self.short = self.rows[1]["short"]

    def test_separate_slot_and_model_limits(self):
        self.assertEqual(check(self.rows), 0)

    def test_wrong_report_despite_correct_usage(self):
        self.short["reply"]["engine"]["context"]["prompt_tokens"] = 60
        with self.assertRaisesRegex(ValueError, "prompt count"):
            check(self.rows)

    def test_wrong_stored_report(self):
        self.short["stored"] = self.rows[1]["long"]["stored"]
        with self.assertRaisesRegex(ValueError, "Stored report"):
            check(self.rows)

    def test_same_wrong_plan_in_both_places(self):
        self.short["reply"]["context_report"] = self.short["stored"] = self.rows[1]["long"]["stored"]
        with self.assertRaisesRegex(ValueError, "different prompt"):
            check(self.rows)

    def test_serial_is_inconclusive(self):
        self.short["end"] = 1
        self.assertEqual(check(self.rows), 2)

    def test_changed_window(self):
        self.short["reply"]["engine"]["context"]["n_ctx"] = 512
        with self.assertRaisesRegex(ValueError, "window"):
            check(self.rows)

    def test_missing_context(self):
        del self.short["reply"]["engine"]["context"]
        with self.assertRaises(KeyError):
            check(self.rows)


if __name__ == "__main__":
    unittest.main()