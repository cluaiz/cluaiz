from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import check_docs


class ChecksCurrentCheckout(unittest.TestCase):
    def test_folder_readmes_include_new_files_but_exclude_separate_worktrees(self):
        with TemporaryDirectory() as folder:
            root = Path(folder).resolve()
            kept = ["new-module/README.md", ".claude/README.md"]
            excluded = ["README.md", "docs/README.md", "target/README.md",
                        ".claude/worktrees/another-checkout/README.md"]
            for name in kept + excluded:
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("# Readme\n", encoding="utf-8")
            with patch.object(check_docs, "ROOT", root):
                self.assertEqual(check_docs.code_readmes(), sorted(root / name for name in kept))
