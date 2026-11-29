"""Structural check of docs/launch/0.2.0/runbook.md against the kit (#3879)."""
import pathlib, re, sys
kit = pathlib.Path(sys.argv[1])
book = kit / "runbook.md"
fails = []
posts = sorted(p.relative_to(kit).as_posix() for p in kit.rglob("*.md")
               if p.read_text().startswith("+++"))
named = [p for p in posts if not p.startswith("video/")]
text = book.read_text() if book.exists() else ""
if not text:
    fails.append("runbook.md is missing")
rows = [l for l in text.splitlines() if l.startswith("|")]
for p in named:
    n = sum(l.count(f"`{p}`") for l in rows)
    if n != 1:
        fails.append(f"{p}: in the schedule {n} times, want 1")
for p in named + ["video/"]:
    row = next((l for l in rows if f"`{p}`" in l or (p == "video/" and "`video/`" in l)), "")
    if p == "video/" and not row:
        fails.append("video/: no 9 AM batch row")
    if row and "approv" not in row.lower():
        fails.append(f"{p}: schedule row has no approval step")
release = text.find("## 1. ")
schedule = text.find("## 2. ")
if not (0 <= release < schedule) or "published" not in text[release:schedule]:
    fails.append("the release-published check does not come before the schedule")
support = text[text.find("## Support"):] if "## Support" in text else ""
if "GitHub issues" not in support or "discussions" not in support or "feedback-triage" not in support:
    fails.append("support does not route to GitHub issues and discussions via feedback-triage drafts")
print(f"post files: {len(posts)} ({len(named)} named, {len(posts)-len(named)} in video/)")
for f in fails:
    print("FAIL", f)
print("result:", "red" if fails else "green")
sys.exit(1 if fails else 0)
