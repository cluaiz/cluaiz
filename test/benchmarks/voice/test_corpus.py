import json
import tempfile
import unittest
import wave
from pathlib import Path

import corpus


class Corpus(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.manifest = self.root / "clips.jsonl"

    def clip(self, n, rate=16000):
        path = self.root / f"{n}.wav"
        with wave.open(str(path), "wb") as out:
            out.setparams((1, 2, rate, 0, "NONE", ""))
            out.writeframes(n.to_bytes(2, "little") * 160)
        return path

    def test_inventory(self):
        a = self.clip(1)
        b = self.clip(2)
        b.write_bytes(b.read_bytes()[:-2])
        self.assertEqual(corpus.inventory([a, a, b, self.clip(3, 8000)]),
                         dict(scanned=4, eligible=1, duplicate=1, truncated=1, format=1))

    def test_manifest(self):
        rows = [dict(id=str(i), file=self.clip(i).name, source="synthetic", locale="sw",
                     case="structure", reference="test", speech_end_frame=160) for i in range(30)]
        def check(records):
            self.manifest.write_text("\n".join(map(json.dumps, records)), encoding="utf8")
            return corpus.validate(self.manifest)
        self.assertEqual(check(rows)["recordings"], 30)
        with self.assertRaisesRegex(ValueError, "30 unique"):
            check(rows[1:])
        for update in [dict(id="1"), dict(file="1.wav"), dict(file="../escape.wav"),
                       dict(speech_end_frame=161), dict(speech_end_frame=True),
                       dict(source="unknown"), dict(locale="")]:
            with self.subTest(update=update), self.assertRaises(ValueError):
                check([rows[0] | update] + rows[1:])
