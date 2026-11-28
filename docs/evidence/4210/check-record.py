"""Check the V1 record against a paginated read of the driver-ticket comments."""

import json
from pathlib import Path
import re
import sys


def require(condition, message):
    if not condition:
        sys.exit(f"V1: {message}")


record = Path("docs/drivers/api-checks/github-copilot-coding-agent.md")
require(record.is_file(), "Copilot API-check record is missing")
body = record.read_text(encoding="utf-8")
lines = body.splitlines()
marker = "openwiz:api-check v1"
require(len(lines) == 8 and lines[0] == marker, "expected the marker and seven fields")
require(lines[1].startswith("result: later: ") and lines[1][15:].strip(),
        "expected later with a reason")
for field, line in zip(("start", "wake", "stop", "running", "cost", "login"), lines[2:]):
    require(line.startswith(f"{field}: "), f"expected the {field} finding in order")
    require(re.search(r" — https://(?:docs|cli)\.github\.com/\S+ \(read \d{4}-\d{2}-\d{2}\)$", line),
            f"expected the {field} finding to end with a dated GitHub source")

with Path(sys.argv[1]).open(encoding="utf-8") as comments:
    pages = json.load(comments)
require(isinstance(pages, list) and pages and all(isinstance(page, list) for page in pages),
        "driver-ticket comments were not returned as pages")
records = [comment["body"] for page in pages for comment in page
           if comment["body"].splitlines()[:1] == [marker]]
require(len(records) == 1, "expected exactly one driver-ticket record")
require(records[0].removesuffix("\n") == body.removesuffix("\n"),
        "driver-ticket comment differs from the file")
print("V1: six dated findings and one matching driver-ticket comment")
