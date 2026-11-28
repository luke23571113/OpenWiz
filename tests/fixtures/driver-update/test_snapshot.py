"""Exercise the same byte check used by either driver update outcome."""

from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

FIXTURE = Path(__file__).resolve().parent


class Snapshot(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.state = shutil.copytree(FIXTURE / 'before', Path(scratch.name) / 'state')

    def check(self):
        return subprocess.run(
            ['sh', str(FIXTURE / 'check.sh'), str(self.state / 'install'), str(self.state / 'project')],
            capture_output=True, text=True, timeout=10,
        )

    def assert_mismatch(self, name):
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(result.stderr, f'snapshot mismatch: {name}\n')

    def test_unmodified_state_matches(self):
        result = self.check()
        self.assertEqual((result.returncode, result.stdout, result.stderr), (0, '', ''))

    def test_changed_owner_setting_is_refused(self):
        (self.state / 'install/state/owner-settings.json').write_bytes(b'synthetic changed settings')
        self.assert_mismatch('owner settings')

    def test_changed_host_is_refused(self):
        host = self.state / 'project/docs/agents/host.md'
        host.write_bytes(host.read_bytes().replace(b'Host: cloudroom', b'Host: local'))
        self.assert_mismatch('host setting')

    def test_reordered_roster_is_refused(self):
        fleet = self.state / 'project/docs/agents/fleet.md'
        lines = fleet.read_bytes().splitlines(keepends=True)
        lines[-3], lines[-2] = lines[-2], lines[-3]
        fleet.write_bytes(b''.join(lines))
        self.assert_mismatch('Roster')


if __name__ == '__main__':
    unittest.main()
