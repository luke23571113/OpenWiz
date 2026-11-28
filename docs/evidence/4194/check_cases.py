"""Run eval.py's offline `check` on the working tree's cases, with the shipped
skill list and skill files from the pinned WizSkills checkout (eval.py check
stops at HEAD because the skills moved to WizSkills; see README)."""
import sys
from pathlib import Path
repo = Path(sys.argv[1]); wiz = Path(sys.argv[2])
sys.path.insert(0, str(repo / 'tools/skills-eval'))
import eval as E
read0, lst0 = E.snapshot('HEAD')
def read(p):
    if p == '.claude-plugin/plugin.json' or p.startswith('skills/'):
        f = wiz / p
        try:
            return f.read_text() if f.is_file() else None
        except (OSError, UnicodeDecodeError):
            return None
    return read0(p)
def lst(prefix):
    if prefix.startswith('skills/'):
        base = wiz
        return [str(f.relative_to(base)) for f in (base / prefix).rglob('*') if f.is_file()] if (base / prefix).exists() else []
    return lst0(prefix)
errs, cases, _ = E.check(read, lst)
for e in errs:
    print('FAIL', e)
print(f"{'PASS' if not errs else 'FAIL'}: {len(cases)} cases, {len(errs)} problems")
sys.exit(1 if errs else 0)
