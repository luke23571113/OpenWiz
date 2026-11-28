import argparse
from datetime import datetime
import json
from pathlib import Path
import re


def unique_keys(pairs):
    result = {}
    for key, value in pairs:
        assert key not in result, f"duplicate JSON key: {key}"
        result[key] = value
    return result


parser = argparse.ArgumentParser()
parser.add_argument("root", nargs="?", type=Path, default=Path("."))
fixture = parser.parse_args().root / "tests/fixtures/usage-routing"
case_file = fixture / "cases.json"
cases = json.loads(case_file.read_text(), object_pairs_hook=unique_keys) if case_file.exists() else []
assert cases, "no synthetic usage routing cases"
by_id = {case["id"]: case for case in cases}
assert len(by_id) == len(cases), "duplicate case ID"
guide = (fixture / "README.md").read_text()
rows = re.findall(r"^\| `([a-z-]+)` \| (B[56]) \|", guide, re.MULTILINE)
assert len(rows) == len(cases), "expected one guide row per case"
assert dict(rows) == {key: case["claim"] for key, case in by_id.items()}, "guide claims differ"

for case in cases:
    order = case["roleOrder"]
    assert len(order) == len(set(order)) > 0, case["id"]
    assert all(re.fullmatch(r"syn-[a-z]+", lane) for lane in order), case["id"]
    previous = None
    for step in case["steps"]:
        now = datetime.strptime(step["at"], "%Y-%m-%dT%H:%M:%SZ")
        assert previous is None or now >= previous, case["id"]
        previous = now
        assert set(step.get("lanes", {})) <= set(order), case["id"]
        expected = step["expect"]
        assert expected["launch"] is None or expected["launch"] in order, case["id"]
        assert type(expected["scrollCards"]) is int and expected["scrollCards"] in (0, 1), case["id"]
        assert expected["runningJobChanged"] is False, case["id"]
print(f"{len(cases)} unique cases have valid decision rows and matching B5/B6 guide entries.")
