import json
from pathlib import Path
import shutil
import sys

sys.dont_write_bytecode = True
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
CORPUS = ROOT / "tests/fixtures/egress-audit"
POLICY = ROOT / "contracts/telemetry.v1.md"
sys.path.insert(0, str(HERE))

import audit


def ledger():
    return json.loads((CORPUS / "README.md").read_text(encoding="utf-8").split("```json\n")[1].split("```")[0])


class Audit(unittest.TestCase):
    def setUp(self):
        temp = self.enterContext(tempfile.TemporaryDirectory())
        self.root = Path(temp)
        shutil.copytree(CORPUS / "sources", self.root, dirs_exist_ok=True)

    def findings(self):
        with (
            patch("socket.socket", side_effect=AssertionError("network attempted")),
            patch("subprocess.Popen", side_effect=AssertionError("process attempted")),
        ):
            return audit.scan(self.root, ("crates", "tools"))

    def allowed(self):
        return [dict(site.record(), reason="owner-started: synthetic example") for site in self.findings()]

    def test_unlisted_fixture_is_reported(self):
        problems = audit.compare(self.findings(), [], POLICY)
        self.assertTrue(any("unlisted" in p and "tools/requests.sh:5" in p for p in problems), problems)

    def test_corpus_matches_hand_written_ledger(self):
        actual = sorted((site.path, site.line, site.call) for site in self.findings())
        expected = sorted((row["path"], row["line"], row["call"]) for row in ledger()["calls"])
        self.assertEqual(actual, expected)

    def test_deleted_call_and_bad_policy_are_refused(self):
        rows = self.allowed()
        self.assertGreater(len(rows), 0)
        rows[0]["reason"] = "opt-in: channels.t3"
        self.assertTrue(any("invalid reason" in p for p in audit.compare(self.findings(), rows, POLICY)))
        rows[0]["reason"] = "opt-in: channels.sample-channel"
        self.assertEqual(audit.compare(self.findings(), rows, POLICY), [])
        case = ledger()["deleted"]
        shutil.copyfile(CORPUS / "deleted" / case["path"], self.root / case["path"])
        problems = audit.compare(self.findings(), rows, POLICY)
        self.assertEqual(len(problems), 1, problems)
        self.assertIn("stale", problems[0])
        self.assertIn(case["missing_call"], problems[0])

    def test_moving_a_line_preserves_its_identity_but_replacing_it_does_not(self):
        path = self.root / "tools/requests.sh"
        allowed = self.allowed()
        original = path.read_text(encoding="utf-8")
        path.write_text("# a new header\n" + original, encoding="utf-8")
        self.assertEqual(audit.compare(self.findings(), allowed, POLICY), [])
        path.write_text(original.replace("/synthetic/catalog", "/synthetic/replacement", 1), encoding="utf-8")
        problems = audit.compare(self.findings(), allowed, POLICY)
        self.assertEqual(len(problems), 2, problems)
        self.assertEqual({p.split(":")[0] for p in problems}, {"unlisted", "stale"})

    def test_named_http_connection_reports_each_request(self):
        path = self.root / "tools/connection.py"
        path.write_text(
            "from http.client import HTTPSConnection as Connect\n"
            "client = Connect('synthetic.example.invalid')\n"
            "client.request('GET', '/first')\n"
            "client.request('GET', '/second')\n",
            encoding="utf-8",
        )
        sites = [(s.line, s.call) for s in self.findings() if s.path == "tools/connection.py"]
        self.assertEqual(sites, [
            (2, "http.client.HTTPSConnection"),
            (3, "http.client.HTTPSConnection.request"),
            (4, "http.client.HTTPSConnection.request"),
        ])

    def test_failed_read_does_not_change_inventory_and_retry_still_passes(self):
        rows = self.allowed()
        manifest = self.root / "inventory.json"
        data = json.dumps(rows).encode()
        manifest.write_bytes(data)
        path = self.root / "tools/requests.py"
        original = path.read_bytes()
        path.write_bytes(b"\xff")
        with self.assertRaises(audit.AuditError):
            self.findings()
        self.assertEqual(manifest.read_bytes(), data)
        path.write_bytes(original)
        self.assertEqual(audit.compare(self.findings(), json.loads(manifest.read_bytes()), POLICY), [])


if __name__ == "__main__":
    unittest.main()
