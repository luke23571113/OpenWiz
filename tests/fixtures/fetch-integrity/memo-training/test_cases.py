import hashlib
import json
from pathlib import Path
import unittest


FIXTURE = Path(__file__).resolve().parent
REFUSAL = "fetch integrity refused: MeMo training: sft_lora_pipeline.py"


class ModelIntegrityCases(unittest.TestCase):
    def test_local_snapshots(self):
        pin = json.loads((FIXTURE / "pin.json").read_text(encoding="utf-8"))
        cases = json.loads((FIXTURE / "cases.json").read_text(encoding="utf-8"))
        self.assertEqual(set(pin["sha256"]), {"config.txt", "weights.txt"})
        expected_mismatches = {
            "valid": (False, set()),
            "changed-file": (False, {"weights.txt"}),
            "wrong-revision": (True, set()),
        }
        self.assertEqual(set(cases), set(expected_mismatches))
        for name, (wrong_revision, changed_files) in expected_mismatches.items():
            with self.subTest(case=name):
                snapshot = FIXTURE / name
                self.assertEqual(
                    {path.name for path in snapshot.iterdir()},
                    {"revision.txt", *pin["sha256"]},
                )
                observed_revision = (snapshot / "revision.txt").read_text(encoding="utf-8")
                self.assertEqual(observed_revision.endswith("\n"), True)
                self.assertEqual(observed_revision.count("\n"), 1)
                self.assertEqual(observed_revision[:-1] != pin["revision"], wrong_revision)
                self.assertEqual(
                    {
                        filename
                        for filename, digest in pin["sha256"].items()
                        if hashlib.sha256((snapshot / filename).read_bytes()).hexdigest()
                        != digest
                    },
                    changed_files,
                )
                accepts = not (wrong_revision or changed_files)
                self.assertEqual(
                    cases[name],
                    {
                        "outcome": "accept" if accepts else "refuse",
                        "refusal": None if accepts else REFUSAL,
                        "loader_marker": accepts,
                    },
                )


if __name__ == "__main__":
    unittest.main()
