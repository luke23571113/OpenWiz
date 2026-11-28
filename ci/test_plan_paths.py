#!/usr/bin/env python3
import json
from pathlib import Path
import subprocess
import sys
import unittest


PLANNER = Path(__file__).with_name("plan_paths.py")


def plan(event, branch, *paths, cwd=None):
    result = subprocess.run(
        [sys.executable, "-I", str(PLANNER), event, branch, *paths],
        cwd=cwd, capture_output=True, check=True, text=True,
    )
    return json.loads(result.stdout)


class PathPlanTests(unittest.TestCase):
    def test_documentation_skips_test_jobs(self):
        result = plan("pull_request", "main", "docs/adr/0001-example.md")
        self.assertEqual((result["lint"], result["rust"], result["parts"]), (False, False, []))

    def test_driver_tests_run_without_unrelated_shards(self):
        result = plan("pull_request", "build/example", "ci/driver-tests.py")
        self.assertEqual((result["lint"], result["rust"], result["parts"], result["suites"]),
                         (False, False, [4], ["driver-tests"]))

    def test_main_push_only_warms_the_three_cargo_caches(self):
        result = plan("push", "main")
        self.assertEqual(result, {
            "lint": True, "rust": True, "parts": [2], "suites": [], "cache_only": True,
        })


if __name__ == "__main__":
    unittest.main()
